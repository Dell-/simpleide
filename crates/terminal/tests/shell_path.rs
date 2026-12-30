//! What `terminal` tells about how a shell starts on this system and about the host's helper.
#[cfg(unix)]
use std::fs::Permissions;
#[cfg(unix)]
use std::os::unix::fs::{PermissionsExt, symlink};
#[cfg(unix)]
use std::path::{Path, PathBuf};

use terminal::host;
#[cfg(unix)]
use terminal::host::HelperProblem;
use terminal::starts_shells;

#[cfg(unix)]
fn file(folder: &Path, name: &str, mode: u32) -> PathBuf {
    let path = folder.join(name);
    std::fs::write(&path, "").unwrap();
    std::fs::set_permissions(&path, Permissions::from_mode(mode)).unwrap();
    path
}

// Bug: a build whose terminals end with their window.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_shell_starts_through_the_host_on_linux_and_macos() {
    assert!(starts_shells() && host::on_this_system());
}

// Bug: Windows says it has no terminals, or looks for a host it does not have.
#[cfg(windows)]
#[test]
fn a_shell_starts_without_a_host_on_windows() {
    assert!(starts_shells() && !host::on_this_system());
}

// Bug caught: a terminal offered with a helper that cannot run, or refused with one that can.
#[cfg(unix)]
#[test]
fn each_problem_of_the_helpers_file_is_told_apart() {
    let dir = tempfile::tempdir().unwrap();
    let good = file(dir.path(), "good", 0o700);
    let plain = file(dir.path(), "plain", 0o600);
    let link = dir.path().join("link");
    symlink(&good, &link).unwrap();
    let problem = |path: &Path| host::helper_problem(path);
    assert_eq!(problem(&dir.path().join("missing")), Some(HelperProblem::Missing));
    assert_eq!(problem(dir.path()), Some(HelperProblem::NotAFile));
    assert_eq!(problem(&plain), Some(HelperProblem::NotExecutable));
    assert_eq!(problem(&good), None);
    assert_eq!(problem(&link), None);
}
