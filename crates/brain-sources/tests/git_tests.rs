//! The native repository reader over small repositories the tests create themselves with `gix`;
//! no network. One file is read at an exact commit; the tree as a whole never is (FR-053, T063f).
//! A remote repository is a bare one reached through the `gix` transport at a `file://` URL
//! (T063o); on that transport `gix` starts the local `git-upload-pack` as the serving side.

mod common;

use std::collections::BTreeMap;
use std::path::PathBuf;

use brain_core::error::PortError;
use brain_core::ids::RepositoryPath;
use brain_core::ports::{FetchPort, Timestamp};
use brain_core::ports_fakes::FixedClock;
use brain_sources::archive::{Archived, SourcesError};
use brain_sources::fetch::{AccessRules, NativeFetch};
use brain_sources::git::{
    archive_repository_file, file_at_revision, remote_file_at_revision, remote_revisions, revisions,
};
use common::{kept, new_version, source, World};
use gix::objs::tree::{Entry, EntryKind};
use gix::ObjectId;

/// A directory under the system temp folder, removed again when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("brain-sources-git-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn locator(&self) -> String {
        self.0.to_str().unwrap().to_owned()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

type Files<'a> = &'a [(&'a str, &'a [u8])];

/// Writes the files as a tree; a path with `/` lands in a subtree.
fn write_tree(repo: &gix::Repository, files: Files<'_>) -> ObjectId {
    let mut blobs = Vec::new();
    let mut dirs: BTreeMap<&str, Vec<(&str, &[u8])>> = BTreeMap::new();
    for (path, bytes) in files {
        match path.split_once('/') {
            Some((dir, rest)) => dirs.entry(dir).or_default().push((rest, bytes)),
            None => blobs.push((*path, *bytes)),
        }
    }
    let mut entries = Vec::new();
    for (name, bytes) in blobs {
        let kind = if name.ends_with(".sh") {
            EntryKind::BlobExecutable
        } else {
            EntryKind::Blob
        };
        entries.push(Entry {
            mode: kind.into(),
            filename: name.into(),
            oid: repo.write_blob(bytes).unwrap().detach(),
        });
    }
    for (name, children) in dirs {
        entries.push(Entry {
            mode: EntryKind::Tree.into(),
            filename: name.into(),
            oid: write_tree(repo, &children),
        });
    }
    entries.sort();
    repo.write_object(&gix::objs::Tree { entries })
        .unwrap()
        .detach()
}

fn commit(repo: &gix::Repository, files: Files<'_>, parents: &[ObjectId], at: i64) -> ObjectId {
    let tree = write_tree(repo, files);
    let signature = gix::actor::Signature {
        name: "Tester".into(),
        email: "tester@example.org".into(),
        time: gix::date::Time::new(at, 0),
    };
    let mut committer_time = gix::date::parse::TimeBuf::default();
    let mut author_time = gix::date::parse::TimeBuf::default();
    repo.commit_as(
        signature.to_ref(&mut committer_time),
        signature.to_ref(&mut author_time),
        "HEAD",
        "test commit",
        tree,
        parents.iter().copied(),
    )
    .unwrap()
    .detach()
}

fn init(dir: &TempDir) -> gix::Repository {
    gix::init(&dir.0).unwrap()
}

fn native() -> NativeFetch<FixedClock> {
    NativeFetch::new(
        AccessRules::default(),
        FixedClock::new(Timestamp::from_unix_seconds(1_700_000_000)),
    )
    .unwrap()
}

fn path(text: &str) -> RepositoryPath {
    RepositoryPath::parse(text).unwrap()
}

