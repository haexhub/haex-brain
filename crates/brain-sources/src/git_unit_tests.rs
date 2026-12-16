use super::TempDir;
use std::os::unix::fs::PermissionsExt;

#[test]
fn scratch_directories_are_owner_only() {
    let scratch = TempDir::new(&std::env::temp_dir()).unwrap();
    let mode = std::fs::metadata(&scratch.0).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o700);
}
