//! Code repositories (FR-051, FR-053). The exact commit id is the version of a repository
//! source, and a quote names one file of it: [`archive_repository_file`] reads only that file at
//! that commit through `FetchPort` and refuses any revision that is not a full commit id, so a
//! quote can always be located in the precise state of the file it was taken from. The tree is
//! never read as a whole and nothing of it is stored, since the repository can be fetched again
//! at that commit.
//!
//! The native reader ([`file_at_revision`], [`revisions`]) opens a local repository with
//! pure-Rust `gix` (no git binary). A remote repository ([`remote_file_at_revision`],
//! [`remote_revisions`]) is fetched with `gix` into a temporary directory that is removed again
//! afterwards: for one file only the cited commit with its tree, no history (a shallow fetch of
//! depth 1 by commit id, since `gix` cannot fetch a single file or leave out blobs).

use std::num::NonZeroU32;
#[cfg(unix)]
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use brain_core::error::PortError;
use brain_core::ids::{is_exact_commit_id, RepositoryPath};
use brain_core::ports::{FetchMetadata, Fetched, PortResult};
use gix::objs::tree::EntryKind;
use gix::progress::{Count, Id, MessageLevel, NestedProgress, Progress, Step, StepShared, Unit};

use crate::archive::{Archiver, Reading, SourceFetch, SourceRef, SourcesError, SourcesResult};
use crate::web::PLAIN_TEXT_EXTRACTOR_VERSION;
use stall::stall_limited;
pub(crate) use stall::timed_out;

#[path = "git_stall.rs"]
mod stall;
#[cfg(all(test, unix))]
#[path = "git_unit_tests.rs"]
mod tests;

const MAX_REMOTE_PACK_BYTES: u64 = 64 * 1024 * 1024;
/// How much larger than the whole pack one unpacked object of it may be. Zeros pack at a thousand
/// to one, so without this limit a small pack can take all memory.
const UNPACKED_OBJECT_FACTOR: u64 = 4;
/// The stall limit of a remote transfer, a repository fetch or a web fetch.
pub(crate) const REMOTE_STALL_LIMIT: Duration = Duration::from_secs(60);

/// Reads `path` of the repository at `revision`, an exact commit id, through the archiver's
/// ports. The text of the file is its bytes decoded as UTF-8.
pub fn archive_repository_file(
    archiver: &Archiver<'_>,
    source: &SourceRef<'_>,
    revision: &str,
    path: &RepositoryPath,
) -> SourcesResult<SourceFetch> {
    if !is_exact_commit_id(revision) {
        return Err(SourcesError::NotExactRevision {
            locator: source.locator.to_owned(),
            found: Some(revision.to_owned()),
        });
    }
    let retrieved = archiver.fetch_file_permitted(source.locator, revision, path)?;
    let found = &retrieved.fetched.metadata.revision;
    if found.as_deref() != Some(revision) {
        return Err(SourcesError::OtherRevision {
            locator: source.locator.to_owned(),
            asked: revision.to_owned(),
            found: found.clone(),
        });
    }
    let reading = Reading {
        text: String::from_utf8_lossy(&retrieved.fetched.bytes).into_owned(),
        extractor_version: PLAIN_TEXT_EXTRACTOR_VERSION.to_owned(),
        path: Some(path.clone()),
        page_starts: None,
    };
    archiver.store(source, retrieved, reading)
}

fn failed(detail: impl std::fmt::Display) -> PortError {
    PortError::Failed {
        port: "FetchPort",
        detail: format!("repository: {detail}"),
    }
}

fn open(repository: &Path) -> PortResult<gix::Repository> {
    gix::open(repository).map_err(|error| failed(format!("{}: {error}", repository.display())))
}

/// The bytes of one file of a local repository at an exact commit, at most `max_bytes` of them.
/// `locator` is recorded as where they were retrieved from, the commit id as their revision.
pub fn file_at_revision(
    repository: &Path,
    locator: &str,
    revision: &str,
    path: &RepositoryPath,
    max_bytes: u64,
) -> PortResult<Fetched> {
    let id = exact_commit(revision)?;
    read_file(&open(repository)?, id, locator, path, max_bytes)
}

/// As [`file_at_revision`], for a remote repository at `url` (`http`, `https` or `file`): only
/// that commit is fetched, into a directory under `scratch` that is gone again on return. A
/// revision that is no full commit id is refused before anything is fetched, and so is a
/// commit the remote does not hold.
pub fn remote_file_at_revision(
    url: &str,
    revision: &str,
    path: &RepositoryPath,
    max_bytes: u64,
    scratch: &Path,
) -> PortResult<Fetched> {
    let id = exact_commit(revision)?;
    let fetched = fetch_remote(
        url,
        revision,
        true,
        scratch,
        MAX_REMOTE_PACK_BYTES,
        REMOTE_STALL_LIMIT,
    )?;
    read_file(&fetched.repo, id, url, path, max_bytes)
}