#[test]
fn a_file_is_read_at_the_given_commit_even_after_a_later_one() {
    let dir = TempDir::new("at-commit");
    let repo = init(&dir);
    let one = commit(
        &repo,
        &[
            ("src/lib.rs", b"pub const C: u32 = 1;\n"),
            ("README.md", b"# Demo\n"),
        ],
        &[],
        1_700_000_000,
    );
    commit(
        &repo,
        &[("src/lib.rs", b"pub const C: u32 = 2;\n")],
        &[one],
        1_700_000_100,
    );
    let fetched = native()
        .fetch_file_at_revision(&dir.locator(), &one.to_string(), &path("src/lib.rs"))
        .unwrap();
    assert_eq!(fetched.bytes, b"pub const C: u32 = 1;\n");
    assert_eq!(fetched.metadata.revision, Some(one.to_string()));
    assert_eq!(fetched.metadata.retrieved_from, dir.locator());
}

#[test]
fn a_missing_file_a_directory_or_a_non_exact_revision_is_refused() {
    let dir = TempDir::new("refusals");
    let repo = init(&dir);
    let id = commit(&repo, &[("docs/guide.md", b"Guide\n")], &[], 1_700_000_000).to_string();
    let fetch = native();
    assert!(matches!(
        fetch.fetch_file_at_revision(&dir.locator(), &id, &path("docs/missing.md")),
        Err(PortError::NotFound { .. })
    ));
    assert!(matches!(
        fetch.fetch_file_at_revision(&dir.locator(), &id, &path("docs")),
        Err(PortError::Failed { .. })
    ));
    for revision in ["HEAD", "main", &id[..7], &id.to_uppercase()] {
        assert!(
            matches!(
                fetch.fetch_file_at_revision(&dir.locator(), revision, &path("docs/guide.md")),
                Err(PortError::Failed { .. })
            ),
            "{revision}"
        );
    }
    let unknown = "0".repeat(40);
    assert!(fetch
        .fetch_file_at_revision(&dir.locator(), &unknown, &path("docs/guide.md"))
        .is_err());
}

#[test]
fn a_file_above_the_size_limit_is_refused() {
    let dir = TempDir::new("limit");
    let repo = init(&dir);
    let id = commit(&repo, &[("big.txt", b"0123456789")], &[], 1_700_000_000).to_string();
    assert!(matches!(
        file_at_revision(&dir.0, &dir.locator(), &id, &path("big.txt"), 9),
        Err(PortError::Failed { .. })
    ));
    assert_eq!(
        file_at_revision(&dir.0, &dir.locator(), &id, &path("big.txt"), 10)
            .unwrap()
            .bytes,
        b"0123456789"
    );
}

#[test]
fn a_plain_directory_is_not_read() {
    let fetch = native();
    let plain = TempDir::new("plain");
    std::fs::write(plain.0.join("file.txt"), b"x").unwrap();
    assert!(matches!(
        fetch.fetch_file_at_revision(&plain.locator(), &"a".repeat(40), &path("file.txt")),
        Err(PortError::Failed { .. })
    ));
    assert!(matches!(revisions(&plain.0), Err(PortError::Failed { .. })));
    assert!(
        matches!(fetch.fetch(&plain.locator()), Err(PortError::Failed { .. })),
        "a directory is no file to fetch"
    );
}

#[test]
fn revisions_list_every_commit_from_head() {
    let dir = TempDir::new("revisions");
    let repo = init(&dir);
    let one = commit(&repo, &[("a.txt", b"one\n")], &[], 1_700_000_000);
    let two = commit(&repo, &[("a.txt", b"two\n")], &[one], 1_700_000_100);
    assert_eq!(
        revisions(&dir.0).unwrap(),
        vec![two.to_string(), one.to_string()]
    );
    let empty = TempDir::new("empty");
    init(&empty);
    assert!(matches!(revisions(&empty.0), Err(PortError::Failed { .. })));
}

