//! A release with helpers reaches the updates folder whole or not at all, and nothing of it runs on the way.
#![cfg(unix)]

mod common;

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use common::{HELPER, app, helper, manifest_text, second_release_name, serial, update_names as names, v};
use update::{Install, Version, fetch_release, scan};

/// A member of the release's archive.
enum Member {
    File(&'static str, String, u32),
    Link(&'static str, PathBuf),
}

/// Serves release 0.9.0: `manifest` and an archive of `members`.
fn serve(name: &str, into: &Path, manifest: &str, members: &[Member]) -> bool {
    if name.ends_with(".manifest") {
        return name == second_release_name() && fs::write(into.join(name), manifest).is_ok();
    }
    let source = tempfile::tempdir().unwrap();
    let mut pack = Command::new("tar");
    pack.arg("-czf").arg(into.join(name)).arg("-C").arg(source.path());
    for member in members {
        match member {
            Member::File(name, content, mode) => {
                fs::write(source.path().join(name), content).unwrap();
                // An archive holds the time of the build, which is before the download of the manifest.
                let built = SystemTime::now() - Duration::from_secs(60 * 60);
                fs::File::options().write(true).open(source.path().join(name)).unwrap().set_modified(built).unwrap();
                fs::set_permissions(source.path().join(name), fs::Permissions::from_mode(*mode)).unwrap();
                pack.arg(name);
            }
            Member::Link(name, target) => {
                symlink(target, source.path().join(name)).unwrap();
                pack.arg(name);
            }
        }
    }
    pack.status().unwrap().success()
}

fn program() -> String {
    app("0.9.0", "exit 0")
}

fn manifest() -> String {
    manifest_text("0.9.0", "simple-ide-0.9.0", program().len(), &[(HELPER, helper("0.9.0").len())])
}

fn whole() -> Vec<Member> {
    vec![Member::File("simple-ide", program(), 0o755), Member::File(HELPER, helper("0.9.0"), 0o755)]
}

fn fetch(install: &Install, manifest: &str, members: &[Member]) -> Option<Version> {
    fetch_release(install, v("0.8.0"), |_, name, into| serve(name, into, manifest, members))
}

const PUBLISHED: [&str; 3] = ["simple-ide-0.9.0", "simple-ide-0.9.0.2.manifest", "simple-ide-terminal-host-0.9.0"];

/// Bug: code of a release runs in every installed app at its hourly check, before any click.
#[test]
fn a_helper_name_that_is_an_option_of_tar_runs_nothing() {
    let _serial = serial();
    let home = tempfile::tempdir().unwrap();
    let install = Install::at(home.path().join("D"));
    let marker = home.path().join("ran");
    let program = format!("#!/bin/sh\ntouch '{}'\n", marker.display());
    let manifest = manifest_text("0.9.0", "simple-ide-0.9.0", program.len(), &[("--to-command=sh", 3)]);

    let fetched = fetch(&install, &manifest, &[Member::File("simple-ide", program, 0o755)]);

    assert!(!marker.exists(), "a member of the archive was run");
    assert_eq!(fetched, None);
    assert_eq!(names(&install), Vec::<String>::new());
}

/// Bug: a downloaded build is offered without its helper, or a link in an archive is followed out of the folder.
#[test]
fn an_archive_without_the_whole_helper_leaves_the_updates_folder_empty() {
    let _serial = serial();
    let elsewhere = tempfile::tempdir().unwrap();
    let outside = elsewhere.path().join("outside");
    fs::write(&outside, helper("0.9.0")).unwrap();
    let program = || Member::File("simple-ide", program(), 0o755);
    let cases = [
        ("no helper", vec![program()]),
        ("a link", vec![program(), Member::Link(HELPER, outside.clone())]),
        ("another size", vec![program(), Member::File(HELPER, helper("0.9.0") + "#\n", 0o755)]),
    ];
    for (case, members) in cases {
        let home = tempfile::tempdir().unwrap();
        let install = Install::at(home.path());
        assert_eq!(fetch(&install, &manifest(), &members), None, "{case}");
        assert_eq!(names(&install), Vec::<String>::new(), "{case}");
    }
}

/// Bug: a complete release arrives without its helper, or its manifest is there before the files.
#[test]
fn a_whole_release_arrives_with_its_helper_and_the_manifest_last() {
    let _serial = serial();
    let home = tempfile::tempdir().unwrap();
    let install = Install::at(home.path());

    assert_eq!(fetch(&install, &manifest(), &whole()), Some(v("0.9.0")));

    assert_eq!(names(&install), PUBLISHED);
    let read = |name: &str| fs::read_to_string(install.updates().join(name)).unwrap();
    assert_eq!(read("simple-ide-0.9.0"), program());
    assert_eq!(read("simple-ide-terminal-host-0.9.0"), helper("0.9.0"));
    let time = |name: &str| fs::metadata(install.updates().join(name)).unwrap().modified().unwrap();
    for name in ["simple-ide-0.9.0", "simple-ide-terminal-host-0.9.0"] {
        assert!(time("simple-ide-0.9.0.2.manifest") >= time(name), "the manifest is older than {name}");
    }
    let found = scan(&install);
    assert_eq!((found.newest.map(|build| build.version), found.problems), (Some(v("0.9.0")), vec![]));
}

/// Bug: a helper that cannot start, or a mode taken from a download.
#[test]
fn the_mode_of_both_files_is_set_whatever_the_archive_gave() {
    let _serial = serial();
    for mode in [0o600, 0o4755] {
        let home = tempfile::tempdir().unwrap();
        let install = Install::at(home.path());
        let members = [Member::File("simple-ide", program(), mode), Member::File(HELPER, helper("0.9.0"), mode)];

        assert_eq!(fetch(&install, &manifest(), &members), Some(v("0.9.0")), "{mode:o}");

        for name in ["simple-ide-0.9.0", "simple-ide-terminal-host-0.9.0"] {
            let found = fs::metadata(install.updates().join(name)).expect(name).permissions().mode();
            assert_eq!(found & 0o7777, 0o755, "{name} packed with {mode:o}");
        }
    }
}

/// Bug: a member the manifest did not ask for is unpacked, here a link under the name the manifest is written to.
#[test]
fn a_member_the_manifest_does_not_name_is_left_in_the_archive() {
    let _serial = serial();
    let home = tempfile::tempdir().unwrap();
    let install = Install::at(home.path().join("D"));
    let victim = home.path().join("victim");
    fs::write(&victim, "the user's").unwrap();
    let mut members = whole();
    members.push(Member::Link("manifest", victim.clone()));

    assert_eq!(fetch(&install, &manifest(), &members), Some(v("0.9.0")));

    assert_eq!(fs::read_to_string(&victim).unwrap(), "the user's");
    assert_eq!(names(&install), PUBLISHED);
    let written = install.updates().join("simple-ide-0.9.0.2.manifest");
    assert!(fs::symlink_metadata(written).unwrap().is_file());
}

/// Bug: a file of a build that never arrived is left in `updates/`.
#[test]
fn a_file_that_cannot_be_placed_removes_what_was_placed() {
    let _serial = serial();
    for blocked in ["simple-ide-0.9.0.2.manifest", "simple-ide-0.9.0"] {
        let home = tempfile::tempdir().unwrap();
        let install = Install::at(home.path());
        fs::create_dir_all(install.updates().join(blocked).join("x")).unwrap();

        assert_eq!(fetch(&install, &manifest(), &whole()), None, "{blocked}");

        assert_eq!(names(&install), [blocked], "{blocked}");
    }
}
