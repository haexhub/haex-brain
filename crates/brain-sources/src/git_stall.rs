//! The stall limit of a remote repository fetch (FR-053): the reqwest backend of `gix` ignores
//! `http.lowSpeedLimit` and `http.lowSpeedTime`, so the limit is the reqwest client timeout,
//! which bounds the wait for each response and every read of its body.

use std::any::Any;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use brain_core::ports::PortResult;
use gix::protocol::transport::client::blocking_io::http;

use super::failed;

/// The transport options for `url` with `stall_limit` as the reqwest timeout; `None` for a
/// `file` url.
pub(super) fn stall_limited(
    repo: &gix::Repository,
    url: &str,
    stall_limit: Duration,
) -> PortResult<Option<Box<dyn Any>>> {
    let mut options = repo.transport_options(url, None).map_err(failed)?;
    if let Some(http) = options
        .as_mut()
        .and_then(|o| o.downcast_mut::<http::Options>())
    {
        let backend = http::reqwest::Options {
            configure_client: Some(Box::new(move |client| Ok(client.timeout(stall_limit)))),
            configure_request: None,
        };
        http.backend = Some(Arc::new(Mutex::new(backend)));
    }
    Ok(options)
}

/// Whether a reqwest timeout after connecting is among the causes of `error`; the web fetch of
/// `crate::fetch` uses it too.
pub(crate) fn timed_out(error: &(dyn std::error::Error + 'static)) -> bool {
    let mut cause = Some(error);
    while let Some(error) = cause {
        let inner = error
            .downcast_ref::<std::io::Error>()
            .and_then(|io| io.get_ref())
            .map_or(error, |inner| inner as &(dyn std::error::Error + 'static));
        if inner
            .downcast_ref::<reqwest::Error>()
            .is_some_and(|error| error.is_timeout() && !error.is_connect())
        {
            return true;
        }
        cause = inner.source();
    }
    false
}
