use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use brain_core::ports_fakes::FixedClock;

use super::*;

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_unix_seconds(seconds)
}

fn rules(default: u32, hosts: &[(&str, u32)]) -> AccessRules {
    AccessRules {
        default_interval_seconds: default,
        host_intervals: hosts
            .iter()
            .map(|(host, seconds)| ((*host).to_owned(), *seconds))
            .collect(),
    }
}

#[test]
fn the_first_request_to_a_host_is_admitted() {
    let limiter = RateLimiter::new(rules(5, &[]));
    assert_eq!(limiter.admit("example.org", at(100)), Admission::Admitted);
}

#[test]
fn a_second_request_waits_until_a_whole_interval_has_surely_passed() {
    let limiter = RateLimiter::new(rules(5, &[]));
    assert_eq!(limiter.admit("example.org", at(100)), Admission::Admitted);
    // Whole seconds hide the fraction: five seconds on the clock can be just over four.
    assert_eq!(
        limiter.admit("example.org", at(100)),
        Admission::Wait { seconds: 6 }
    );
    assert_eq!(
        limiter.admit("example.org", at(105)),
        Admission::Wait { seconds: 1 }
    );
    assert_eq!(limiter.admit("example.org", at(106)), Admission::Admitted);
    assert_eq!(
        limiter.admit("example.org", at(107)),
        Admission::Wait { seconds: 5 }
    );
}

#[test]
fn a_refused_request_does_not_move_the_interval() {
    let limiter = RateLimiter::new(rules(5, &[]));
    limiter.admit("example.org", at(100));
    limiter.admit("example.org", at(103));
    assert_eq!(limiter.admit("example.org", at(106)), Admission::Admitted);
}

#[test]
fn a_host_follows_its_own_published_rule_and_hosts_are_independent() {
    let limiter = RateLimiter::new(rules(1, &[("api.example.org", 60)]));
    assert_eq!(limiter.admit("api.example.org", at(0)), Admission::Admitted);
    assert_eq!(
        limiter.admit("other.example.org", at(0)),
        Admission::Admitted
    );
    assert_eq!(
        limiter.admit("other.example.org", at(2)),
        Admission::Admitted
    );
    assert_eq!(
        limiter.admit("api.example.org", at(30)),
        Admission::Wait { seconds: 31 }
    );
    assert_eq!(
        limiter.admit("api.example.org", at(61)),
        Admission::Admitted
    );
}

#[test]
fn host_names_are_compared_without_case() {
    let limiter = RateLimiter::new(rules(1, &[("API.Example.org", 60)]));
    assert_eq!(limiter.admit("api.example.ORG", at(0)), Admission::Admitted);
    assert_eq!(
        limiter.admit("Api.Example.Org", at(10)),
        Admission::Wait { seconds: 51 }
    );
}

#[test]
fn an_interval_of_zero_admits_every_request() {
    let limiter = RateLimiter::new(rules(0, &[]));
    for _ in 0..3 {
        assert_eq!(limiter.admit("example.org", at(100)), Admission::Admitted);
    }
}

#[test]
fn a_clock_that_moved_back_restarts_the_interval_instead_of_admitting() {
    let limiter = RateLimiter::new(rules(5, &[]));
    limiter.admit("example.org", at(1_000));
    assert_eq!(
        limiter.admit("example.org", at(10)),
        Admission::Wait { seconds: 6 }
    );
    assert_eq!(
        limiter.admit("example.org", at(15)),
        Admission::Wait { seconds: 1 }
    );
    assert_eq!(limiter.admit("example.org", at(16)), Admission::Admitted);
}

#[test]
fn extreme_timestamps_neither_overflow_nor_admit_early() {
    let limiter = RateLimiter::new(rules(u32::MAX, &[]));
    assert_eq!(
        limiter.admit("example.org", at(i64::MIN)),
        Admission::Admitted
    );
    assert_eq!(
        limiter.admit("example.org", at(i64::MAX)),
        Admission::Admitted
    );
    assert_eq!(
        limiter.admit("example.org", at(i64::MAX)),
        Admission::Wait {
            seconds: u64::from(u32::MAX) + 1
        }
    );
    let back = RateLimiter::new(rules(u32::MAX, &[]));
    back.admit("example.org", at(i64::MAX));
    assert_eq!(
        back.admit("example.org", at(i64::MIN)),
        Admission::Wait {
            seconds: u64::from(u32::MAX) + 1
        }
    );
}

