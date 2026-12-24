//! `restart` and its put-back with fake programs in a temporary `D`.
#![cfg(unix)]

mod common;

use std::cell::Cell;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use common::{ANSWERS_UP, dot_files, install_old, newest, program, publish, serial, v, write_script};
use update::{Install, PutBack, RestartCause, RestartError, RestartRequest, install_build, restart};

fn spawn(exe: &Path, args: &[OsString]) -> io::Result<Child> {
    Command::new(exe).args(args).spawn()
}

fn request() -> RestartRequest {
    RestartRequest { size: Some((1100.0, 700.0)), maximized: true }
}

fn in_a_while() -> Instant {
    Instant::now() + Duration::from_secs(5)
}

fn restart_file(install: &Install) -> PathBuf {
    install.restarts().join(std::process::id().to_string())
}

/// `D` with 0.2.0 installed, then `new_script` published as 0.3.1 and installed by this 0.2.0 window.
fn installed_by_this_window(new_script: &str) -> (tempfile::TempDir, Install) {
    let dir = tempfile::tempdir().unwrap();
    let install = Install::at(dir.path().join("D"));
    install_old(&install, "0.2.0");
    publish(&install, "0.3.1", new_script);
    install_build(&install, &newest(&install), in_a_while()).unwrap();
    (dir, install)
}

fn assert_old_build_back(install: &Install) {
    let old = fs::read(install.previous()).unwrap();
    assert_eq!(fs::read(install.binary()).unwrap(), old);
    let manifest = fs::read(install.dir().join("manifest.previous")).unwrap();
    assert_eq!(fs::read(install.manifest()).unwrap(), manifest);
    assert!(String::from_utf8_lossy(&manifest).contains("version = 0.2.0"));
    assert!(!restart_file(install).exists(), "restart file left");
    assert_eq!(dot_files(install.dir()), Vec::<PathBuf>::new(), "temporary files");
}

#[test]
fn starts_the_installed_program_with_the_restart_file_and_puts_nothing_back() {
    let _serial = serial();
    let (_dir, install) = installed_by_this_window(&program("simple-ide 0.3.1", ANSWERS_UP));
    let installed = fs::read(install.binary()).unwrap();

    restart(&install, &request(), Some(Path::new("/work/project")), &v("0.2.0"), &spawn, in_a_while()).unwrap();

    let seen = fs::read_to_string(install.dir().join("args")).unwrap();
    assert_eq!(seen.trim(), format!("--restart-file {} /work/project", restart_file(&install).display()));
    assert_eq!(RestartRequest::read(&install.dir().join("restart-copy")).unwrap(), request());
    assert_eq!(fs::read(install.binary()).unwrap(), installed);
    assert!(!restart_file(&install).exists());
    assert_eq!(dot_files(install.dir()), Vec::<PathBuf>::new());
}

#[test]
fn without_a_folder_only_the_restart_file_is_passed() {
    let _serial = serial();
    let (_dir, install) = installed_by_this_window(&program("simple-ide 0.3.1", ANSWERS_UP));
    restart(&install, &request(), None, &v("0.2.0"), &spawn, in_a_while()).unwrap();
    let seen = fs::read_to_string(install.dir().join("args")).unwrap();
    assert_eq!(seen.split_whitespace().count(), 2, "{seen}");
}

#[test]
fn a_child_that_exits_at_once_puts_the_old_build_back() {
    let _serial = serial();
    let (_dir, install) = installed_by_this_window(&program("simple-ide 0.3.1", "exit 3"));
    let result = restart(&install, &request(), None, &v("0.2.0"), &spawn, in_a_while());
    assert!(
        matches!(&result, Err(RestartError { cause: RestartCause::Exited(_), put_back: PutBack::Done })),
        "{result:?}"
    );
    assert_old_build_back(&install);
}

