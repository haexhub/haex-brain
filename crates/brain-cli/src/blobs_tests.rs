use brain_core::error::PortError;
use brain_core::ids::BlobId;
use brain_core::ports::BlobPort;

use super::*;
use crate::test_support::TempDir;

#[test]
fn nothing_is_created_before_the_first_file() {
    let data = TempDir::new("blobs-lazy");
    let blobs = DirBlobs::new(data.path().join(BLOB_DIR));
    assert!(!blobs.exists(&BlobId::of(b"x")).unwrap());
    assert!(!data.path().join(BLOB_DIR).exists());
}

#[test]
fn a_file_is_stored_under_its_hash_and_read_back() {
    let data = TempDir::new("blobs-put");
    let blobs = DirBlobs::new(data.path().join(BLOB_DIR));
    let id = blobs.put(b"Pendel").unwrap();
    assert_eq!(id, BlobId::of(b"Pendel"));
    assert_eq!(blobs.get(&id).unwrap(), b"Pendel");
    assert!(blobs.exists(&id).unwrap());
    assert_eq!(blobs.put(b"Pendel").unwrap(), id);
    let names: Vec<_> = std::fs::read_dir(data.path().join(BLOB_DIR))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(names, vec![id.to_string()]);
}

#[test]
fn putting_a_blob_repairs_corrupt_content_at_its_hash_path() {
    let data = TempDir::new("blobs-repair");
    let blobs = DirBlobs::new(data.path().join(BLOB_DIR));
    let id = blobs.put(b"Pendel").unwrap();
    std::fs::write(data.path().join(BLOB_DIR).join(id.as_str()), b"corrupt").unwrap();

    assert_eq!(blobs.put(b"Pendel").unwrap(), id);
    assert_eq!(blobs.get(&id).unwrap(), b"Pendel");
}

#[test]
fn a_deleted_file_is_gone_and_a_missing_one_is_not_found() {
    let data = TempDir::new("blobs-delete");
    let blobs = DirBlobs::new(data.path().join(BLOB_DIR));
    let id = blobs.put(b"weg").unwrap();
    blobs.delete(&id).unwrap();
    assert!(!blobs.exists(&id).unwrap());
    assert!(matches!(blobs.get(&id), Err(PortError::NotFound { .. })));
    assert!(matches!(blobs.delete(&id), Err(PortError::NotFound { .. })));
}
