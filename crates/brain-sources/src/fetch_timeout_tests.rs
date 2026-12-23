//! The size limit at its edge and the time limits of a web fetch (SC-039, FR-053). The time
//! limits are shortened to one second so the tests prove the behaviour in a few seconds; the
//! production values are `CONNECT_TIMEOUT` and `REMOTE_STALL_LIMIT`.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use brain_core::ports_fakes::FixedClock;

use super::fetch_tests::{response, serve};
use super::*;

const LIMIT: Duration = Duration::from_secs(1);
/// Generous upper bound for a fetch that must give up after `LIMIT`, so a loaded machine does
/// not make the tests flaky.
const GIVES_UP_WITHIN: Duration = Duration::from_secs(5);

fn short_limits() -> NativeFetch<FixedClock> {
    NativeFetch::with_timeouts(
        AccessRules::default(),
        FixedClock::new(Timestamp::from_unix_seconds(1_000)),
        LIMIT,
        LIMIT,
    )
    .unwrap()
}

/// Accepts one connection, reads the request head and hands the connection to `behave`.
fn serve_with(behave: impl FnOnce(TcpStream) + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    std::thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else {
            return;
        };
        let mut request = Vec::new();
        let mut buffer = [0u8; 1024];
        while !request.windows(4).any(|window| window == b"\r\n\r\n") {
            match stream.read(&mut buffer) {
                Ok(0) | Err(_) => return,
                Ok(n) => request.extend_from_slice(&buffer[..n]),
            }
        }
        behave(stream);
    });
    base
}

/// Keeps the connection open without sending anything until the client closes it.
fn hold_open(mut stream: TcpStream) {
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let _ = stream.read(&mut [0u8; 64]);
}

#[test]
fn a_body_just_under_the_size_limit_is_returned() {
    let body = [b'x'; 16];
    let (base, _) = serve(vec![response("200 OK", &[], &body)]);
    let mut fetch = short_limits();
    fetch.max_bytes = 16;
    assert_eq!(fetch.fetch(&format!("{base}/edge")).unwrap().bytes, body);
}

#[test]
fn a_body_just_over_the_size_limit_is_refused_naming_the_limit() {
    let (base, _) = serve(vec![response("200 OK", &[], &[b'x'; 17])]);
    let mut fetch = short_limits();
    fetch.max_bytes = 16;
    let error = fetch.fetch(&format!("{base}/edge")).unwrap_err();
    assert!(
        matches!(&error, PortError::Failed { port: "FetchPort", detail }
            if detail.contains("larger than the limit of 16 bytes")),
        "{error:?}"
    );
}

#[test]
fn a_body_that_trickles_steadily_past_the_stall_limit_completes() {
    // Maps to "a body that trickles steadily past 60 s completes": the stall limit stands for
    // the former whole-transfer timeout of 60 s, scaled down to 1 s. The body takes three times
    // that limit in all, while no gap between two bytes comes near it, so it completes only
    // because no limit bounds the whole transfer.
    const BYTES: usize = 20;
    const GAP: Duration = Duration::from_millis(150);
    let base = serve_with(|mut stream| {
        stream.set_nodelay(true).unwrap();
        let head =
            format!("HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {BYTES}\r\n\r\n");
        if stream.write_all(head.as_bytes()).is_err() {
            return;
        }
        for _ in 0..BYTES {
            std::thread::sleep(GAP);
            if stream.write_all(b"x").is_err() {
                return;
            }
        }
    });
    let started = Instant::now();
    let fetched = short_limits().fetch(&format!("{base}/slow")).unwrap();
    let elapsed = started.elapsed();
    assert_eq!(fetched.bytes, [b'x'; BYTES]);
    assert!(elapsed >= 3 * LIMIT, "took only {elapsed:?}");
}

#[test]
fn a_server_that_sends_no_response_headers_fails_within_the_response_header_timeout() {
    let base = serve_with(hold_open);
    let started = Instant::now();
    let error = short_limits().fetch(&format!("{base}/silent")).unwrap_err();
    let elapsed = started.elapsed();
    assert!(
        elapsed >= LIMIT && elapsed < GIVES_UP_WITHIN,
        "took {elapsed:?}"
    );
    assert!(
        matches!(&error, PortError::Failed { port: "FetchPort", detail }
            if detail.contains("no response headers within the limit of 1s")),
        "{error:?}"
    );
}

#[test]
fn a_body_that_stops_arriving_fails_on_the_stall_limit() {
    let base = serve_with(|mut stream| {
        let head =
            b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 1000\r\n\r\nfirst bytes";
        if stream.write_all(head).is_ok() {
            hold_open(stream);
        }
    });
    let started = Instant::now();
    let error = short_limits()
        .fetch(&format!("{base}/stalled"))
        .unwrap_err();
    let elapsed = started.elapsed();
    assert!(
        elapsed >= LIMIT && elapsed < GIVES_UP_WITHIN,
        "took {elapsed:?}"
    );
    assert!(
        matches!(&error, PortError::Failed { port: "FetchPort", detail }
            if detail.contains("transfer stalled for longer than the limit of 1s")),
        "{error:?}"
    );
}
