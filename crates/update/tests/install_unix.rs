#![cfg(unix)]

mod common;

use std::fs;

use update::Install;

#[test]
fn paths_follow_the_layout() {
    let install = Install::at("/d/simple-ide");
    assert_eq!(install.binary(), std::path::Path::new("/d/simple-ide/simple-ide"));
    assert_eq!(install.manifest(), std::path::Path::new("/d/simple-ide/manifest"));
    assert_eq!(install.previous(), std::path::Path::new("/d/simple-ide/simple-ide.previous"));
    assert_eq!(install.updates(), std::path::Path::new("/d/simple-ide/updates"));
    assert_eq!(install.restarts(), std::path::Path::new("/d/simple-ide/restarts"));
}

#[test]
fn the_installed_binary_is_the_running_copy_also_through_a_link() {
    let dir = tempfile::tempdir().unwrap();
    let install = Install::at(dir.path().join("D"));
    common::install_old(&install, "0.2.0");
    let link = dir.path().join("link");
    std::os::unix::fs::symlink(install.binary(), &link).unwrap();
    assert!(install.is_running_copy(&install.binary()));
    assert!(install.is_running_copy(&link));
}

#[test]
fn another_file_or_a_missing_one_is_a_dev_copy() {
    let dir = tempfile::tempdir().unwrap();
    let install = Install::at(dir.path().join("D"));
    common::install_old(&install, "0.2.0");
    let other = dir.path().join("target-simple-ide");
    fs::write(&other, "x").unwrap();
    assert!(!install.is_running_copy(&other));
    assert!(!install.is_running_copy(&dir.path().join("missing")));
}