/// As [`revisions`], for a remote repository at `url`: its `HEAD` and that commit's history are
/// fetched into a directory under `scratch` that is gone again on return.
pub fn remote_revisions(url: &str, scratch: &Path) -> PortResult<Vec<String>> {
    let fetched = fetch_remote(
        url,
        "HEAD",
        false,
        scratch,
        MAX_REMOTE_PACK_BYTES,
        REMOTE_STALL_LIMIT,
    )?;
    let head = fetched
        .tip
        .ok_or_else(|| failed(format!("{url} has no HEAD commit")))?;
    let ids = fetched
        .repo
        .find_commit(head)
        .map_err(failed)?
        .ancestors()
        .all()
        .map_err(failed)?
        .map(|info| info.map(|info| info.id.to_string()).map_err(failed))
        .collect();
    ids
}

fn exact_commit(revision: &str) -> PortResult<gix::ObjectId> {
    if !is_exact_commit_id(revision) {
        return Err(failed(format!("{revision} is not an exact commit id")));
    }
    gix::ObjectId::from_hex(revision.as_bytes()).map_err(failed)
}

fn read_file(
    repo: &gix::Repository,
    id: gix::ObjectId,
    locator: &str,
    path: &RepositoryPath,
    max_bytes: u64,
) -> PortResult<Fetched> {
    let revision = id.to_string();
    let commit = repo.find_commit(id).map_err(failed)?;
    let tree = commit.tree().map_err(failed)?;
    let what = || format!("{locator} at {revision}: {}", path.as_str());
    let entry = tree
        .lookup_entry(path.as_str().split('/'))
        .map_err(failed)?
        .ok_or_else(|| PortError::NotFound {
            port: "FetchPort",
            what: what(),
        })?;
    if !matches!(
        entry.mode().kind(),
        EntryKind::Blob | EntryKind::BlobExecutable
    ) {
        return Err(failed(format!("{} is not a file", what())));
    }
    let size = repo.find_header(entry.object_id()).map_err(failed)?.size();
    if size > max_bytes {
        return Err(failed(format!(
            "{} is larger than the limit of {max_bytes} bytes",
            what()
        )));
    }
    let bytes = repo
        .find_object(entry.object_id())
        .map_err(failed)?
        .detach()
        .data;
    Ok(Fetched {
        bytes,
        metadata: FetchMetadata {
            retrieved_from: locator.to_owned(),
            content_type: None,
            revision: Some(commit.id().to_string()),
        },
    })
}

/// An error with its causes, outermost first.
fn chain(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    while let Some(next) = cause {
        text.push_str(": ");
        text.push_str(&next.to_string());
        cause = next.source();
    }
    text
}

/// A directory of its own under a scratch directory, removed with all it holds when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(scratch: &Path) -> PortResult<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let name = format!(
                "brain-git-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            );
            let path = scratch.join(name);
            let mut builder = std::fs::DirBuilder::new();
            #[cfg(unix)]
            builder.mode(0o700);
            match builder.create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(failed(format!("{}: {error}", scratch.display()))),
            }
        }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A repository fetched into a temporary directory. Fields drop in order, so the repository is
/// closed before its directory is removed.
struct FetchedRepository {
    repo: gix::Repository,
    /// The commit the refspec matched on the remote.
    tip: Option<gix::ObjectId>,
    _dir: TempDir,
}

/// Fetches `refspec` of `url` into a new bare repository in a temporary directory, isolated
/// from the user's git configuration; with `depth_one`, without history.
fn fetch_remote(
    url: &str,
    refspec: &str,
    depth_one: bool,
    scratch: &Path,
    max_pack_bytes: u64,
    stall_limit: Duration,
) -> PortResult<FetchedRepository> {
    let parsed = gix::url::parse(url).map_err(|error| failed(format!("{url}: {error}")))?;
    if !matches!(
        parsed.scheme,
        gix::url::Scheme::Http | gix::url::Scheme::Https | gix::url::Scheme::File
    ) {
        return Err(failed(format!(
            "{url}: only http, https and file repositories are fetched"
        )));
    }
    let dir = TempDir::new(scratch)?;
    let mut repo: gix::Repository = gix::ThreadSafeRepository::init_opts(
        &dir.0,
        gix::create::Kind::Bare,
        gix::create::Options::default(),
        gix::open::Options::isolated().config_overrides([format!(
            "gitoxide.objects.allocLimit={}",
            max_pack_bytes.saturating_mul(UNPACKED_OBJECT_FACTOR)
        )]),
    )
    .map_err(failed)?
    .into();
    {
        let mut config = repo.config_snapshot_mut();
        config
            .set_raw_value("http.followRedirects", "false")
            .map_err(failed)?;
    }
    let what = |error: gix::Error| {
        if timed_out(&error) {
            failed(format!(
                "{url}: transfer stalled for longer than the limit of {stall_limit:?}"
            ))
        } else {
            failed(format!("{url}: cannot fetch {refspec}: {}", chain(&error)))
        }
    };
    let tip = {
        let remote = repo
            .remote_at(parsed)
            .map_err(what)?
            .with_refspecs([refspec], gix::remote::Direction::Fetch)
            .map_err(what)?;
        let mut connection = remote
            .connect(gix::remote::Direction::Fetch)
            .map_err(what)?;
        if let Some(options) = stall_limited(&repo, url, stall_limit)? {
            connection.set_transport_options(options);
        }
        let mut prepare = connection
            .prepare_fetch(gix::progress::Discard, Default::default())
            .map_err(what)?;
        if depth_one {
            prepare =
                prepare.with_shallow(gix::remote::fetch::Shallow::DepthAtRemote(NonZeroU32::MIN));
        }
        let budget = RemoteByteBudget::new(max_pack_bytes);
        let progress = LimitedProgress::root(budget.clone());
        let outcome = prepare.receive(progress, &budget.interrupted);
        if budget.exceeded.load(Ordering::Acquire) {
            return Err(failed(format!(
                "{url}: received Git pack exceeds the limit of {max_pack_bytes} bytes"
            )));
        }
        let outcome = outcome.map_err(what)?;
        outcome
            .ref_map
            .mappings
            .iter()
            .find_map(|mapping| mapping.remote.as_id().map(ToOwned::to_owned))
    };
    Ok(FetchedRepository {
        repo,
        tip,
        _dir: dir,
    })
}

