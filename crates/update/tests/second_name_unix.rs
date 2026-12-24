//! The second manifest name: an app of this build reads it on GitHub and both names in `updates/`,
//! and what it downloads is not seen by an old app.
#![cfg(unix)]

mod common;

use std::cell::RefCell;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use common::{
    HELPER, app, helper, install_old, manifest_text, publish_second, publish_with, second_release_name, serial,
    snapshot, update_names, v,
};
use update::{
    Install, ScanProblem, UpdateState, Updates, Version, fetch_release, install_build, release_manifest_name, scan,
    updates_manifest_name,
};

fn fresh() -> (tempfile::TempDir, Install) {
    let dir = tempfile::tempdir().unwrap();
    let install = Install::at(dir.path().join("D"));
    (dir, install)
}

fn program(version: &str) -> String {
    app(version, "exit 0")
}

/// The manifest a release of `version` holds: its `binary` is the versioned name.
fn release_manifest(version: &str) -> String {
    manifest_text(version, &format!("simple-ide-{version}"), program(version).len(), &[])
}

/// Serves the release of `version`: `manifest` under the name `held` alone, and the archive with its program.
fn serve(name: &str, into: &Path, held: &str, version: &str, manifest: &str) -> bool {
    if name.ends_with(".manifest") {
        return name == held && fs::write(into.join(name), manifest).is_ok();
    }
    let source = tempfile::tempdir().unwrap();
    fs::write(source.path().join("simple-ide"), program(version)).unwrap();
    let mut pack = Command::new("tar");
    pack.arg("-czf").arg(into.join(name)).arg("-C").arg(source.path()).arg("simple-ide");
    pack.status().unwrap().success()
}

/// Fetches the release of `version` whose second-name manifest is `manifest`.
fn fetch(install: &Install, own: &str, version: &str, manifest: &str) -> Option<Version> {
    fetch_release(install, v(own), |_, name, into| serve(name, into, &second_release_name(), version, manifest))
}

/// How an old app reads `updates/`: what stands between `simple-ide-` and `.manifest` is a version.
fn seen_by_an_old_app(install: &Install) -> Vec<Version> {
    let names = update_names(install);
    let stems = names.iter().filter_map(|name| name.strip_suffix(".manifest")?.strip_prefix("simple-ide-"));
    stems.filter_map(Version::parse).collect()
}

fn state(install: &Install, own: &str) -> UpdateState {
    let mut updates = Updates::new(v(own));
    updates.take(scan(install));
    updates.state().clone()
}

/// Bug: a name that no script writes, or one built by replacing an ending, which loses a version that ends in 2.
#[test]
fn the_two_names_are_the_ones_the_scripts_write() {
    assert_eq!(release_manifest_name("linux-x86_64"), "simple-ide-linux-x86_64.2.manifest");
    assert_eq!(release_manifest_name("linux-aarch64"), "simple-ide-linux-aarch64.2.manifest");
    assert_eq!(updates_manifest_name(&v("0.6.2")), "simple-ide-0.6.2.2.manifest");
    assert_eq!(updates_manifest_name(&v("0.10.0")), "simple-ide-0.10.0.2.manifest");
}

/// Bug: an app of this build follows the name kept for old apps and never leaves the last build under the first name.
#[test]
fn a_newer_build_under_the_first_name_alone_is_not_taken_and_never_asked_for() {
    let (_dir, install) = fresh();
    let first = format!("simple-ide-{}-{}.manifest", std::env::consts::OS, std::env::consts::ARCH);
    let manifest = release_manifest("0.9.0");
    let asked = RefCell::new(Vec::new());

    let fetched = fetch_release(&install, v("0.6.0"), |_, name, into| {
        asked.borrow_mut().push(name.to_string());
        serve(name, into, &first, "0.9.0", &manifest)
    });

    assert_eq!(fetched, None);
    assert_eq!(asked.into_inner(), [second_release_name()]);
    assert_eq!(update_names(&install), Vec::<String>::new());
}

