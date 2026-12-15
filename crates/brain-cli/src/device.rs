//! The device id of this data directory (T024a): created once, written to the data directory and
//! registered in the CLI's `known_devices` stub before any device-scoped write, as the vault
//! registers its own devices.

use std::path::{Path, PathBuf};

use rusqlite::Connection;
use thiserror::Error;
use uuid::Uuid;

#[cfg(test)]
#[path = "device_tests.rs"]
mod device_tests;

/// File in the data directory that holds the device id.
pub const DEVICE_FILE: &str = "device-id";

#[derive(Debug, Error)]
pub enum DeviceError {
    #[error("cannot read or write {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path} does not hold a device id; fix or remove it")]
    Damaged { path: PathBuf },
}

/// The device id written in `data_dir`, created and written down when there is none yet. A file
/// that holds anything else is reported, never replaced: a new id would make this directory a
/// different device for every synchronised record that names the old one.
pub fn device_id(data_dir: &Path) -> Result<Uuid, DeviceError> {
    let path = data_dir.join(DEVICE_FILE);
    let io = |source| DeviceError::Io {
        path: path.clone(),
        source,
    };
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            return Uuid::parse_str(text.trim())
                .map_err(|_| DeviceError::Damaged { path: path.clone() })
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(io(error)),
    }
    let id = Uuid::new_v4();
    // `create_new` keeps a concurrent first run from overwriting an id another run wrote.
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .and_then(|mut file| std::io::Write::write_all(&mut file, format!("{id}\n").as_bytes()));
    match written {
        Ok(()) => Ok(id),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => device_id(data_dir),
        Err(error) => Err(io(error)),
    }
}

/// Registers the device in the CLI's `known_devices` stub; registering it again changes nothing.
pub fn register(conn: &Connection, device: Uuid) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO known_devices (vault_device_uuid) VALUES (?1)
         ON CONFLICT (vault_device_uuid) DO NOTHING",
        [device.to_string()],
    )?;
    Ok(())
}
