//! What `terminal` tells about how a shell starts on this system and about the host's helper. Linux.
#![cfg(target_os = "linux")]

use std::fs::Permissions;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use terminal::host::{self, HelperProblem};
use terminal::{ShellPath, shell_path};

fn file(folder: &Path, name: &str, mode: u32) -> PathBuf {
    let path = folder.join(name);
    std::fs::write(&path, "").unwrap();
    std::fs::set_permissions(&path, Permissions::from_mode(mode)).unwrap();
    path
}

#[test]
fn a_shell_starts_through_the_host_on_linux() {
    assert_eq!(shell_path(), ShellPath::Host);
}

// Bug caught: a terminal offered with a helper that cannot run, or refused with one that can.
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
