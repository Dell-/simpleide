//! Which `keeps` rows the next launch of the running copy has.

use std::fs;

use update::{Install, Manifest, RunningCopy, Version};

fn v(text: &str) -> Version {
    Version::parse(text).unwrap()
}

fn rows(version: u32) -> Vec<(String, u32)> {
    vec![("terminal".into(), version)]
}

/// A folder with a program in it and, when `installed` names one, a manifest of that version with those rows.
fn folder(installed: Option<(&str, Vec<(String, u32)>)>) -> (tempfile::TempDir, Install) {
    let dir = tempfile::tempdir().unwrap();
    let install = Install::at(dir.path());
    fs::write(install.binary(), "program").unwrap();
    if let Some((version, keeps)) = installed {
        let manifest = Manifest {
            version: v(version),
            commit: None,
            published: None,
            binary: "simple-ide".into(),
            size: 7,
            keeps,
            helpers: Vec::new(),
            notes: Vec::new(),
        };
        fs::write(install.manifest(), manifest.write()).unwrap();
    }
    (dir, install)
}

fn next(install: &Install) -> Vec<(String, u32)> {
    let copy = RunningCopy::new(install.binary(), Some(install.clone()));
    copy.next_keeps(&v("0.3.0"), rows(1))
}

// Breaks (bug): a restart into another build counts on what only the running one can take.
#[test]
fn another_installed_version_gives_its_own_rows() {
    for keeps in [rows(2), Vec::new()] {
        let (_dir, install) = folder(Some(("0.3.1", keeps.clone())));
        assert_eq!(next(&install), keeps);
    }
}

// Breaks (bug): a restart into the same build ends the shells because its manifest was written without rows (macOS).
#[test]
fn the_same_version_or_no_manifest_gives_the_running_builds_rows() {
    for installed in [None, Some(("0.3.0", Vec::new()))] {
        let (_dir, install) = folder(installed);
        assert_eq!(next(&install), rows(1));
    }
}

// Breaks (bug): a developer's copy, which restarts into itself, is judged by the installed program's manifest.
#[test]
fn a_copy_that_is_not_the_installed_one_gives_the_running_builds_rows() {
    let (_dir, install) = folder(Some(("0.3.1", rows(2))));
    for install in [Some(install), None] {
        let copy = RunningCopy::new("elsewhere/simple-ide".into(), install);
        assert_eq!(copy.next_keeps(&v("0.3.0"), rows(1)), rows(1));
    }
}

// Breaks (bug): a failed put-back names a version that is not the installed one, or one to a copy that has no install.
#[test]
fn only_the_installed_copy_has_an_installed_version() {
    let (_dir, install) = folder(Some(("0.3.1", rows(2))));
    let installed = RunningCopy::new(install.binary(), Some(install.clone()));
    assert_eq!(installed.installed_version(), Some(v("0.3.1")));
    let elsewhere = RunningCopy::new("elsewhere/simple-ide".into(), Some(install));
    assert_eq!(elsewhere.installed_version(), None);
    let (_dir, install) = folder(None);
    assert_eq!(RunningCopy::new(install.binary(), Some(install)).installed_version(), None);
}

// Breaks (bug): a copy that cannot update itself has no program to restart.
#[test]
fn a_copy_that_cannot_update_itself_still_names_its_program() {
    let copy = RunningCopy::of("target/debug/simple-ide".into(), true);
    assert_eq!(copy.own_exe.to_str(), Some("target/debug/simple-ide"));
    assert!(copy.install.is_none());
}
