//! The modes of what is private to the user.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

// Breaks: the kept layout's folder and files keep the mode the umask gave, so other users of the machine read the
// user's tab labels. A bug.
#[test]
fn a_file_and_a_folder_get_exactly_the_mode_asked_for() {
    let scratch = tempfile::tempdir().unwrap();
    let (folder, file) = (scratch.path().join("layouts"), scratch.path().join("kept"));
    fs::create_dir(&folder).unwrap();
    fs::write(&file, "x").unwrap();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();

    workbench::set_mode(&folder, 0o700).unwrap();
    workbench::set_mode(&file, 0o600).unwrap();

    assert_eq!((mode(&folder), mode(&file)), (0o700, 0o600));
}
