#![cfg(unix)]

mod common;

use std::fs;

use common::{install_old, manifest_for, publish, v, write_script};
use update::{Install, ScanProblem, scan};

fn fresh() -> (tempfile::TempDir, Install) {
    let dir = tempfile::tempdir().unwrap();
    let install = Install::at(dir.path().join("D"));
    fs::create_dir_all(install.dir()).unwrap();
    (dir, install)
}

#[test]
fn no_updates_folder_is_an_empty_scan() {
    let (_dir, install) = fresh();
    let found = scan(&install);
    assert_eq!((found.installed, found.newest, found.problems), (None, None, vec![]));
}

#[test]
fn a_complete_pair_is_the_newest_build() {
    let (_dir, install) = fresh();
    publish(&install, "0.3.1", "exit 0");
    let found = scan(&install);
    let build = found.newest.unwrap();
    assert_eq!(build.version, v("0.3.1"));
    assert_eq!(build.commit.as_deref(), Some("0123456789abcdef"));
    assert_eq!(build.published.as_deref(), Some("2026-12-11 14:05"));
    assert_eq!(build.notes, ["First note.", "Second note."]);
    assert_eq!(build.binary, install.updates().join("simple-ide-0.3.1"));
    assert_eq!(build.manifest, install.updates().join("simple-ide-0.3.1.manifest"));
    assert!(found.problems.is_empty());
}

#[test]
fn the_installed_manifest_gives_the_installed_version() {
    let (_dir, install) = fresh();
    install_old(&install, "0.2.5");
    assert_eq!(scan(&install).installed, Some(v("0.2.5")));
}

#[test]
fn an_incomplete_build_is_no_build() {
    type Spoil = fn(&Install);
    let broken: [(&str, Spoil); 4] = [
        ("no binary", |install| fs::remove_file(install.updates().join("simple-ide-0.3.1")).unwrap()),
        ("size mismatch", |install| {
            write_script(&install.updates().join("simple-ide-0.3.1"), "exit 0 # longer than before")
        }),
        ("version differs from the file name", |install| {
            let size = fs::metadata(install.updates().join("simple-ide-0.3.1")).unwrap().len();
            let text = manifest_for("0.3.2", "simple-ide-0.3.1", size).write();
            fs::write(install.updates().join("simple-ide-0.3.1.manifest"), text).unwrap();
        }),
        ("the binary is a link to a file of the right size", |install| {
            let binary = install.updates().join("simple-ide-0.3.1");
            let elsewhere = binary.with_file_name("elsewhere");
            fs::rename(&binary, &elsewhere).unwrap();
            std::os::unix::fs::symlink(&elsewhere, &binary).unwrap();
        }),
    ];
    for (name, spoil) in broken {
        let (_dir, install) = fresh();
        publish(&install, "0.3.1", "exit 0");
        spoil(&install);
        let found = scan(&install);
        assert!(found.newest.is_none(), "{name}");
        assert!(matches!(found.problems.as_slice(), [ScanProblem::Incomplete { .. }]), "{name}: {:?}", found.problems);
    }
}

#[test]
fn temporary_names_are_ignored() {
    let (_dir, install) = fresh();
    fs::create_dir_all(install.updates()).unwrap();
    write_script(&install.updates().join(".simple-ide-0.3.1.abc123"), "exit 0");
    fs::write(install.updates().join(".simple-ide-0.3.1.manifest"), "format = 1\n").unwrap();
    let found = scan(&install);
    assert_eq!((found.newest, found.problems), (None, vec![]));
}

#[test]
fn a_binary_alone_is_ignored() {
    let (_dir, install) = fresh();
    fs::create_dir_all(install.updates()).unwrap();
    write_script(&install.updates().join("simple-ide-0.3.1"), "exit 0");
    let found = scan(&install);
    assert_eq!((found.newest, found.problems), (None, vec![]));
}

#[test]
fn two_builds_give_the_higher() {
    let (_dir, install) = fresh();
    publish(&install, "0.9.9", "exit 0");
    publish(&install, "0.10.0", "exit 0");
    publish(&install, "0.2.0", "exit 0");
    assert_eq!(scan(&install).newest.unwrap().version, v("0.10.0"));
}

#[test]
fn an_incomplete_higher_build_does_not_hide_a_complete_lower_one() {
    let (_dir, install) = fresh();
    publish(&install, "0.3.0", "exit 0");
    publish(&install, "0.4.0", "exit 0");
    fs::remove_file(install.updates().join("simple-ide-0.4.0")).unwrap();
    assert_eq!(scan(&install).newest.unwrap().version, v("0.3.0"));
}

#[test]
fn an_unreadable_manifest_is_a_problem_with_a_stamp_that_follows_the_file() {
    let (_dir, install) = fresh();
    fs::create_dir_all(install.updates()).unwrap();
    let path = install.updates().join("simple-ide-0.3.1.manifest");
    fs::write(&path, "this is not a manifest").unwrap();
    let first = scan(&install);
    assert!(first.newest.is_none());
    let [ScanProblem::Unreadable { path: found, stamp, .. }] = first.problems.as_slice() else {
        panic!("{:?}", first.problems)
    };
    assert_eq!(found, &path);
    assert_eq!(stamp.len, 22);
    assert_eq!(scan(&install).problems, first.problems);
    fs::write(&path, "this is not a manifest, still").unwrap();
    assert_ne!(scan(&install).problems, first.problems);
}

#[test]
fn the_reason_of_an_unreadable_manifest_is_plain_words() {
    let (_dir, install) = fresh();
    fs::create_dir_all(install.updates()).unwrap();
    fs::write(install.updates().join("simple-ide-0.3.1.manifest"), "format = 2\n").unwrap();
    let found = scan(&install);
    let [ScanProblem::Unreadable { reason, .. }] = found.problems.as_slice() else { panic!("{:?}", found.problems) };
    assert_eq!(reason, "unsupported format 2");
}