/// Bug: the app's own download, in the folder an old window shares, offers that window a build whose helper it does
/// not install.
#[test]
fn an_old_app_sees_none_of_what_this_app_downloads() {
    let (_dir, install) = fresh();
    publish_with(&install, "0.6.0", &program("0.6.0"), &[]);

    assert_eq!(fetch(&install, "0.6.0", "0.7.0", &release_manifest("0.7.0")), Some(v("0.7.0")));

    assert_eq!(seen_by_an_old_app(&install), [v("0.6.0")]);
    assert_eq!(scan(&install).newest.map(|build| build.version), Some(v("0.7.0")));
    assert_eq!(Version::parse("0.7.0.2"), None, "an old app must not read the second name's stem as a version");
}

/// Bug: the manifest is parsed and written anew, so a key this build does not know, such as a later signature, is gone
/// when a later window reads the file.
#[test]
fn the_downloaded_manifest_reaches_the_folder_byte_for_byte() {
    let (_dir, install) = fresh();
    let manifest = format!("# a release\nsignature = x\n{}sha256 = y\n", release_manifest("0.7.0"));

    assert_eq!(fetch(&install, "0.6.0", "0.7.0", &manifest), Some(v("0.7.0")));

    assert_eq!(update_names(&install), ["simple-ide-0.7.0", "simple-ide-0.7.0.2.manifest"]);
    let written = fs::read(install.updates().join("simple-ide-0.7.0.2.manifest")).unwrap();
    assert_eq!(String::from_utf8(written).unwrap(), manifest);
}

/// Bug: a manifest taken byte for byte names a file that is not the one placed.
#[test]
fn a_manifest_that_names_another_program_is_not_taken() {
    for binary in ["simple-ide", "simple-ide-0.6.0", "../simple-ide-0.7.0"] {
        let (_dir, install) = fresh();
        publish_with(&install, "0.6.0", &program("0.6.0"), &[]);
        let before = snapshot(&install.updates());
        let manifest = manifest_text("0.7.0", binary, program("0.7.0").len(), &[]);

        // Served under whatever name is asked: the program it names, not the name of the manifest, is what is refused.
        let fetched = fetch_release(&install, v("0.6.0"), |_, name, into| serve(name, into, name, "0.7.0", &manifest));

        assert_eq!(fetched, None, "{binary}");

        assert_eq!(snapshot(&install.updates()), before, "{binary}");
    }
}

/// Bug: an app of this build does not see what `--publish` and its own download wrote, or stops seeing the first name.
#[test]
fn the_newest_build_is_taken_from_both_names() {
    let cases = [
        ("0.6.0", "0.7.0", "0.7.0", "simple-ide-0.7.0.2.manifest"),
        ("0.8.0", "0.7.0", "0.8.0", "simple-ide-0.8.0.manifest"),
    ];
    for (first, second, newest, manifest) in cases {
        let (_dir, install) = fresh();
        publish_with(&install, first, &program(first), &[]);
        publish_second(&install, second, &program(second), &[]);

        let found = scan(&install);

        let build = found.newest.expect("a build");
        assert_eq!((build.version, build.manifest), (v(newest), install.updates().join(manifest)));
        assert_eq!(found.problems, vec![]);
    }
}

/// Bug: of the two manifests of one version the first name's is read.
#[test]
fn the_second_name_counts_when_a_version_has_both() {
    let (_dir, install) = fresh();
    publish_with(&install, "0.7.0", &program("0.7.0"), &[]);
    let second = release_manifest("0.7.0").replace("note = New.", "note = Second.");
    fs::write(install.updates().join("simple-ide-0.7.0.2.manifest"), second).unwrap();

    let build = scan(&install).newest.expect("a build");

    assert_eq!(build.manifest, install.updates().join("simple-ide-0.7.0.2.manifest"));
    assert_eq!(build.notes, ["Second."]);
}

/// Bug: a fall-back to the first name installs a program without the helper that the build needs.
#[test]
fn a_second_name_that_gives_no_complete_build_has_no_fall_back_to_the_first() {
    let lacks_helper = manifest_text("0.7.0", "simple-ide-0.7.0", program("0.7.0").len(), &[(HELPER, 5)]);
    for (case, second) in [("without its helper", lacks_helper), ("unreadable", "not a manifest\n".into())] {
        let (_dir, install) = fresh();
        publish_with(&install, "0.6.0", &program("0.6.0"), &[]);
        publish_with(&install, "0.7.0", &program("0.7.0"), &[]);
        let path = install.updates().join("simple-ide-0.7.0.2.manifest");
        fs::write(&path, second).unwrap();

        let found = scan(&install);

        assert_eq!(found.newest.map(|build| build.version), Some(v("0.6.0")), "{case}");
        let named = found.problems.iter().any(|problem| match problem {
            ScanProblem::Incomplete { path: of, .. } => case == "without its helper" && *of == path,
            ScanProblem::Unreadable { path: of, .. } => case == "unreadable" && *of == path,
        });
        assert!(named, "{case}: {:?}", found.problems);
    }
}

