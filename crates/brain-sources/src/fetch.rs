//! A native `FetchPort` (FR-074): web pages over `reqwest`, local files from disk, one file of a
//! local or remote repository at an exact commit through [`crate::git`]. In the vault the port is
//! the vault's own networking; permission (FR-028) is checked by the archiver before this port
//! is called.
//!
//! Access rules: requests to one host keep at least the interval that host publishes as its
//! rate limit ([`AccessRules`]); a request that comes too early is refused with the time to wait,
//! never delayed in secret. The decision is [`RateLimiter::admit`], a pure function of the
//! `ClockPort` time. Redirects are not followed: the target is another source, which needs its
//! own permission, so a redirect is a failed fetch that names its target. Bodies above a size
//! limit are refused instead of being held in memory.
//!
//! Time limits: a connect timeout, and a stall limit on the wait for the response headers and on
//! each read of the body. Nothing bounds the whole transfer, so a large body on a slow but
//! steady line completes, while a server that goes silent fails with an error naming the limit.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use brain_core::error::PortError;
use brain_core::ids::RepositoryPath;
use brain_core::ports::{ClockPort, FetchMetadata, FetchPort, Fetched, PortResult, Timestamp};
use reqwest::blocking::{Client, Response};
use reqwest::header::{HeaderName, CONTENT_TYPE, LOCATION};
use reqwest::redirect::Policy;
use reqwest::Url;

use crate::git::{self, timed_out, REMOTE_STALL_LIMIT};
use crate::web::is_web_address;

#[cfg(test)]
#[path = "fetch_tests.rs"]
mod fetch_tests;
#[cfg(test)]
#[path = "fetch_timeout_tests.rs"]
mod fetch_timeout_tests;

/// Largest body or file a fetch holds in memory: 128 MiB, the brain PDF input limit of the vault,
/// so that a PDF of about 100 MB (SC-039) is not refused at fetch time.
pub const DEFAULT_MAX_BYTES: u64 = 128 * 1024 * 1024;
/// Longest wait for the connection to a web host.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

/// The published access rules the fetch follows: the minimum time between two requests to one
/// host, per host where a source publishes one, otherwise a default.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessRules {
    pub default_interval_seconds: u32,
    /// Host name to minimum seconds between two requests.
    pub host_intervals: BTreeMap<String, u32>,
}

