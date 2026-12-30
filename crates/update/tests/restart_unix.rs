//! `restart` and its put-back with fake programs in a temporary `D`.
#![cfg(unix)]

mod common;

use std::cell::Cell;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use common::{ANSWERS_UP, dot_files, install_old, newest, program, publish, serial, v, write_script};
use update::{Install, PutBack, RestartCause, RestartError, RestartRequest, RunningCopy, install_build, restart};

fn spawn(exe: &Path, args: &[OsString]) -> io::Result<Child> {
    Command::new(exe).args(args).spawn()
}

fn request() -> RestartRequest {
    RestartRequest { size: Some((1100.0, 700.0)), maximized: true, record: None }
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

    let record = Some("4211-1718000000");
    let folder = Some(Path::new("/work/project"));
    let mut child = restart(&install, &request(), record, folder, &v("0.2.0"), &spawn, in_a_while()).unwrap();
    assert!(child.wait().unwrap().success(), "the started process is handed back");

    let seen = fs::read_to_string(install.dir().join("args")).unwrap();
    assert_eq!(seen.trim(), format!("--restart-file {} /work/project", restart_file(&install).display()));
    let written = RestartRequest { record: record.map(str::to_string), ..request() };
    assert_eq!(RestartRequest::read(&install.dir().join("restart-copy")).unwrap(), written);
    assert_eq!(fs::read(install.binary()).unwrap(), installed);
    assert!(!restart_file(&install).exists());
    assert_eq!(dot_files(install.dir()), Vec::<PathBuf>::new());
}

#[test]
fn without_a_folder_only_the_restart_file_is_passed() {
    let _serial = serial();
    let (_dir, install) = installed_by_this_window(&program("simple-ide 0.3.1", ANSWERS_UP));
    let mut child = restart(&install, &request(), None, None, &v("0.2.0"), &spawn, in_a_while()).unwrap();
    child.wait().unwrap();
    let seen = fs::read_to_string(install.dir().join("args")).unwrap();
    assert_eq!(seen.split_whitespace().count(), 2, "{seen}");
}

#[test]
fn a_child_that_exits_at_once_puts_the_old_build_back() {
    let _serial = serial();
    let (_dir, install) = installed_by_this_window(&program("simple-ide 0.3.1", "exit 3"));
    let result = restart(&install, &request(), None, None, &v("0.2.0"), &spawn, in_a_while());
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
    let result = restart(&install, &request(), None, None, &v("0.2.0"), &refuse, in_a_while());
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
    let result = restart(&install, &request(), None, None, &v("0.2.0"), &kept, started + Duration::from_secs(2));
    assert_eq!(result.err(), Some(RestartError { cause: RestartCause::Timeout, put_back: PutBack::Done }));
    // Killed at the deadline, not waited for (it sleeps 30 s); a busy machine may take seconds to put the files back.
    assert!(started.elapsed() < Duration::from_secs(15), "{:?}", started.elapsed());
    let probe = Command::new("kill").args(["-0", &pid.get().to_string()]).stderr(Stdio::null()).status().unwrap();
    assert!(!probe.success(), "the child {} is still there", pid.get());
    assert_old_build_back(&install);
}

#[test]
fn a_restart_folder_that_cannot_be_read_is_not_a_window_that_came_up() {
    let _serial = serial();
    let hide = "chmod 000 \"$(dirname \"$2\")\"; exec sleep 30";
    let (_dir, install) = installed_by_this_window(&program("simple-ide 0.3.1", hide));
    let result =
        restart(&install, &request(), None, None, &v("0.2.0"), &spawn, Instant::now() + Duration::from_secs(2));
    let readable_anyway = fs::read_dir(install.restarts()).is_ok();
    fs::set_permissions(install.restarts(), fs::Permissions::from_mode(0o755)).unwrap();
    if readable_anyway {
        eprintln!("SKIPPED: running as root, a folder without permissions is still readable");
        return;
    }
    assert_eq!(result.err(), Some(RestartError { cause: RestartCause::Timeout, put_back: PutBack::Done }));
}

