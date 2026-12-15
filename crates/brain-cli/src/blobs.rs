//! `BlobPort` of the command-line tool: the files of full copies under `<data>/brain/`, one file
//! per sha256 (FR-096). The directory is created with the first file, so a data directory
//! without a full copy has no `brain/` at all.

use std::io::ErrorKind;
use std::path::PathBuf;

use brain_core::error::PortError;
use brain_core::ids::BlobId;
use brain_core::ports::{BlobPort, PortResult};
use uuid::Uuid;

#[cfg(test)]
#[path = "blobs_tests.rs"]
mod blobs_tests;

/// Name of the full-copy directory inside the data directory.
pub const BLOB_DIR: &str = "brain";

pub struct DirBlobs {
    dir: PathBuf,
}

fn failed(error: std::io::Error) -> PortError {
    PortError::Failed {
        port: "BlobPort",
        detail: error.to_string(),
    }
}

fn not_found(id: &BlobId) -> PortError {
    PortError::NotFound {
        port: "BlobPort",
        what: id.to_string(),
    }
}

impl DirBlobs {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    fn path(&self, id: &BlobId) -> PathBuf {
        self.dir.join(id.as_str())
    }
}

impl BlobPort for DirBlobs {
    fn put(&self, bytes: &[u8]) -> PortResult<BlobId> {
        let id = BlobId::of(bytes);
        let path = self.path(&id);
        if path.is_file() {
            if std::fs::read(&path).map_err(failed)? == bytes {
                return Ok(id);
            }
        }
        std::fs::create_dir_all(&self.dir).map_err(failed)?;
        // Written beside the target and renamed, so a file under its hash is always complete.
        let partial = self.dir.join(format!(".{id}.{}", Uuid::new_v4()));
        std::fs::write(&partial, bytes).map_err(failed)?;
        std::fs::rename(&partial, &path).map_err(|error| {
            let _ = std::fs::remove_file(&partial);
            failed(error)
        })?;
        Ok(id)
    }

    fn get(&self, id: &BlobId) -> PortResult<Vec<u8>> {
        std::fs::read(self.path(id)).map_err(|error| match error.kind() {
            ErrorKind::NotFound => not_found(id),
            _ => failed(error),
        })
    }

    fn exists(&self, id: &BlobId) -> PortResult<bool> {
        Ok(self.path(id).is_file())
    }

    fn delete(&self, id: &BlobId) -> PortResult<()> {
        std::fs::remove_file(self.path(id)).map_err(|error| match error.kind() {
            ErrorKind::NotFound => not_found(id),
            _ => failed(error),
        })
    }
}