#[test]
fn archiving_a_file_across_two_commits_keeps_both_versions_and_copies_nothing() {
    let dir = TempDir::new("archive");
    let repo = init(&dir);
    let one = commit(
        &repo,
        &[("lib.js", b"export const c = 299792458;\n")],
        &[],
        1_700_000_000,
    );
    let two = commit(
        &repo,
        &[("lib.js", b"export const c = 3e8;\n")],
        &[one],
        1_700_000_100,
    );
    let world = World::new();
    let locator = dir.locator();
    world.permit.allow(&locator);
    let fetch = native();
    let mut archiver = world.archiver();
    archiver.fetch = &fetch;

    let lib = path("lib.js");
    let first =
        archive_repository_file(&archiver, &kept(&locator, &[]), &one.to_string(), &lib).unwrap();
    let known = [first.version.id()];
    let second =
        archive_repository_file(&archiver, &kept(&locator, &known), &two.to_string(), &lib)
            .unwrap();
    let again =
        archive_repository_file(&archiver, &source(&locator, &known), &one.to_string(), &lib)
            .unwrap();

    assert_eq!(new_version(&first).revision, Some(one.to_string()));
    assert_eq!(new_version(&second).revision, Some(two.to_string()));
    assert_ne!(first.version.id(), second.version.id());
    assert_eq!(again.version, Archived::Unchanged(first.version.id()));
    assert_eq!(
        first.extraction.text.original(),
        "export const c = 299792458;\n"
    );
    assert_eq!(second.extraction.text.original(), "export const c = 3e8;\n");
    assert_eq!(world.blobs.writes(), 0);
    assert!(matches!(
        archive_repository_file(&archiver, &source(&locator, &[]), "HEAD", &lib),
        Err(SourcesError::NotExactRevision { .. })
    ));
}

/// A port that nothing listens on: a fetch from it fails at once, without leaving the machine.
const UNREACHABLE: &str = "http://127.0.0.1:1/repo.git";
const LIMIT: u64 = 1024;

fn file_url(dir: &TempDir) -> String {
    format!("file://{}", dir.locator())
}

/// Whether nothing was left behind in `scratch`.
fn is_empty(scratch: &TempDir) -> bool {
    std::fs::read_dir(&scratch.0).unwrap().next().is_none()
}

/// A bare repository with two commits of `src/lib.rs`, a branch `main` at the second and a tag
/// `v1` at the first; returns both commit ids.
fn remote(dir: &TempDir) -> (ObjectId, ObjectId) {
    let repo = gix::init_bare(&dir.0).unwrap();
    let one = commit(
        &repo,
        &[
            ("src/lib.rs", b"pub const C: u32 = 1;\n"),
            ("README.md", b"# Demo\n"),
        ],
        &[],
        1_700_000_000,
    );
    let two = commit(
        &repo,
        &[("src/lib.rs", b"pub const C: u32 = 2;\n")],
        &[one],
        1_700_000_100,
    );
    repo.tag_reference("v1", one, gix::refs::transaction::PreviousValue::Any)
        .unwrap();
    (one, two)
}

#[test]
fn a_remote_file_is_read_at_the_given_commit_and_the_temporary_directory_is_removed() {
    let (dir, scratch) = (TempDir::new("remote"), TempDir::new("remote-scratch"));
    let (one, two) = remote(&dir);
    let url = file_url(&dir);
    for (id, content) in [(one, "1"), (two, "2")] {
        let fetched = remote_file_at_revision(
            &url,
            &id.to_string(),
            &path("src/lib.rs"),
            LIMIT,
            &scratch.0,
        )
        .unwrap();
        assert_eq!(
            fetched.bytes,
            format!("pub const C: u32 = {content};\n").as_bytes()
        );
        assert_eq!(fetched.metadata.revision, Some(id.to_string()));
        assert_eq!(fetched.metadata.retrieved_from, url);
        assert!(
            is_empty(&scratch),
            "the temporary directory is gone afterwards"
        );
    }
}

#[test]
fn a_branch_a_tag_or_an_abbreviated_id_is_refused_as_not_exact_before_any_fetch() {
    let (dir, scratch) = (
        TempDir::new("remote-inexact"),
        TempDir::new("inexact-scratch"),
    );
    let (one, _) = remote(&dir);
    let id = one.to_string();
    for url in [file_url(&dir), UNREACHABLE.to_owned()] {
        for revision in ["main", "v1", "HEAD", &id[..12], &id.to_uppercase()] {
            let error =
                remote_file_at_revision(&url, revision, &path("README.md"), LIMIT, &scratch.0)
                    .unwrap_err();
            assert!(
                error.to_string().contains("is not an exact commit id"),
                "{url} {revision}: {error}"
            );
        }
    }
    assert!(is_empty(&scratch));
}