#[test]
fn another_writer_installed_it_so_nothing_is_put_back() {
    let _serial = serial();
    let (_dir, install) = installed_by_this_window(&program("simple-ide 0.3.1", "exit 3"));
    let (binary, manifest) = (fs::read(install.binary()).unwrap(), fs::read(install.manifest()).unwrap());
    // This window runs 0.1.0; the build that was replaced (0.2.0) is not its own.
    let result = restart(&install, &request(), None, None, &v("0.1.0"), &spawn, in_a_while());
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
    let result = restart(&install, &request(), None, None, &v("0.2.0"), &spawn, in_a_while());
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
    let result = restart(&install, &request(), None, None, &v("0.2.0"), &spawn, in_a_while());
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

/// Homebrew's folder with 0.2.0 installed: the version's folder in `Cellar`, the links `opt`, `bin` and the icon's.
struct Brew {
    prefix: tempfile::TempDir,
}

const BUNDLE: &str = "Simple IDE.app";
const IN_BUNDLE: &str = "Contents/MacOS/simple-ide";

impl Brew {
    fn with(script: &str) -> Brew {
        let brew = Brew { prefix: tempfile::tempdir().unwrap() };
        brew.pour("0.2.0", script);
        for folder in ["opt", "bin", "Applications"] {
            fs::create_dir(brew.at(folder)).unwrap();
        }
        brew.link("0.2.0");
        symlink(brew.at("opt/simple-ide").join(BUNDLE), brew.at("Applications").join(BUNDLE)).unwrap();
        brew
    }

    fn at(&self, path: &str) -> PathBuf {
        self.prefix.path().canonicalize().unwrap().join(path)
    }

    fn keg(&self, version: &str) -> PathBuf {
        self.at("Cellar/simple-ide").join(version)
    }

    fn program(&self, version: &str) -> PathBuf {
        self.keg(version).join(BUNDLE).join(IN_BUNDLE)
    }

    fn pour(&self, version: &str, script: &str) {
        fs::create_dir_all(self.program(version).parent().unwrap()).unwrap();
        write_script(&self.program(version), script);
    }

    fn link(&self, version: &str) {
        for (link, target) in [("opt/simple-ide", self.keg(version)), ("bin/simple-ide", self.program(version))] {
            let _ = fs::remove_file(self.at(link));
            symlink(target, self.at(link)).unwrap();
        }
    }

    /// Each path a system may give as the running program's.
    fn start_paths(&self) -> [PathBuf; 4] {
        [
            self.program("0.2.0"),
            self.at("bin/simple-ide"),
            self.at("opt/simple-ide").join(BUNDLE).join(IN_BUNDLE),
            self.at("Applications").join(BUNDLE).join(IN_BUNDLE),
        ]
    }

    /// A window of 0.2.0 for each start path, as found before anything changed.
    fn windows(&self) -> [RunningCopy; 4] {
        self.start_paths().map(|path| RunningCopy::new(path, None))
    }
}

fn rows() -> Vec<(String, u32)> {
    vec![("terminal".into(), 1)]
}

fn assert_rows(windows: &[RunningCopy], expected: &[(String, u32)]) {
    for window in windows {
        assert_eq!(window.next_keeps(&v("0.2.0"), rows()), expected, "{}", window.own_exe.display());
    }
}

// Breaks (bug): Homebrew's copy, which nothing replaced, promises to keep nothing and asks before every restart.
#[test]
fn homebrews_program_as_it_started_gives_the_running_builds_rows() {
    let _serial = serial();
    let brew = Brew::with("exit 0");
    assert_rows(&brew.windows(), &rows());
}

// Breaks (bug): after `brew upgrade` the restart counts on the old build's rows, or starts the replaced version.
#[test]
fn after_an_upgrade_there_are_no_rows_and_the_new_version_is_started() {
    let _serial = serial();
    for old_is_kept in [false, true] {
        let brew = Brew::with("exit 3");
        let windows = brew.windows();
        brew.pour("0.3.1", ANSWERS_UP);
        brew.link("0.3.1");
        if !old_is_kept {
            fs::remove_dir_all(brew.keg("0.2.0")).unwrap();
        }
        assert_rows(&windows, &[]);
        let args = brew.program("0.3.1").with_file_name("args");
        let restarts = brew.at("restarts");
        for window in &windows {
            let started = window.restart(&restarts, &request(), None, &v("0.2.0"), &spawn, in_a_while());
            started.unwrap().wait().unwrap();
            fs::remove_file(&args).expect("the new version was started");
        }
    }
}

// Breaks (bug): `brew reinstall` of the same version ends the terminals of a restart.
#[test]
fn the_same_version_installed_again_gives_the_running_builds_rows() {
    let _serial = serial();
    let brew = Brew::with("exit 0");
    let windows = brew.windows();
    fs::remove_dir_all(brew.keg("0.2.0")).unwrap();
    brew.pour("0.2.0", "exit 0");
    brew.link("0.2.0");
    assert_rows(&windows, &rows());
}

// Breaks (bug): a restart of a removed program ends programs for a window that cannot come.
#[test]
fn a_removed_program_has_no_rows_and_does_not_start() {
    let _serial = serial();
    let brew = Brew::with("exit 0");
    let windows = brew.windows();
    fs::remove_dir_all(brew.at("Cellar")).unwrap();
    assert_rows(&windows, &[]);
    for window in &windows {
        let result = window.restart(&brew.at("restarts"), &request(), None, &v("0.2.0"), &spawn, in_a_while());
        assert!(
            matches!(&result, Err(RestartError { cause: RestartCause::Spawn(_), put_back: PutBack::NotNeeded })),
            "{result:?}"
        );
    }
}

fn copy_elsewhere(body: &str, install: Option<Install>) -> (tempfile::TempDir, RunningCopy) {
    let dir = tempfile::tempdir().unwrap();
    let own_exe = dir.path().join("simple-ide");
    write_script(&own_exe, body);
    let copy = RunningCopy::new(own_exe, install);
    (dir, copy)
}

// Breaks (bug): a copy started from another folder starts, or puts back, the user's installed program.
#[test]
fn a_copy_elsewhere_starts_its_own_program_and_leaves_the_install_alone() {
    let _serial = serial();
    let (_dir, install) = installed_by_this_window(&program("simple-ide 0.3.1", ANSWERS_UP));
    let (binary, manifest) = (fs::read(install.binary()).unwrap(), fs::read(install.manifest()).unwrap());
    let (dir, copy) = copy_elsewhere("echo \"$@\" > \"$(dirname \"$0\")/args\"; exit 3", Some(install.clone()));
    let restarts = dir.path().join("restarts");
    let result = copy.restart(&restarts, &request(), None, &v("0.2.0"), &spawn, in_a_while());
    assert!(
        matches!(&result, Err(RestartError { cause: RestartCause::Exited(_), put_back: PutBack::NotNeeded })),
        "{result:?}"
    );
    let args = fs::read_to_string(dir.path().join("args")).expect("the own program was started");
    assert!(args.contains(&restarts.display().to_string()), "{args}");
    assert!(!install.dir().join("args").exists());
    assert_eq!(fs::read(install.binary()).unwrap(), binary);
    assert_eq!(fs::read(install.manifest()).unwrap(), manifest);
    assert!(!install.restarts().exists());
}

// Breaks (bug): the installed copy, restarted through its `RunningCopy`, loses its folder or its put-back.
#[test]
fn the_installed_copy_restarts_from_its_install_and_puts_the_old_build_back() {
    let _serial = serial();
    let broken = "echo \"$@\" > \"$(dirname \"$0\")/args\"; exit 3";
    let (dir, install) = installed_by_this_window(&program("simple-ide 0.3.1", broken));
    let copy = RunningCopy::new(install.binary(), Some(install.clone()));
    let unused = dir.path().join("unused");
    let result = copy.restart(&unused, &request(), None, &v("0.2.0"), &spawn, in_a_while());
    assert!(
        matches!(&result, Err(RestartError { cause: RestartCause::Exited(_), put_back: PutBack::Done })),
        "{result:?}"
    );
    let seen = fs::read_to_string(install.dir().join("args")).unwrap();
    assert_eq!(seen.trim(), format!("--restart-file {}", restart_file(&install).display()));
    assert!(!unused.exists());
    assert_old_build_back(&install);
}

// Breaks (bug): a new window that hangs stays beside this one, and its restart file is left.
#[test]
fn a_copy_elsewhere_that_hangs_is_killed_and_its_restart_file_removed() {
    let _serial = serial();
    let (dir, copy) = copy_elsewhere("exec sleep 30", None);
    let restarts = dir.path().join("restarts");
    let pid = Cell::new(0);
    let kept = |path: &Path, args: &[OsString]| spawn(path, args).inspect(|child| pid.set(child.id()));
    let deadline = Instant::now() + Duration::from_secs(2);
    let request = RestartRequest { record: Some("4211-1718000000".into()), ..request() };
    let result = copy.restart(&restarts, &request, None, &v("0.2.0"), &kept, deadline);
    assert_eq!(result.err(), Some(RestartError { cause: RestartCause::Timeout, put_back: PutBack::NotNeeded }));
    let probe = Command::new("kill").args(["-0", &pid.get().to_string()]).stderr(Stdio::null()).status().unwrap();
    assert!(!probe.success(), "the child {} is still there", pid.get());
    assert_eq!(fs::read_dir(&restarts).unwrap().count(), 0, "restart file left");
}

// Breaks (bug): the record of the window's programs does not reach the new window of a copy that is not installed.
#[test]
fn a_copy_elsewhere_gives_the_new_window_the_whole_request_and_the_folder() {
    let _serial = serial();
    let (dir, copy) = copy_elsewhere(ANSWERS_UP, None);
    let restarts = dir.path().join("restarts");
    let request = RestartRequest { record: Some("4211-1718000000".into()), ..request() };
    let folder = Some(Path::new("/work/project"));
    let mut child = copy.restart(&restarts, &request, folder, &v("0.2.0"), &spawn, in_a_while()).unwrap();
    child.wait().unwrap();
    let seen = fs::read_to_string(dir.path().join("args")).unwrap();
    let file = restarts.join(std::process::id().to_string());
    assert_eq!(seen.trim(), format!("--restart-file {} /work/project", file.display()));
    assert_eq!(RestartRequest::read(&dir.path().join("restart-copy")).unwrap(), request);
}

// Breaks (bug): a program is started without the restart file that tells this window when the new one is up.
#[test]
fn a_restart_folder_that_cannot_be_made_starts_nothing() {
    let _serial = serial();
    let (dir, copy) = copy_elsewhere("exit 0", None);
    let closed = dir.path().join("closed");
    fs::create_dir(&closed).unwrap();
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o555)).unwrap();
    if fs::create_dir(closed.join("probe")).is_ok() {
        eprintln!("SKIPPED: running as root, a read-only folder is still writable");
        return;
    }
    let never = |_: &Path, _: &[OsString]| -> io::Result<Child> { panic!("a program was started") };
    let restarts = closed.join("restarts");
    let result = copy.restart(&restarts, &request(), None, &v("0.2.0"), &never, in_a_while());
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o755)).unwrap();
    let Err(RestartError { cause: RestartCause::Spawn(reason), put_back: PutBack::NotNeeded }) = result else {
        panic!("{result:?}")
    };
    assert!(reason.contains(&restarts.display().to_string()), "{reason}");
}
