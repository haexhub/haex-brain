//! In-memory fakes of the ports for tests: a fixed clock, content-addressed memory blobs that
//! count their writes, a scripted fetch (including repository files at a revision), a scripted
//! PDF extractor, a permit list and a table of actors.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::actor::Actor;
use crate::error::PortError;
use crate::ids::{normalize_locator, BlobId, RepositoryPath};
use crate::ports::{
    ActorPort, BlobPort, ClockPort, FetchPort, Fetched, PdfText, PdfTextPort, PermitPort,
    PortResult, Timestamp,
};

#[cfg(test)]
#[path = "ports_fakes_tests.rs"]
mod ports_fakes_tests;

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A clock that only moves when told to.
#[derive(Debug)]
pub struct FixedClock(Mutex<Timestamp>);

impl FixedClock {
    pub fn new(now: Timestamp) -> Self {
        Self(Mutex::new(now))
    }

    pub fn advance_seconds(&self, seconds: i64) {
        let mut now = locked(&self.0);
        *now = Timestamp::from_unix_seconds(now.unix_seconds() + seconds);
    }
}

impl ClockPort for FixedClock {
    fn now(&self) -> Timestamp {
        *locked(&self.0)
    }
}

#[derive(Debug, Default)]
struct BlobStore {
    blobs: BTreeMap<BlobId, Vec<u8>>,
    writes: usize,
}

#[derive(Debug, Default)]
pub struct MemoryBlobs(Mutex<BlobStore>);

impl MemoryBlobs {
    pub fn new() -> Self {
        Self::default()
    }

    /// Every `put` so far, repeated ones included, so a test can assert that no full copy was
    /// written.
    pub fn writes(&self) -> usize {
        locked(&self.0).writes
    }