#[derive(Clone)]
struct RemoteByteBudget {
    received: Arc<AtomicU64>,
    exceeded: Arc<AtomicBool>,
    interrupted: Arc<AtomicBool>,
    limit: u64,
}

impl RemoteByteBudget {
    fn new(limit: u64) -> Self {
        Self {
            received: Arc::new(AtomicU64::new(0)),
            exceeded: Arc::new(AtomicBool::new(false)),
            interrupted: Arc::new(AtomicBool::new(false)),
            limit,
        }
    }

    fn record(&self, bytes: u64) {
        let total = self
            .received
            .fetch_add(bytes, Ordering::AcqRel)
            .saturating_add(bytes);
        if total > self.limit {
            self.exceeded.store(true, Ordering::Release);
            self.interrupted.store(true, Ordering::Release);
        }
    }
}

struct LimitedProgress<P> {
    inner: P,
    name: String,
    budget: RemoteByteBudget,
}

impl LimitedProgress<gix::progress::Discard> {
    fn root(budget: RemoteByteBudget) -> Self {
        Self {
            inner: gix::progress::Discard,
            name: String::new(),
            budget,
        }
    }
}

impl<P: Count> Count for LimitedProgress<P> {
    fn set(&self, step: Step) {
        self.inner.set(step);
        if self.name == "read pack" {
            self.budget.received.store(step as u64, Ordering::Release);
            if step as u64 > self.budget.limit {
                self.budget.exceeded.store(true, Ordering::Release);
                self.budget.interrupted.store(true, Ordering::Release);
            }
        }
    }

    fn step(&self) -> Step {
        self.inner.step()
    }

    fn inc_by(&self, step: Step) {
        self.inner.inc_by(step);
        if self.name == "read pack" {
            self.budget.record(step as u64);
        }
    }

    fn counter(&self) -> StepShared {
        self.inner.counter()
    }
}

impl<P: Progress> Progress for LimitedProgress<P> {
    fn init(&mut self, max: Option<Step>, unit: Option<Unit>) {
        self.inner.init(max, unit);
    }

    fn unit(&self) -> Option<Unit> {
        self.inner.unit()
    }

    fn max(&self) -> Option<Step> {
        self.inner.max()
    }

    fn set_max(&mut self, max: Option<Step>) -> Option<Step> {
        self.inner.set_max(max)
    }

    fn set_name(&mut self, name: String) {
        self.name.clone_from(&name);
        self.inner.set_name(name);
    }

    fn name(&self) -> Option<String> {
        self.inner.name()
    }

    fn id(&self) -> Id {
        self.inner.id()
    }

    fn message(&self, level: MessageLevel, message: String) {
        self.inner.message(level, message);
    }
}

impl<P: NestedProgress> NestedProgress for LimitedProgress<P> {
    type SubProgress = LimitedProgress<P::SubProgress>;

    fn add_child(&mut self, name: impl Into<String>) -> Self::SubProgress {
        let name = name.into();
        let inner = self.inner.add_child(name.clone());
        LimitedProgress {
            inner,
            name,
            budget: self.budget.clone(),
        }
    }

    fn add_child_with_id(&mut self, name: impl Into<String>, id: Id) -> Self::SubProgress {
        let name = name.into();
        let inner = self.inner.add_child_with_id(name.clone(), id);
        LimitedProgress {
            inner,
            name,
            budget: self.budget.clone(),
        }
    }
}

/// Full commit ids reachable from `HEAD`, `HEAD` first.
pub fn revisions(repository: &Path) -> PortResult<Vec<String>> {
    let repo = open(repository)?;
    let head = repo.head_id().map_err(failed)?;
    let ids = head
        .ancestors()
        .all()
        .map_err(failed)?
        .map(|info| info.map(|info| info.id.to_string()).map_err(failed))
        .collect();
    ids
}