#[test]
fn a_start_that_fails_puts_the_old_build_back() {
    let _serial = serial();
    let (_dir, install) = installed_by_this_window(&program("simple-ide 0.3.1", ANSWERS_UP));
    let refuse = |_: &Path, _: &[OsString]| Err(io::Error::other("no process"));
    let result = restart(&install, &request(), None, &v("0.2.0"), &refuse, in_a_while());
    assert!(
        matches!(&result, Err(RestartError { cause: RestartCause::Spawn(_), put_back: PutBack::Done })),
        "{result:?}"
    );
    assert_old_build_back(&install);
}

#[test]
fn a_child_that_hangs_is_killed_and_the_old_build_put_back_within_the_deadline() {
    let _serial = serial();
    let (_dir, install) = installed_by_this_window(&program("simple-ide 0.3.1", "exec sleep 30"));
    let pid = Cell::new(0);
    let kept = |path: &Path, args: &[OsString]| spawn(path, args).inspect(|child| pid.set(child.id()));
    let started = Instant::now();
    let result = restart(&install, &request(), None, &v("0.2.0"), &kept, started + Duration::from_secs(2));
    assert_eq!(result, Err(RestartError { cause: RestartCause::Timeout, put_back: PutBack::Done }));
    // Killed at the deadline, not waited for (it sleeps 30 s); a busy machine may take seconds to put the files back.
    assert!(started.elapsed() < Duration::from_secs(15), "{:?}", started.elapsed());
    let probe = Command::new("kill").args(["-0", &pid.get().to_string()]).stderr(Stdio::null()).status().unwrap();
    assert!(!probe.success(), "the child {} is still there", pid.get());
    assert_old_build_back(&install);
}

#[test]
fn another_writer_installed_it_so_nothing_is_put_back() {
    let _serial = serial();
    let (_dir, install) = installed_by_this_window(&program("simple-ide 0.3.1", "exit 3"));
    let (binary, manifest) = (fs::read(install.binary()).unwrap(), fs::read(install.manifest()).unwrap());
    // This window runs 0.1.0; the build that was replaced (0.2.0) is not its own.
    let result = restart(&install, &request(), None, &v("0.1.0"), &spawn, in_a_while());
    assert!(
        matches!(&result, Err(RestartError { cause: RestartCause::Exited(_), put_back: PutBack::NotNeeded })),
        "{result:?}"
    );
    assert_eq!(fs::read(install.binary()).unwrap(), binary);
    assert_eq!(fs::read(install.manifest()).unwrap(), manifest);
    assert!(!restart_file(&install).exists());
    assert_eq!(dot_files(install.dir()), Vec::<PathBuf>::new());
}

#[test]
fn no_previous_manifest_means_nothing_is_put_back() {
    let _serial = serial();
    let dir = tempfile::tempdir().unwrap();
    let install = Install::at(dir.path().join("D"));
    fs::create_dir_all(install.dir()).unwrap();
    write_script(&install.binary(), "exit 1");
    let result = restart(&install, &request(), None, &v("0.2.0"), &spawn, in_a_while());
    assert!(
        matches!(&result, Err(RestartError { cause: RestartCause::Exited(_), put_back: PutBack::NotNeeded })),
        "{result:?}"
    );
    assert!(!restart_file(&install).exists());
}

#[test]
fn a_put_back_that_cannot_be_written_is_reported() {
    let _serial = serial();
    let (_dir, install) = installed_by_this_window(&program("simple-ide 0.3.1", "exit 3"));
    // The restart file goes into `restarts/`, which stays writable; the put-back needs `D` itself.
    fs::create_dir_all(install.restarts()).unwrap();
    fs::set_permissions(install.dir(), fs::Permissions::from_mode(0o555)).unwrap();
    let writable_anyway = fs::write(install.dir().join(".probe"), "").is_ok();
    let result = restart(&install, &request(), None, &v("0.2.0"), &spawn, in_a_while());
    fs::set_permissions(install.dir(), fs::Permissions::from_mode(0o755)).unwrap();
    if writable_anyway {
        eprintln!("SKIPPED: running as root, a read-only folder is still writable");
        return;
    }
    assert!(
        matches!(&result, Err(RestartError { cause: RestartCause::Exited(_), put_back: PutBack::Failed(_) })),
        "{result:?}"
    );
    assert!(!restart_file(&install).exists());
}
