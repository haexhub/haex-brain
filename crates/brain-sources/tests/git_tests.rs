//! The native repository reader over small repositories the tests create themselves with `gix`;
//! no network, no git binary (FR-053).

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use brain_core::error::PortError;
use brain_core::ports::{FetchPort, Fetched, PortResult};
use brain_sources::fetch::DEFAULT_MAX_BYTES;
use brain_sources::git::{archive_repository, revisions, snapshot};
use common::{new_version, source, World};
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

#[test]
fn the_snapshot_carries_the_exact_commit_id_as_its_revision() {
    let dir = TempDir::new("revision");
    let repo = init(&dir);
    let id = commit(&repo, &[("README.md", b"# Demo\n")], &[], 1_700_000_000);
    let fetched = snapshot(&dir.0, &dir.locator(), DEFAULT_MAX_BYTES).unwrap();
    assert_eq!(fetched.metadata.revision, Some(id.to_string()));
    assert_eq!(id.to_string().len(), 40);
    assert_eq!(fetched.metadata.retrieved_from, dir.locator());
    assert!(fetched.metadata.content_type.is_some());
}

#[test]
fn the_snapshot_holds_every_file_in_path_order_and_is_deterministic() {
    let dir = TempDir::new("files");
    let repo = init(&dir);
    commit(
        &repo,
        &[
            ("src/lib.rs", b"pub fn f() {}\n"),
            ("README.md", b"# Demo\n"),
            ("run.sh", b"#!/bin/sh\n"),
            ("docs/guide/intro.md", b"Intro\n"),
        ],
        &[],
        1_700_000_000,
    );
    let first = snapshot(&dir.0, &dir.locator(), DEFAULT_MAX_BYTES).unwrap();
    let second = snapshot(&dir.0, &dir.locator(), DEFAULT_MAX_BYTES).unwrap();
    assert_eq!(first, second);
    let text = String::from_utf8(first.bytes).unwrap();
    let order: Vec<usize> = ["README.md", "docs/guide/intro.md", "run.sh", "src/lib.rs"]
        .iter()
        .map(|path| text.find(path).unwrap_or_else(|| panic!("{path} missing")))
        .collect();
    assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{order:?}");
    assert!(text.contains("pub fn f() {}"));
    assert!(text.contains("exec 6 10\nrun.sh\n#!/bin/sh\n"));
}

#[test]
fn a_new_commit_gives_a_new_revision_and_other_bytes() {
    let dir = TempDir::new("two-commits");
    let repo = init(&dir);
    let one = commit(&repo, &[("a.txt", b"one\n")], &[], 1_700_000_000);
    let first = snapshot(&dir.0, &dir.locator(), DEFAULT_MAX_BYTES).unwrap();
    let two = commit(&repo, &[("a.txt", b"two\n")], &[one], 1_700_000_100);
    let second = snapshot(&dir.0, &dir.locator(), DEFAULT_MAX_BYTES).unwrap();
    assert_eq!(second.metadata.revision, Some(two.to_string()));
    assert_ne!(first.bytes, second.bytes);
    assert_eq!(
        revisions(&dir.0).unwrap(),
        vec![two.to_string(), one.to_string()]
    );
}

#[test]
fn a_commit_with_the_same_files_is_still_its_own_revision() {
    let dir = TempDir::new("same-tree");
    let repo = init(&dir);
    let one = commit(&repo, &[("a.txt", b"same\n")], &[], 1_700_000_000);
    let first = snapshot(&dir.0, &dir.locator(), DEFAULT_MAX_BYTES).unwrap();
    commit(&repo, &[("a.txt", b"same\n")], &[one], 1_700_000_100);
    let second = snapshot(&dir.0, &dir.locator(), DEFAULT_MAX_BYTES).unwrap();
    assert_ne!(first.bytes, second.bytes);
}

#[test]
fn a_repository_without_a_commit_or_a_plain_directory_fails_clearly() {
    let empty = TempDir::new("empty");
    init(&empty);
    assert!(matches!(
        snapshot(&empty.0, &empty.locator(), DEFAULT_MAX_BYTES),
        Err(PortError::Failed { .. })
    ));
    let plain = TempDir::new("plain");
    std::fs::write(plain.0.join("file.txt"), b"x").unwrap();
    assert!(matches!(
        snapshot(&plain.0, &plain.locator(), DEFAULT_MAX_BYTES),
        Err(PortError::Failed { .. })
    ));
    assert!(matches!(revisions(&plain.0), Err(PortError::Failed { .. })));
}

/// A fetch port that reads local repositories natively and records nothing else.
struct LocalRepositories;

impl FetchPort for LocalRepositories {
    fn fetch(&self, locator: &str) -> PortResult<Fetched> {
        snapshot(Path::new(locator), locator, DEFAULT_MAX_BYTES)
    }

    fn list_revisions(&self, locator: &str) -> PortResult<Vec<String>> {
        revisions(Path::new(locator))
    }
}

#[test]
fn archiving_a_repository_twice_across_a_commit_keeps_both_revisions() {
    let dir = TempDir::new("archive");
    let repo = init(&dir);
    let one = commit(
        &repo,
        &[("lib.js", b"export const c = 299792458;\n")],
        &[],
        1_700_000_000,
    );
    let world = World::new();
    let locator = dir.locator();
    world.permit.allow(&locator);
    let mut archiver = world.archiver();
    archiver.fetch = &LocalRepositories;

    let first = new_version(archive_repository(&archiver, &source(&locator, &[])).unwrap());
    let two = commit(
        &repo,
        &[("lib.js", b"export const c = 3e8;\n")],
        &[one],
        1_700_000_100,
    );
    let known = [first.id];
    let second = new_version(archive_repository(&archiver, &source(&locator, &known)).unwrap());

    assert_eq!(first.revision, Some(one.to_string()));
    assert_eq!(second.revision, Some(two.to_string()));
    assert_ne!(first.id, second.id);
}
