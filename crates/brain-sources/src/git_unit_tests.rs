use super::{fetch_remote, TempDir};
use gix::objs::tree::{Entry, EntryKind};
use std::io::{ErrorKind, Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[test]
fn scratch_directories_are_owner_only() {
    let scratch = TempDir::new(&std::env::temp_dir()).unwrap();
    let mode = std::fs::metadata(&scratch.0).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o700);
}

struct TestDir(PathBuf);

impl TestDir {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "brain-git-byte-budget-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn remote_with_large_blob(path: &Path, bytes: usize) {
    let repo = gix::init_bare(path).unwrap();
    let blob = repo.write_blob(vec![42; bytes]).unwrap().detach();
    let tree = repo
        .write_object(&gix::objs::Tree {
            entries: vec![Entry {
                mode: EntryKind::Blob.into(),
                filename: "large.bin".into(),
                oid: blob,
            }],
        })
        .unwrap()
        .detach();
    let signature = gix::actor::Signature {
        name: "Tester".into(),
        email: "tester@example.org".into(),
        time: gix::date::Time::new(1_700_000_000, 0),
    };
    let mut committer_time = gix::date::parse::TimeBuf::default();
    let mut author_time = gix::date::parse::TimeBuf::default();
    repo.commit_as(
        signature.to_ref(&mut committer_time),
        signature.to_ref(&mut author_time),
        "HEAD",
        "large blob",
        tree,
        std::iter::empty::<gix::ObjectId>(),
    )
    .unwrap();
}

#[test]
fn remote_pack_limit_interrupts_the_receive_and_removes_scratch_data() {
    let temp = TestDir::new();
    let remote = temp.0.join("remote.git");
    let scratch = temp.0.join("scratch");
    std::fs::create_dir(&scratch).unwrap();
    remote_with_large_blob(&remote, 256 * 1024);
    let url = format!("file://{}", remote.display());

    let error = match fetch_remote(&url, "HEAD", false, &scratch, 1, Duration::MAX) {
        Ok(_) => panic!("the pack exceeds the test budget"),
        Err(error) => error,
    };
    assert!(matches!(
        error,
        brain_core::error::PortError::Failed { detail, .. }
            if detail.contains("received Git pack exceeds the limit of 1 bytes")
    ));
    assert!(std::fs::read_dir(scratch).unwrap().next().is_none());
}

#[test]
fn an_object_that_unpacks_far_beyond_the_pack_limit_is_refused() {
    let temp = TestDir::new();
    let remote = temp.0.join("remote.git");
    let scratch = temp.0.join("scratch");
    std::fs::create_dir(&scratch).unwrap();
    // 8 MiB of one byte pack into a few KiB, well under the limit of the pack.
    remote_with_large_blob(&remote, 8 * 1024 * 1024);
    let url = format!("file://{}", remote.display());
    let fetch = |limit| fetch_remote(&url, "HEAD", false, &scratch, limit, Duration::MAX);

    assert!(fetch(1024 * 1024).is_err(), "the object is over the limit");
    assert!(fetch(4 * 1024 * 1024).is_ok());
}

#[test]
fn stalled_remote_transfer_times_out_and_removes_scratch_data() {
    let temp = TestDir::new();
    let scratch = temp.0.join("scratch");
    std::fs::create_dir(&scratch).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    let url = format!("http://{address}/repo");
    let (release, released) = mpsc::channel::<()>();
    let server = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(10);
        let (mut stream, _) = loop {
            match listener.accept() {
                Ok(connection) => break connection,
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    if matches!(released.try_recv(), Err(mpsc::TryRecvError::Disconnected))
                        || Instant::now() >= deadline
                    {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(error) => panic!("accept failed: {error}"),
            }
        };
        let mut request = [0; 4096];
        let _ = stream.read(&mut request);
        let _ = stream.write_all(
            b"HTTP/1.1 200 OK\r\n\
                  Content-Type: application/x-git-upload-pack-advertisement\r\n\
                  Content-Length: 1000\r\n\r\n\
                  001e# service=git-upload-pack\n",
        );
        let _ = released.recv();
    });

    let started = Instant::now();
    let result = fetch_remote(
        &url,
        "HEAD",
        false,
        &scratch,
        u64::MAX,
        Duration::from_secs(1),
    );
    let elapsed = started.elapsed();
    drop(release);
    server.join().unwrap();

    let error = match result {
        Ok(_) => panic!("the server stalls after the response headers"),
        Err(error) => error,
    };
    assert!(elapsed < Duration::from_secs(10), "took {elapsed:?}");
    assert!(
        matches!(
            &error,
            brain_core::error::PortError::Failed { detail, .. }
                if detail.contains("transfer stalled for longer than the limit of 1s")
        ),
        "{error:?}"
    );
    assert!(std::fs::read_dir(scratch).unwrap().next().is_none());
}