    pub fn len(&self) -> usize {
        locked(&self.0).blobs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

fn blob_not_found(id: &BlobId) -> PortError {
    PortError::NotFound {
        port: "BlobPort",
        what: id.to_string(),
    }
}

impl BlobPort for MemoryBlobs {
    fn put(&self, bytes: &[u8]) -> PortResult<BlobId> {
        let id = BlobId::of(bytes);
        let mut store = locked(&self.0);
        store.writes += 1;
        store.blobs.insert(id.clone(), bytes.to_vec());
        Ok(id)
    }

    fn get(&self, id: &BlobId) -> PortResult<Vec<u8>> {
        locked(&self.0)
            .blobs
            .get(id)
            .cloned()
            .ok_or_else(|| blob_not_found(id))
    }

    fn exists(&self, id: &BlobId) -> PortResult<bool> {
        Ok(locked(&self.0).blobs.contains_key(id))
    }

    fn delete(&self, id: &BlobId) -> PortResult<()> {
        locked(&self.0)
            .blobs
            .remove(id)
            .map(|_| ())
            .ok_or_else(|| blob_not_found(id))
    }
}

/// Repository, revision and path of a file read.
type FileKey = (String, String, String);

fn file_key(repository: &str, revision: &str, path: &RepositoryPath) -> FileKey {
    (
        repository.to_owned(),
        revision.to_owned(),
        path.as_str().to_owned(),
    )
}

#[derive(Debug, Default)]
struct FetchScript {
    answers: BTreeMap<String, PortResult<Fetched>>,
    files: BTreeMap<FileKey, PortResult<Fetched>>,
    revisions: BTreeMap<String, Vec<String>>,
    calls: Vec<String>,
    file_calls: Vec<FileKey>,
}

/// A fetch that answers from a script and records every call, including the ones it cannot
/// answer.
#[derive(Debug, Default)]
pub struct ScriptedFetch(Mutex<FetchScript>);

impl ScriptedFetch {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets (or replaces) the answer for a locator.
    pub fn respond(&self, locator: &str, fetched: Fetched) {
        locked(&self.0)
            .answers
            .insert(locator.to_owned(), Ok(fetched));
    }

    pub fn fail(&self, locator: &str, error: PortError) {
        locked(&self.0)
            .answers
            .insert(locator.to_owned(), Err(error));
    }

    pub fn set_revisions(&self, locator: &str, revisions: Vec<String>) {
        locked(&self.0)
            .revisions
            .insert(locator.to_owned(), revisions);
    }

    /// Sets (or replaces) the answer for one file of a repository at a revision.
    pub fn respond_file(
        &self,
        repository: &str,
        revision: &str,
        path: &RepositoryPath,
        fetched: Fetched,
    ) {
        locked(&self.0)
            .files
            .insert(file_key(repository, revision, path), Ok(fetched));
    }

    pub fn fail_file(
        &self,
        repository: &str,
        revision: &str,
        path: &RepositoryPath,
        error: PortError,
    ) {
        locked(&self.0)
            .files
            .insert(file_key(repository, revision, path), Err(error));
    }

    /// Locators of every call so far, in order; a file read counts with its repository.
    pub fn calls(&self) -> Vec<String> {
        locked(&self.0).calls.clone()
    }

    /// Repository, revision and path of every file read so far, in order.
    pub fn file_calls(&self) -> Vec<(String, String, String)> {
        locked(&self.0).file_calls.clone()
    }
}

fn fetch_not_found(locator: &str) -> PortError {
    PortError::NotFound {
        port: "FetchPort",
        what: locator.to_owned(),
    }
}

impl FetchPort for ScriptedFetch {
    fn fetch(&self, locator: &str) -> PortResult<Fetched> {
        let mut script = locked(&self.0);
        script.calls.push(locator.to_owned());
        script
            .answers
            .get(locator)
            .cloned()
            .unwrap_or_else(|| Err(fetch_not_found(locator)))
    }

    fn list_revisions(&self, locator: &str) -> PortResult<Vec<String>> {
        let mut script = locked(&self.0);
        script.calls.push(locator.to_owned());
        script
            .revisions
            .get(locator)
            .cloned()
            .ok_or_else(|| fetch_not_found(locator))
    }

    fn fetch_file_at_revision(
        &self,
        repository: &str,
        revision: &str,
        path: &RepositoryPath,
    ) -> PortResult<Fetched> {
        let key = file_key(repository, revision, path);
        let mut script = locked(&self.0);
        script.calls.push(repository.to_owned());
        script.file_calls.push(key.clone());
        script.files.get(&key).cloned().unwrap_or_else(|| {
            Err(fetch_not_found(&format!(
                "{repository} at {revision}: {}",
                path.as_str()
            )))
        })
    }
}

/// Returns scripted text for exact input bytes; anything else counts as "no usable text".
#[derive(Debug, Default)]
pub struct FakePdfText(Mutex<BTreeMap<Vec<u8>, PdfText>>);

impl FakePdfText {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn respond(&self, bytes: &[u8], text: PdfText) {
        locked(&self.0).insert(bytes.to_vec(), text);
    }
}

impl PdfTextPort for FakePdfText {
    fn extract(&self, bytes: &[u8]) -> PortResult<PdfText> {
        locked(&self.0)
            .get(bytes)
            .cloned()
            .ok_or_else(|| PortError::Failed {
                port: "PdfTextPort",
                detail: "no usable text".into(),
            })
    }
}

/// Permits exactly the locators it was told about, compared after normalisation.
#[derive(Debug, Default)]
pub struct FakePermit(Mutex<BTreeSet<String>>);

impl FakePermit {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn allow(&self, locator: &str) {
        locked(&self.0).insert(normalize_locator(locator));
    }
}

impl PermitPort for FakePermit {
    fn is_permitted(&self, locator: &str) -> PortResult<bool> {
        Ok(locked(&self.0).contains(&normalize_locator(locator)))
    }
}

#[derive(Debug, Default)]
pub struct FakeActors(Mutex<BTreeMap<String, Actor>>);

impl FakeActors {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&self, caller: &str, actor: Actor) {
        locked(&self.0).insert(caller.to_owned(), actor);
    }
}

impl ActorPort for FakeActors {
    fn resolve(&self, caller: &str) -> PortResult<Actor> {
        locked(&self.0)
            .get(caller)
            .cloned()
            .ok_or_else(|| PortError::NotFound {
                port: "ActorPort",
                what: caller.to_owned(),
            })
    }
}