/// Bug: a build that is offered and cannot be installed; a key of a later release spoils it.
#[test]
fn a_build_under_the_second_name_installs_whole() {
    let _serial = serial();
    let (_dir, install) = fresh();
    install_old(&install, "0.6.0");
    publish_second(&install, "0.7.0", &program("0.7.0"), &[(HELPER, &helper("0.7.0"))]);
    let path = install.updates().join("simple-ide-0.7.0.2.manifest");
    let signed = fs::read_to_string(&path).unwrap() + "signature = x\n";
    fs::write(&path, signed).unwrap();
    let build = scan(&install).newest.expect("the build under the second name");

    install_build(&install, &build, Instant::now() + Duration::from_secs(10)).unwrap();

    assert_eq!(fs::read_to_string(install.binary()).unwrap(), program("0.7.0"));
    assert_eq!(fs::read_to_string(install.dir().join(HELPER)).unwrap(), helper("0.7.0"));
    let installed = fs::read_to_string(install.manifest()).unwrap();
    for line in ["version = 0.7.0".to_string(), format!("helper = {HELPER} {}", helper("0.7.0").len())] {
        assert!(installed.lines().any(|found| found == line), "no `{line}` in {installed}");
    }
}

/// Bug: a reader that cuts `.2.manifest` before it tries the first name no longer sees a version ending in 2, or one
/// that cuts any number takes a file of neither name.
#[test]
fn a_version_ending_in_2_is_read_under_either_name_and_both() {
    let first = "simple-ide-0.6.2.manifest";
    let second = "simple-ide-0.6.2.2.manifest";
    for names in [&[first][..], &[second], &[first, second]] {
        let (_dir, install) = fresh();
        fs::create_dir_all(install.updates()).unwrap();
        fs::write(install.updates().join("simple-ide-0.6.2"), program("0.6.2")).unwrap();
        for name in names {
            fs::write(install.updates().join(name), release_manifest("0.6.2")).unwrap();
        }

        let found = scan(&install);

        assert_eq!(found.newest.map(|build| build.version), Some(v("0.6.2")), "{names:?}");
        assert_eq!(found.problems, vec![], "{names:?}");
    }
    for name in ["simple-ide-0.6.0.3.manifest", "simple-ide-0.6.0.2.2.manifest"] {
        let (_dir, install) = fresh();
        fs::create_dir_all(install.updates()).unwrap();
        fs::write(install.updates().join("simple-ide-0.6.0"), program("0.6.0")).unwrap();
        fs::write(install.updates().join(name), release_manifest("0.6.0")).unwrap();

        let found = scan(&install);

        assert_eq!((found.newest, found.problems), (None, vec![]), "{name}");
    }
}

/// Bug: a window of the last build under the first name stays at the first name, or an installed newer build is offered the kept one or
/// downloaded again.
#[test]
fn the_last_build_under_the_first_name_is_offered_the_second_names_build_and_that_one_is_offered_nothing_older() {
    let (_dir, install) = fresh();
    publish_with(&install, "0.6.0", &program("0.6.0"), &[]);
    publish_second(&install, "0.7.0", &program("0.7.0"), &[]);
    let found = scan(&install).newest.expect("a build");
    assert_eq!(found.version, v("0.7.0"));
    assert_eq!(state(&install, "0.6.0"), UpdateState::Waiting(found));

    install_old(&install, "0.7.0");
    fs::remove_file(install.updates().join("simple-ide-0.7.0.2.manifest")).unwrap();
    fs::remove_file(install.updates().join("simple-ide-0.7.0")).unwrap();
    assert_eq!(state(&install, "0.7.0"), UpdateState::Current);
    assert_eq!(fetch(&install, "0.7.0", "0.7.0", &release_manifest("0.7.0")), None);
    assert_eq!(update_names(&install), ["simple-ide-0.6.0", "simple-ide-0.6.0.manifest"]);
}
