//! End to end: the manifest that the release workflow writes for macOS and Windows is one the app reads.
#![cfg(unix)]

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;

use common::{HELPER, helper, program, serial, v, write_file, write_script};
use update::{Helper, Manifest};

/// Bug: the app takes no release, because it cannot read the manifest or the manifest names the program differently.
#[test]
fn the_manifest_of_a_release_without_an_install_script_is_read() {
    let _serial = serial();
    let dir = tempfile::tempdir().unwrap();
    let (built, notes) = (dir.path().join("simple-ide"), dir.path().join("notes"));
    write_script(&built, &program("simple-ide 0.9.0", "echo 'terminal 1'"));
    fs::write(&notes, "First note.\n\nSecond = note.\n").unwrap();
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/install/release-manifest.sh");
    let run = |version: &str| Command::new(&script).arg(&built).arg(version).arg(&notes).output().unwrap();

    let written = run("0.9.0");
    assert!(written.status.success(), "{}", String::from_utf8_lossy(&written.stderr));
    let manifest = Manifest::parse(&String::from_utf8(written.stdout).unwrap()).unwrap();
    assert_eq!((manifest.version, manifest.binary.as_str()), (v("0.9.0"), "simple-ide-0.9.0"));
    assert_eq!(manifest.size, fs::metadata(&built).unwrap().len());
    assert_eq!(manifest.keeps, [("terminal".to_string(), 1)]);
    assert_eq!(manifest.notes, ["First note.", "Second = note."]);
    assert!(manifest.commit.is_some() && manifest.published.is_some());

    assert!(!run("0.9.1").status.success(), "a program of another version");
}

/// Bug: an update brings no helper, or one of another build, and the new program's terminals do not start.
#[test]
fn the_manifest_of_a_release_names_the_helpers_it_is_given() {
    let _serial = serial();
    let dir = tempfile::tempdir().unwrap();
    let (built, notes) = (dir.path().join("simple-ide"), dir.path().join("notes"));
    write_script(&built, &program("simple-ide 0.9.0", "exit 0"));
    fs::write(&notes, "Note.\n").unwrap();
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/install/release-manifest.sh");
    let run = || Command::new(&script).arg(&built).arg("0.9.0").arg(&notes).arg(HELPER).output().unwrap();
    let refused = |case: &str| {
        let output = run();
        assert!(!output.status.success() && output.stdout.is_empty(), "{case}");
    };

    refused("no helper beside the program");
    let beside = dir.path().join(HELPER);
    write_file(&beside, &helper("0.8.0"), 0o755);
    refused("a helper of another version");

    write_file(&beside, &helper("0.9.0"), 0o755);
    let written = run();
    assert!(written.status.success(), "{}", String::from_utf8_lossy(&written.stderr));
    let manifest = Manifest::parse(&String::from_utf8(written.stdout).unwrap()).unwrap();
    let size = fs::metadata(&beside).unwrap().len();
    assert_eq!(manifest.helpers, [Helper { name: HELPER.into(), size }]);
}
