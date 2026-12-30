//! The put-back after a failed restart returns one build: the program and the helpers `manifest.previous` names.
#![cfg(unix)]

mod common;

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use common::{HELPER, app, helper, install_with, newest, publish_with, serial, snapshot, v, write_file};
use update::{Install, PutBack, RestartCause, RestartError, RestartRequest, install_build, restart};

const PREVIOUS_HELPER: &str = "simple-ide-terminal-host.previous";

fn spawn(exe: &Path, args: &[OsString]) -> io::Result<Child> {
    Command::new(exe).args(args).spawn()
}

fn in_a_while() -> Instant {
    Instant::now() + Duration::from_secs(10)
}

fn fresh() -> (tempfile::TempDir, Install) {
    let dir = tempfile::tempdir().unwrap();
    let install = Install::at(dir.path().join("D"));
    (dir, install)
}

fn file(install: &Install, name: &str) -> PathBuf {
    install.dir().join(name)
}

fn read(path: PathBuf) -> String {
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// The window of 0.2.0 restarts and the new process ends at once.
fn failed_restart(install: &Install) -> PutBack {
    let request = RestartRequest { size: None, maximized: false, record: None };
    let result = restart(install, &request, None, None, &v("0.2.0"), &spawn, in_a_while());
    let Err(RestartError { cause: RestartCause::Exited(_), put_back }) = result else { panic!("{result:?}") };
    put_back
}

/// Keeps what is installed now as the previous build.
fn keep(install: &Install) {
    fs::copy(install.binary(), install.previous()).unwrap();
    fs::copy(install.manifest(), file(install, "manifest.previous")).unwrap();
    if file(install, HELPER).exists() {
        fs::copy(file(install, HELPER), file(install, PREVIOUS_HELPER)).unwrap();
    }
}

/// 0.3.1 installed over 0.2.0, which is kept; 0.3.1 does not start.
fn upgraded() -> (tempfile::TempDir, Install) {
    let (dir, install) = fresh();
    install_with(&install, &app("0.2.0", "exit 0"), "0.2.0", &[(HELPER, &helper("0.2.0"))]);
    keep(&install);
    install_with(&install, &app("0.3.1", "exit 3"), "0.3.1", &[(HELPER, &helper("0.3.1"))]);
    (dir, install)
}

/// Bug: the put-back returns the old program and leaves the new helper.
#[test]
fn the_put_back_returns_the_program_and_the_helper_of_the_previous_manifest() {
    let _serial = serial();
    let (_dir, install) = upgraded();
    let manifest = read(file(&install, "manifest.previous"));

    assert_eq!(failed_restart(&install), PutBack::Done);

    assert_eq!(read(install.binary()), app("0.2.0", "exit 0"));
    assert_eq!(read(file(&install, HELPER)), helper("0.2.0"));
    assert_eq!(read(install.manifest()), manifest);
}

/// Bug: a put-back that mixes builds and says it worked.
#[test]
fn a_kept_file_that_is_not_the_one_the_previous_manifest_names_changes_nothing() {
    let _serial = serial();
    let longer = |content: String| content + "# longer\n";
    // The same size as the right file, another version line.
    let spoils = [
        ("program of another size", "simple-ide.previous", Some(longer(app("0.2.0", "exit 0")))),
        ("program of another version", "simple-ide.previous", Some(app("0.1.9", "exit 0"))),
        ("helper of another size", PREVIOUS_HELPER, Some(longer(helper("0.2.0")))),
        ("helper of another version", PREVIOUS_HELPER, Some(helper("0.1.9"))),
        ("helper missing", PREVIOUS_HELPER, None),
    ];
    for (case, name, content) in spoils {
        let (_dir, install) = upgraded();
        match content {
            Some(content) => write_file(&file(&install, name), &content, 0o755),
            None => fs::remove_file(file(&install, name)).unwrap(),
        }
        let before = snapshot(install.dir());

        let put_back = failed_restart(&install);

        assert!(matches!(put_back, PutBack::Failed(_)), "{case}: {put_back:?}");
        assert_eq!(snapshot(install.dir()), before, "{case}");
    }
}

/// Bug: a helper the previous build does not start is removed, or replaced by a file of yet another build.
#[test]
fn a_previous_manifest_without_helpers_leaves_the_helper_where_it_is() {
    let _serial = serial();
    let (_dir, install) = fresh();
    install_with(&install, &app("0.2.0", "exit 0"), "0.2.0", &[]);
    keep(&install);
    write_file(&file(&install, PREVIOUS_HELPER), &helper("0.1.0"), 0o755);
    install_with(&install, &app("0.3.1", "exit 3"), "0.3.1", &[(HELPER, &helper("0.3.1"))]);

    assert_eq!(failed_restart(&install), PutBack::Done);

    assert_eq!(read(install.binary()), app("0.2.0", "exit 0"));
    assert_eq!(read(file(&install, HELPER)), helper("0.3.1"));
}

/// Bug: two builds are taken for one because their files have one size, so an install after an interrupted one keeps a
/// half of the new build as the previous one.
#[test]
fn after_an_interrupted_install_the_next_one_and_its_put_back_return_the_previous_build() {
    let _serial = serial();
    for (case, program_went_in) in [("after the helper's rename", false), ("after the program's rename", true)] {
        let (_dir, install) = fresh();
        let old = (app("0.2.0", "exit 0"), helper("0.2.0"));
        let half = (app("0.3.1", "exit 0"), helper("0.3.1"));
        assert_eq!((old.0.len(), old.1.len()), (half.0.len(), half.1.len()), "the sizes must not tell them apart");
        install_with(&install, &old.0, "0.2.0", &[(HELPER, &old.1)]);
        keep(&install);
        write_file(&file(&install, HELPER), &half.1, 0o755);
        if program_went_in {
            write_file(&install.binary(), &half.0, 0o755);
        }
        let manifest = read(install.manifest());
        publish_with(&install, "0.4.0", &app("0.4.0", "exit 3"), &[(HELPER, &helper("0.4.0"))]);
        install_build(&install, &newest(&install), in_a_while()).unwrap();

        assert_eq!(failed_restart(&install), PutBack::Done, "{case}");

        assert_eq!(read(install.binary()), old.0, "{case}");
        assert_eq!(read(file(&install, HELPER)), old.1, "{case}");
        assert_eq!(read(install.manifest()), manifest, "{case}");
    }
}
