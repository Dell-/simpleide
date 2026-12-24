//! `install_build` (check a copy, keep the previous build, swap, write the manifest) with fake programs
//! (shell scripts) in a temporary `D`.
#![cfg(unix)]

mod common;

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use common::{ANSWERS_UP, dot_files, install_old, install_with, newest, program, publish, script, serial, snapshot};
use update::{Install, InstallError, Manifest, install_build};

fn in_a_while() -> Instant {
    Instant::now() + Duration::from_secs(5)
}

/// `D` with the old build 0.2.0 installed and `new_script` published as 0.3.1.
fn setup(new_script: &str) -> (tempfile::TempDir, Install) {
    let dir = tempfile::tempdir().unwrap();
    let install = Install::at(dir.path().join("D"));
    install_old(&install, "0.2.0");
    publish(&install, "0.3.1", new_script);
    (dir, install)
}

struct Before {
    binary: Vec<u8>,
    manifest: Vec<u8>,
}

fn before(install: &Install) -> Before {
    Before { binary: fs::read(install.binary()).unwrap(), manifest: fs::read(install.manifest()).unwrap() }
}

fn assert_untouched(install: &Install, old: &Before) {
    assert_eq!(fs::read(install.binary()).unwrap(), old.binary, "installed binary");
    assert_eq!(fs::read(install.manifest()).unwrap(), old.manifest, "installed manifest");
    assert_eq!(dot_files(install.dir()), Vec::<PathBuf>::new(), "temporary files");
}

#[test]
fn installs_the_build_keeps_the_previous_and_starts_nothing() {
    let _serial = serial();
    let (_dir, install) = setup(&program("simple-ide 0.3.1", ANSWERS_UP));
    let old = before(&install);
    let build = newest(&install);

    install_build(&install, &build, in_a_while()).unwrap();

    assert_eq!(fs::read(install.binary()).unwrap(), fs::read(&build.binary).unwrap());
    assert_eq!(fs::metadata(install.binary()).unwrap().permissions().mode() & 0o111, 0o111);
    assert_eq!(fs::read(install.previous()).unwrap(), old.binary);
    assert_eq!(fs::read(install.dir().join("manifest.previous")).unwrap(), old.manifest);
    let published = Manifest::parse(&fs::read_to_string(&build.manifest).unwrap()).unwrap();
    let installed = Manifest::parse(&fs::read_to_string(install.manifest()).unwrap()).unwrap();
    assert_eq!(installed, Manifest { binary: "simple-ide".into(), ..published });
    assert!(!install.dir().join("args").exists(), "the build was started");
    assert_eq!(dot_files(install.dir()), Vec::<PathBuf>::new());
}

#[test]
fn a_folder_that_cannot_be_written_changes_nothing() {
    let _serial = serial();
    let (_dir, install) = setup(&program("simple-ide 0.3.1", ANSWERS_UP));
    let old = before(&install);
    let build = newest(&install);
    fs::set_permissions(install.dir(), fs::Permissions::from_mode(0o555)).unwrap();
    let writable_anyway = fs::write(install.dir().join(".probe"), "").is_ok();
    let result = install_build(&install, &build, in_a_while());
    fs::set_permissions(install.dir(), fs::Permissions::from_mode(0o755)).unwrap();
    if writable_anyway {
        eprintln!("SKIPPED: running as root, a read-only folder is still writable");
        return;
    }
    assert!(matches!(result, Err(InstallError::Write { kind: io::ErrorKind::PermissionDenied, .. })), "{result:?}");
    assert_untouched(&install, &old);
}

#[test]
fn a_missing_source_is_a_check_failure() {
    let _serial = serial();
    let (_dir, install) = setup(&program("simple-ide 0.3.1", "exit 0"));
    let old = before(&install);
    let build = newest(&install);
    fs::remove_file(&build.binary).unwrap();
    let result = install_build(&install, &build, in_a_while());
    assert!(matches!(result, Err(InstallError::Check(_))), "{result:?}");
    assert_untouched(&install, &old);
}

#[test]
fn a_source_of_another_size_is_a_check_failure() {
    let _serial = serial();
    let (_dir, install) = setup(&program("simple-ide 0.3.1", "exit 0"));
    let old = before(&install);
    let build = newest(&install);
    fs::write(&build.binary, "short").unwrap();
    let result = install_build(&install, &build, in_a_while());
    assert!(matches!(result, Err(InstallError::Check(_))), "{result:?}");
    assert_untouched(&install, &old);
}

#[test]
fn a_build_whose_version_call_fails_is_a_check_failure() {
    let _serial = serial();
    let (_dir, install) = setup("exit 1");
    let old = before(&install);
    let result = install_build(&install, &newest(&install), in_a_while());
    assert!(matches!(result, Err(InstallError::Check(_))), "{result:?}");
    assert_untouched(&install, &old);
}

#[test]
fn a_build_that_reports_another_version_is_a_check_failure() {
    let _serial = serial();
    let (_dir, install) = setup(&program("simple-ide 9.9.9", "exit 0"));
    let old = before(&install);
    let result = install_build(&install, &newest(&install), in_a_while());
    assert!(matches!(result, Err(InstallError::Check(_))), "{result:?}");
    assert_untouched(&install, &old);
}

#[test]
fn a_build_whose_version_call_hangs_is_killed_within_the_deadline() {
    let _serial = serial();
    let (_dir, install) = setup("exec sleep 30");
    let old = before(&install);
    let started = Instant::now();
    let result = install_build(&install, &newest(&install), started + Duration::from_secs(1));
    assert_eq!(result, Err(InstallError::Timeout));
    assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
    assert_untouched(&install, &old);
}

/// Bug: a program that did not answer is taken for one the manifest does not name, so the build replaces it with no
/// `.previous` of it and a failed restart cannot go back.
#[test]
fn an_installed_program_that_does_not_answer_in_time_ends_the_install_with_nothing_renamed() {
    let _serial = serial();
    let (_dir, install) = setup(&program("simple-ide 0.3.1", "exit 0"));
    install_with(&install, &script("exec sleep 30"), "0.2.0", &[]);
    let before = snapshot(install.dir());

    let result = install_build(&install, &newest(&install), Instant::now() + Duration::from_secs(2));

    assert_eq!(result, Err(InstallError::Timeout));
    assert_eq!(snapshot(install.dir()), before);
}

#[test]
fn the_reason_of_a_broken_manifest_is_plain_words() {
    let _serial = serial();
    let (_dir, install) = setup(&program("simple-ide 0.3.1", "exit 0"));
    let build = newest(&install);
    fs::write(&build.manifest, "format = 2\n").unwrap();
    let result = install_build(&install, &build, in_a_while());
    assert_eq!(result, Err(InstallError::Check("unsupported format 2".into())));
}