impl Default for AccessRules {
    fn default() -> Self {
        Self {
            default_interval_seconds: 1,
            host_intervals: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admission {
    Admitted,
    /// Ask again after this many seconds.
    Wait {
        seconds: u64,
    },
}

/// Remembers when each host was last asked and admits a request only once its interval has
/// passed for certain.
#[derive(Debug)]
pub struct RateLimiter {
    intervals: BTreeMap<String, u32>,
    default_interval: u32,
    last: Mutex<BTreeMap<String, Timestamp>>,
}

impl RateLimiter {
    pub fn new(rules: AccessRules) -> Self {
        let intervals = rules
            .host_intervals
            .into_iter()
            .map(|(host, seconds)| (host.to_ascii_lowercase(), seconds))
            .collect();
        Self {
            intervals,
            default_interval: rules.default_interval_seconds,
            last: Mutex::new(BTreeMap::new()),
        }
    }

    /// Admits a request to `host` at `now` and records it, or says how long to wait; a refused
    /// request is not recorded. The clock counts whole seconds, so `n` seconds on it may be
    /// just over `n - 1` in fact: a request is admitted only when more than the interval shows.
    /// A clock that moved back restarts the interval rather than admitting on a guess.
    pub fn admit(&self, host: &str, now: Timestamp) -> Admission {
        let host = host.to_ascii_lowercase();
        let interval = *self.intervals.get(&host).unwrap_or(&self.default_interval);
        let mut last = self
            .last
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if interval == 0 {
            last.insert(host, now);
            return Admission::Admitted;
        }
        let required = i128::from(interval) + 1;
        let elapsed = match last.get(&host) {
            None => required,
            Some(previous) => i128::from(now.unix_seconds()) - i128::from(previous.unix_seconds()),
        };
        if elapsed < 0 {
            last.insert(host, now);
            return Admission::Wait {
                seconds: u64::try_from(required).expect("u32 + 1 fits u64"),
            };
        }
        if elapsed >= required {
            last.insert(host, now);
            return Admission::Admitted;
        }
        Admission::Wait {
            seconds: u64::try_from(required - elapsed).expect("0 < wait <= u32 + 1"),
        }
    }
}

/// A native `FetchPort` over the network and the file system.
pub struct NativeFetch<C> {
    client: Client,
    limiter: RateLimiter,
    clock: C,
    max_bytes: u64,
    /// Longest wait for the response headers and for each read of the body.
    stall_limit: Duration,
}

fn failed(detail: impl std::fmt::Display) -> PortError {
    PortError::Failed {
        port: "FetchPort",
        detail: detail.to_string(),
    }
}

impl<C: ClockPort> NativeFetch<C> {
    pub fn new(rules: AccessRules, clock: C) -> PortResult<Self> {
        Self::with_timeouts(rules, clock, CONNECT_TIMEOUT, REMOTE_STALL_LIMIT)
    }

    /// The blocking reqwest client applies its timeout to the wait for the response headers and
    /// to every read of the body separately, never to the whole transfer, so that one timeout
    /// is both the response-header timeout and the stall limit.
    fn with_timeouts(
        rules: AccessRules,
        clock: C,
        connect_timeout: Duration,
        stall_limit: Duration,
    ) -> PortResult<Self> {
        let client = Client::builder()
            .redirect(Policy::none())
            .connect_timeout(connect_timeout)
            .timeout(stall_limit)
            .user_agent(concat!("haex-brain/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|error| failed(format!("cannot build the HTTP client: {error}")))?;
        Ok(Self {
            client,
            limiter: RateLimiter::new(rules),
            clock,
            max_bytes: DEFAULT_MAX_BYTES,
            stall_limit,
        })
    }

    fn fetch_web(&self, locator: &str) -> PortResult<Fetched> {
        let url =
            Url::parse(locator.trim()).map_err(|error| failed(format!("{locator}: {error}")))?;
        let host = url
            .host_str()
            .ok_or_else(|| failed(format!("{locator}: no host")))?;
        if let Admission::Wait { seconds } = self.limiter.admit(host, self.clock.now()) {
            return Err(failed(format!(
                "rate limit of {host}: next request allowed in {seconds} s"
            )));
        }
        let response = self.client.get(url).send().map_err(|error| {
            if timed_out(&error) {
                failed(format!(
                    "{locator}: no response headers within the limit of {:?}",
                    self.stall_limit
                ))
            } else {
                failed(format!("{locator}: {error}"))
            }
        })?;
        let status = response.status();
        if status.is_redirection() {
            let target =
                header(&response, LOCATION).unwrap_or_else(|| "an unnamed location".into());
            return Err(failed(format!(
                "{locator} redirects ({status}) to {target}; that is another source and needs its own permission"
            )));
        }
        if !status.is_success() {
            return Err(failed(format!("{locator}: HTTP {status}")));
        }
        let content_type = header(&response, CONTENT_TYPE);
        let retrieved_from = response.url().to_string();
        let bytes = self.read_limited(response, locator)?;
        Ok(Fetched {
            bytes,
            metadata: FetchMetadata {
                retrieved_from,
                content_type,
                revision: None,
            },
        })
    }

    fn admit_remote_repository(&self, locator: &str) -> PortResult<()> {
        let url = Url::parse(locator).map_err(|error| failed(format!("{locator}: {error}")))?;
        let host = url
            .host_str()
            .ok_or_else(|| failed(format!("{locator}: no host")))?;
        if let Admission::Wait { seconds } = self.limiter.admit(host, self.clock.now()) {
            return Err(failed(format!(
                "rate limit of {host}: next request allowed in {seconds} s"
            )));
        }
        Ok(())
    }

    fn read_limited(&self, reader: impl Read, locator: &str) -> PortResult<Vec<u8>> {
        let mut bytes = Vec::new();
        reader
            .take(self.max_bytes.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(|error| {
                if timed_out(&error) {
                    failed(format!(
                        "{locator}: transfer stalled for longer than the limit of {:?}",
                        self.stall_limit
                    ))
                } else {
                    failed(format!("{locator}: {error}"))
                }
            })?;
        if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > self.max_bytes {
            return Err(failed(format!(
                "{locator} is larger than the limit of {} bytes",
                self.max_bytes
            )));
        }
        Ok(bytes)
    }

    fn fetch_local(&self, locator: &str) -> PortResult<Fetched> {
        let path = local_path(locator)?;
        if path.is_dir() {
            return Err(failed(format!(
                "{locator} is a directory; a repository is read one file at a time, at its commit"
            )));
        }
        let metadata = path.metadata().map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => PortError::NotFound {
                port: "FetchPort",
                what: locator.to_owned(),
            },
            _ => failed(format!("{locator}: {error}")),
        })?;
        if !metadata.is_file() {
            return Err(failed(format!("{locator} is not a regular file")));
        }
        let file = File::open(&path).map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => PortError::NotFound {
                port: "FetchPort",
                what: locator.to_owned(),
            },
            _ => failed(format!("{locator}: {error}")),
        })?;
        let bytes = self.read_limited(file, locator)?;
        Ok(Fetched {
            bytes,
            metadata: FetchMetadata {
                retrieved_from: locator.to_owned(),
                content_type: content_type_of(&path).map(str::to_owned),
                revision: None,
            },
        })
    }
}

/// A header as text; bytes outside UTF-8 become replacement characters rather than dropping a
/// value the server did send.
fn header(response: &Response, name: HeaderName) -> Option<String> {
    response
        .headers()
        .get(name)
        .map(|value| String::from_utf8_lossy(value.as_bytes()).into_owned())
}

/// A `file://` address or a plain path; any other scheme is not a local file.
fn local_path(locator: &str) -> PortResult<PathBuf> {
    let locator = locator.trim();
    if locator.contains("://") {
        return Url::parse(locator)
            .ok()
            .filter(|url| url.scheme() == "file")
            .and_then(|url| url.to_file_path().ok())
            .ok_or_else(|| failed(format!("{locator}: not a web address or local path")));
    }
    Ok(PathBuf::from(locator))
}

fn content_type_of(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match extension.as_str() {
        "html" | "htm" => "text/html",
        "txt" => "text/plain",
        "md" | "markdown" => "text/markdown",
        "pdf" => "application/pdf",
        _ => return None,
    })
}

impl<C: ClockPort> FetchPort for NativeFetch<C> {
    fn fetch(&self, locator: &str) -> PortResult<Fetched> {
        if is_web_address(locator) {
            self.fetch_web(locator)
        } else {
            self.fetch_local(locator)
        }
    }

    /// Revisions of a local repository, or of a remote one at an `http` or `https` address,
    /// fetched into the system's temporary directory and removed again.
    fn list_revisions(&self, locator: &str) -> PortResult<Vec<String>> {
        if is_web_address(locator) {
            self.admit_remote_repository(locator.trim())?;
            return git::remote_revisions(locator.trim(), &std::env::temp_dir());
        }
        git::revisions(&local_path(locator)?)
    }

    /// One file of a local repository, or of a remote one at an `http` or `https` address,
    /// fetched at that commit into the system's temporary directory and removed again.
    fn fetch_file_at_revision(
        &self,
        repository: &str,
        revision: &str,
        path: &RepositoryPath,
    ) -> PortResult<Fetched> {
        if is_web_address(repository) {
            self.admit_remote_repository(repository.trim())?;
            return git::remote_file_at_revision(
                repository.trim(),
                revision,
                path,
                self.max_bytes,
                &std::env::temp_dir(),
            );
        }
        git::file_at_revision(
            &local_path(repository)?,
            repository,
            revision,
            path,
            self.max_bytes,
        )
    }
}