#[test]
fn an_unknown_commit_a_missing_file_or_a_large_file_is_refused_and_nothing_is_left() {
    let (dir, scratch) = (
        TempDir::new("remote-refusals"),
        TempDir::new("refusals-scratch"),
    );
    let (one, _) = remote(&dir);
    let url = file_url(&dir);
    let read = |revision: &str, file: &str, limit: u64| {
        remote_file_at_revision(&url, revision, &path(file), limit, &scratch.0)
    };
    let unknown = "0123456789abcdef0123456789abcdef01234567";
    assert!(matches!(
        read(unknown, "README.md", LIMIT),
        Err(PortError::Failed { detail, .. }) if detail.contains(unknown)
    ));
    let tree = gix::open(&dir.0)
        .unwrap()
        .find_commit(one)
        .unwrap()
        .tree_id()
        .unwrap()
        .to_string();
    assert!(matches!(
        read(&tree, "README.md", LIMIT),
        Err(PortError::Failed { .. })
    ));
    assert!(is_empty(&scratch));
    assert!(matches!(
        read(&one.to_string(), "src/missing.rs", LIMIT),
        Err(PortError::NotFound { .. })
    ));
    assert!(matches!(
        read(&one.to_string(), "src", LIMIT),
        Err(PortError::Failed { .. })
    ));
    assert!(matches!(
        read(&one.to_string(), "README.md", 3),
        Err(PortError::Failed { .. })
    ));
    assert!(is_empty(&scratch));
}

#[test]
fn an_unreachable_remote_fails_and_nothing_is_left() {
    let scratch = TempDir::new("unreachable-scratch");
    let missing = TempDir::new("missing-remote");
    for url in [UNREACHABLE.to_owned(), file_url(&missing)] {
        let id = "a".repeat(40);
        assert!(matches!(
            remote_file_at_revision(&url, &id, &path("README.md"), LIMIT, &scratch.0),
            Err(PortError::Failed { .. })
        ));
        assert!(matches!(
            remote_revisions(&url, &scratch.0),
            Err(PortError::Failed { .. })
        ));
    }
    assert!(is_empty(&scratch));
    let fetch = native();
    assert!(matches!(
        fetch.fetch_file_at_revision(UNREACHABLE, &"a".repeat(40), &path("README.md")),
        Err(PortError::Failed { detail, .. }) if !detail.contains("clone it first")
    ));
}

#[test]
fn a_remote_on_another_transport_is_refused_before_any_fetch() {
    let scratch = TempDir::new("scheme-scratch");
    for url in ["ssh://example.org/repo.git", "git://example.org/repo.git"] {
        let error =
            remote_file_at_revision(url, &"a".repeat(40), &path("README.md"), LIMIT, &scratch.0)
                .unwrap_err();
        assert!(
            error.to_string().contains("only http, https and file"),
            "{error}"
        );
    }
    assert!(is_empty(&scratch));
}

#[test]
fn remote_revisions_list_every_commit_from_head() {
    let (dir, scratch) = (
        TempDir::new("remote-revisions"),
        TempDir::new("revisions-scratch"),
    );
    let (one, two) = remote(&dir);
    assert_eq!(
        remote_revisions(&file_url(&dir), &scratch.0).unwrap(),
        vec![two.to_string(), one.to_string()]
    );
    assert!(is_empty(&scratch));
}

#[test]
fn an_unpermitted_remote_fails_before_any_fetch() {
    let world = World::new();
    let fetch = native();
    let mut archiver = world.archiver();
    archiver.fetch = &fetch;
    let error = archive_repository_file(
        &archiver,
        &source(UNREACHABLE, &[]),
        &"a".repeat(40),
        &path("README.md"),
    )
    .unwrap_err();
    assert_eq!(
        error,
        SourcesError::Port(PortError::NotPermitted {
            locator: UNREACHABLE.into()
        })
    );
}
