//! The host of the command-line tool: config, data directory, database, device and the CLI
//! implementations of the host ports. Opening it is the start of every command: it applies the
//! pending removals, refreshes this device's archive location report and runs upkeep (FR-048,
//! FR-061, FR-093).

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use brain_core::credibility::Rules;
use brain_core::freshness::FreshnessPolicy;
use brain_core::lang::Vocabulary;
use brain_core::ports::{ClockPort, Timestamp};
use brain_core::settings::Settings;
use brain_kb::Env;
use brain_sources::fetch::{AccessRules, NativeFetch};
use brain_sources::pdf_port::NativePdfText;
use brain_sources::permit::SettingsPermit;
use brain_store::{archive_report, history_removal, migrate};
use rusqlite::Connection;

use crate::args::Global;
use crate::blobs::{DirBlobs, BLOB_DIR};
use crate::config::Config;
use crate::device;
use crate::error::{CliError, CliResult};

#[cfg(test)]
#[path = "host_tests.rs"]
mod host_tests;

/// Name of the database file in the data directory.
pub const DATABASE_FILE: &str = "brain.sqlite";

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl ClockPort for SystemClock {
    fn now(&self) -> Timestamp {
        let seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs());
        Timestamp::from_unix_seconds(i64::try_from(seconds).unwrap_or(i64::MAX))
    }
}

/// The database and, apart from it, everything the facade needs, so that a command can borrow the
/// connection mutably next to the [`Env`].
pub struct Host {
    pub conn: Connection,
    pub ports: Ports,
}

pub struct Ports {
    settings: Settings,
    device: String,
    vocabulary: Vocabulary,
    freshness: FreshnessPolicy,
    rules: Rules,
    permit: SettingsPermit,
    fetch: NativeFetch<SystemClock>,
    pdf: NativePdfText,
    blobs: DirBlobs,
    clock: SystemClock,
}

fn data_dir(global: &Global, config: &Config) -> CliResult<PathBuf> {
    global
        .data
        .clone()
        .or_else(|| config.data_dir.clone())
        .ok_or_else(|| {
            CliError::usage("no data directory: pass --data or set data_dir in the config")
        })
}

fn builtin<T, E: std::fmt::Display>(what: &str, loaded: Result<T, E>) -> CliResult<T> {
    loaded.map_err(|error| CliError::port(format!("built-in {what}: {error}")))
}

impl Host {
    pub fn open(global: &Global) -> CliResult<Self> {
        let config = match &global.config {
            Some(path) => Config::load(path)?,
            None => Config::default(),
        };
        let data = data_dir(global, &config)?;
        std::fs::create_dir_all(&data).map_err(|error| {
            CliError::port(format!("cannot create {}: {error}", data.display()))
        })?;
        let device = device::device_id(&data)?;
        let mut conn = Connection::open(data.join(DATABASE_FILE))?;
        conn.pragma_update(None, "foreign_keys", true)?;
        migrate::apply_cli_known_devices(&conn)?;
        migrate::migrate(&mut conn, &migrate::shared_migrations()?)?;
        device::register(&conn, device)?;
        let clock = SystemClock;
        let fetch = NativeFetch::new(AccessRules::default(), clock)
            .map_err(|error| CliError::port(error.to_string()))?;
        let ports = Ports {
            permit: SettingsPermit::new(&config.settings),
            settings: config.settings,
            device: device.to_string(),
            vocabulary: builtin("language data", Vocabulary::builtin())?,
            freshness: builtin("freshness policy", FreshnessPolicy::builtin())?,
            rules: builtin("credibility rules", Rules::builtin())?,
            fetch,
            pdf: NativePdfText,
            blobs: DirBlobs::new(data.join(BLOB_DIR)),
            clock,
        };
        let mut host = Self { conn, ports };
        host.start()?;
        Ok(host)
    }

    /// The steps of every start; each is safe to repeat.
    fn start(&mut self) -> CliResult<()> {
        let ports = &self.ports;
        history_removal::apply_pending_removals(
            &self.conn,
            &ports.blobs,
            &ports.device,
            &ports.clock,
        )?;
        archive_report::refresh(&self.conn, &ports.device, &ports.clock)?;
        brain_kb::upkeep::run(&mut self.conn, &ports.env())?;
        Ok(())
    }
}

impl Ports {
    pub fn env(&self) -> Env<'_> {
        Env {
            permit: &self.permit,
            fetch: &self.fetch,
            pdf: &self.pdf,
            blobs: &self.blobs,
            clock: &self.clock,
            settings: &self.settings,
            vocabulary: &self.vocabulary,
            freshness: &self.freshness,
            rules: &self.rules,
            device: &self.device,
        }
    }
}