/// Serves the given raw responses, one per connection, and counts the requests it read.
pub(super) fn serve(responses: Vec<Vec<u8>>) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let count = Arc::new(AtomicUsize::new(0));
    let served = Arc::clone(&count);
    std::thread::spawn(move || {
        for response in responses {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let mut request = Vec::new();
            let mut buffer = [0u8; 1024];
            while !request.windows(4).any(|window| window == b"\r\n\r\n") {
                match stream.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => request.extend_from_slice(&buffer[..n]),
                }
            }
            served.fetch_add(1, Ordering::SeqCst);
            let _ = stream.write_all(&response);
        }
    });
    (base, count)
}

pub(super) fn response(status: &str, headers: &[&str], body: &[u8]) -> Vec<u8> {
    let mut text = format!("HTTP/1.1 {status}\r\nConnection: close\r\n");
    for header in headers {
        text.push_str(header);
        text.push_str("\r\n");
    }
    text.push_str(&format!("Content-Length: {}\r\n\r\n", body.len()));
    let mut bytes = text.into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

fn native(rules: AccessRules) -> NativeFetch<FixedClock> {
    NativeFetch::new(rules, FixedClock::new(at(1_000))).unwrap()
}

#[test]
fn a_page_is_fetched_with_its_content_type_and_address() {
    let body = b"<html><p>hello</p></html>";
    let (base, count) = serve(vec![response(
        "200 OK",
        &["Content-Type: text/html; charset=utf-8"],
        body,
    )]);
    let locator = format!("{base}/page");
    let fetched = native(AccessRules::default()).fetch(&locator).unwrap();
    assert_eq!(fetched.bytes, body);
    assert_eq!(
        fetched.metadata.content_type.as_deref(),
        Some("text/html; charset=utf-8")
    );
    assert_eq!(fetched.metadata.retrieved_from, locator);
    assert_eq!(fetched.metadata.revision, None);
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[test]
fn a_content_type_that_is_not_plain_ascii_is_still_recorded() {
    let mut raw = response("200 OK", &[], b"body");
    let header_end = raw.windows(2).position(|pair| pair == b"\r\n").unwrap() + 2;
    raw.splice(
        header_end..header_end,
        b"Content-Type: text/plain; title=caf\xe9\r\n"
            .iter()
            .copied(),
    );
    let (base, _) = serve(vec![raw]);
    let fetched = native(AccessRules::default())
        .fetch(&format!("{base}/latin1"))
        .unwrap();
    assert_eq!(
        fetched.metadata.content_type.as_deref(),
        Some("text/plain; title=caf\u{fffd}")
    );
}

#[test]
fn an_error_status_is_a_failed_fetch_naming_the_status() {
    let (base, _) = serve(vec![response("404 Not Found", &[], b"gone")]);
    let error = native(AccessRules::default())
        .fetch(&format!("{base}/missing"))
        .unwrap_err();
    assert!(
        matches!(&error, PortError::Failed { port: "FetchPort", detail } if detail.contains("404")),
        "{error:?}"
    );
}

#[test]
fn a_redirect_is_not_followed_because_its_target_is_another_source() {
    let (base, count) = serve(vec![
        response(
            "301 Moved Permanently",
            &["Location: http://localhost/elsewhere"],
            b"",
        ),
        response("200 OK", &[], b"should not be fetched"),
    ]);
    let error = native(AccessRules::default())
        .fetch(&format!("{base}/old"))
        .unwrap_err();
    assert!(
        matches!(&error, PortError::Failed { detail, .. } if detail.contains("http://localhost/elsewhere")),
        "{error:?}"
    );
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[test]
fn a_second_fetch_within_the_interval_is_refused_before_any_request() {
    let (base, count) = serve(vec![
        response("200 OK", &[], b"one"),
        response("200 OK", &[], b"two"),
    ]);
    let fetch = native(rules(30, &[]));
    fetch.fetch(&format!("{base}/a")).unwrap();
    let error = fetch.fetch(&format!("{base}/b")).unwrap_err();
    assert!(
        matches!(&error, PortError::Failed { detail, .. } if detail.contains("31 s")),
        "{error:?}"
    );
    assert_eq!(count.load(Ordering::SeqCst), 1);
    fetch.clock.advance_seconds(31);
    assert_eq!(fetch.fetch(&format!("{base}/b")).unwrap().bytes, b"two");
}

#[test]
fn a_body_above_the_size_limit_is_refused() {
    let (base, _) = serve(vec![response("200 OK", &[], &[b'x'; 64])]);
    let mut fetch = native(AccessRules::default());
    fetch.max_bytes = 16;
    let error = fetch.fetch(&format!("{base}/big")).unwrap_err();
    assert!(
        matches!(&error, PortError::Failed { detail, .. } if detail.contains("16")),
        "{error:?}"
    );
}

#[test]
fn an_unreachable_host_is_a_failed_fetch() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let error = native(AccessRules::default())
        .fetch(&format!("http://127.0.0.1:{port}/"))
        .unwrap_err();
    assert!(
        matches!(
            error,
            PortError::Failed {
                port: "FetchPort",
                ..
            }
        ),
        "{error:?}"
    );
}

struct TempDir(std::path::PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("brain-sources-fetch-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_local_text_file_is_read_with_a_content_type_from_its_name() {
    let dir = TempDir::new("file");
    let path = dir.0.join("notes.md");
    std::fs::write(&path, b"# Notes").unwrap();
    let locator = path.to_str().unwrap();
    let fetched = native(AccessRules::default()).fetch(locator).unwrap();
    assert_eq!(fetched.bytes, b"# Notes");
    assert_eq!(
        fetched.metadata.content_type.as_deref(),
        Some("text/markdown")
    );
    assert_eq!(fetched.metadata.retrieved_from, locator);
    let as_url = format!("file://{locator}");
    assert_eq!(
        native(AccessRules::default()).fetch(&as_url).unwrap().bytes,
        b"# Notes"
    );
}

#[test]
fn a_local_file_above_the_size_limit_or_missing_is_refused() {
    let dir = TempDir::new("big-file");
    let path = dir.0.join("big.txt");
    std::fs::write(&path, [b'x'; 64]).unwrap();
    let mut fetch = native(AccessRules::default());
    fetch.max_bytes = 16;
    assert!(matches!(
        fetch.fetch(path.to_str().unwrap()),
        Err(PortError::Failed { .. })
    ));
    let missing = dir.0.join("missing.txt");
    assert!(matches!(
        native(AccessRules::default()).fetch(missing.to_str().unwrap()),
        Err(PortError::NotFound { .. })
    ));
}

#[test]
fn a_directory_that_is_no_repository_is_refused() {
    let dir = TempDir::new("plain-dir");
    let fetch = native(AccessRules::default());
    let locator = dir.0.to_str().unwrap();
    assert!(matches!(
        fetch.fetch(locator),
        Err(PortError::Failed { .. })
    ));
    assert!(matches!(
        fetch.list_revisions(locator),
        Err(PortError::Failed { .. })
    ));
}

#[test]
fn revisions_of_a_web_address_are_fetched_from_the_remote() {
    // Nothing listens on port 1: the fetch is tried and fails without leaving the machine.
    let error = native(AccessRules::default())
        .list_revisions("http://127.0.0.1:1/repo.git")
        .unwrap_err();
    assert!(
        matches!(&error, PortError::Failed { detail, .. } if !detail.contains("clone it first")),
        "{error:?}"
    );
}

#[test]
fn remote_repository_operations_share_the_host_rate_limit() {
    let fetch = native(rules(30, &[]));
    let locator = "http://127.0.0.1:1/repo.git";
    assert!(matches!(
        fetch.list_revisions(locator),
        Err(PortError::Failed { .. })
    ));
    let error = fetch
        .fetch_file_at_revision(
            locator,
            &"a".repeat(40),
            &RepositoryPath::parse("README.md").unwrap(),
        )
        .unwrap_err();
    assert!(matches!(
        error,
        PortError::Failed { detail, .. } if detail.contains("rate limit") && detail.contains("31 s")
    ));
}

#[cfg(unix)]
#[test]
fn a_special_file_is_refused_without_waiting_for_a_writer() {
    let dir = TempDir::new("fifo");
    let path = dir.0.join("notes.txt");
    let made = std::process::Command::new("mkfifo")
        .arg(&path)
        .status()
        .unwrap();
    assert!(made.success());
    let locator = path.to_str().unwrap().to_owned();
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(native(AccessRules::default()).fetch(&locator));
    });
    let result = receiver
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("a FIFO without a writer must be refused, not opened and waited on");
    assert!(
        matches!(result, Err(PortError::Failed { .. })),
        "{result:?}"
    );
}
