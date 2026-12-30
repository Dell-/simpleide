//! A host that is a process of its own on a real Windows, started by `HostLink::start`. The helper is this test program.
#![cfg(all(windows, feature = "test-support"))]

mod host_common;
mod windows_common;

use std::ffi::OsStr;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::Arc;
use std::time::{Duration, Instant};

use host_common::{LIMIT, runtime_folder};
use terminal::host::{self, HostConfig};
use terminal::test_transport::start_helper;
use terminal::{HostLink, Session, SessionConfig};
use windows_common::{cmd, config, enter, palette, temp_home_env, wait_for_text, wait_until};
use windows_sys::Win32::Foundation::WAIT_TIMEOUT;
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess, WaitForSingleObject,
};

/// The runtime folder the helper hosts in; without it the helper is a test that does nothing.
const RUNTIME: &str = "TERMINAL_HOST_RUNTIME";
/// The folder the starter works in; without it the starter is a test that does nothing.
const MEET: &str = "TERMINAL_HOST_MEET";

#[test]
fn helper_runs_a_host() {
    let Some(runtime) = std::env::var_os(RUNTIME) else {
        return;
    };
    let mut config = HostConfig::new(PathBuf::from(runtime));
    config.shell_arguments = vec!["/d".into()];
    // The product's helper sets no bound yet, so its shells end with their window.
    config.orphan = Some(LIMIT * 3);
    host::run(config).unwrap();
}

/// A process held by its handle; ended when dropped.
struct Held(OwnedHandle);

impl Held {
    fn open(pid: u32) -> Held {
        // SAFETY: the call takes numbers alone.
        let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, 0, pid) };
        assert!(!process.is_null(), "{}", std::io::Error::last_os_error());
        // SAFETY: a new handle that nothing else owns.
        Held(unsafe { OwnedHandle::from_raw_handle(process) })
    }

    fn runs_after(&self, within: Duration) -> bool {
        // SAFETY: the handle is open.
        unsafe { WaitForSingleObject(self.0.as_raw_handle(), within.as_millis() as u32) == WAIT_TIMEOUT }
    }

    fn end(&self) {
        // SAFETY: the handle is open; an ended process refuses, which is what was asked.
        unsafe { TerminateProcess(self.0.as_raw_handle(), 1) };
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.end();
        self.runs_after(LIMIT);
    }
}

/// A link to a new host process in `runtime` and a shell of it at its prompt.
fn started(runtime: &Path, folder: &Path) -> (Arc<HostLink>, Session) {
    let program = std::env::current_exe().unwrap();
    let args = ["--exact", "helper_runs_a_host"].map(OsStr::new);
    let env = [(RUNTIME.to_string(), runtime.to_str().unwrap().to_string())];
    let deadline = Instant::now() + LIMIT;
    let spawn = || start_helper(&program, &args, &env);
    let link = Arc::new(HostLink::start(runtime, spawn, &|| Instant::now() < deadline).expect("the host is reached"));
    let config = SessionConfig { host: Some(link.clone()), env: temp_home_env(folder), ..config(&cmd(), folder) };
    let session = Session::start(config, |_| {}).expect("the shell starts in the host");
    wait_for_text(&session, ">");
    (link, session)
}

// Bugs: no window reaches the host its helper runs; a host that was killed is not told, or leaves its shells running.
#[test]
fn a_started_host_that_is_killed_is_told_as_lost_and_its_shells_are_gone() {
    let folder = tempfile::tempdir().unwrap();
    let runtime = runtime_folder();
    let (link, session) = started(runtime.path(), folder.path());
    assert_ne!(link.host_pid(), std::process::id());
    let host = Held::open(link.host_pid());
    let shell = Held::open(session.shell_pid().expect("the host told the pid"));
    enter(&session, "echo an^swered");
    wait_for_text(&session, "answered");
    assert!(!link.is_lost());

    host.end();

    wait_until("the link to be lost", || link.is_lost());
    assert!(!shell.runs_after(LIMIT), "the shell outlives its host");
}

#[test]
fn starter_starts_a_host_and_stays() {
    let Some(folder) = std::env::var_os(MEET).map(PathBuf::from) else {
        return;
    };
    let runtime = PathBuf::from(std::fs::read_to_string(folder.join("runtime")).unwrap());
    let (link, session) = started(&runtime, &folder);
    enter(&session, "echo be^fore");
    wait_for_text(&session, "before");
    let name = link.socket_name().unwrap();
    let told = format!("{}\n{}\n{name}", link.host_pid(), session.shell_pid().unwrap());
    std::fs::write(folder.join("written"), told).unwrap();
    std::fs::rename(folder.join("written"), folder.join("told")).unwrap();
    std::thread::sleep(LIMIT * 3);
}

/// Ends the starter also when the test fails.
struct Starter(Child);

impl Drop for Starter {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

// Bug: the shells end with a window that was killed, or the next window cannot reach a host that another one started.
#[test]
fn after_its_starter_is_killed_another_link_takes_the_shell() {
    let folder = tempfile::tempdir().unwrap();
    let runtime = runtime_folder();
    std::fs::write(folder.path().join("runtime"), runtime.path().to_str().unwrap()).unwrap();
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(["--exact", "starter_starts_a_host_and_stays"]).env(MEET, folder.path());
    let mut starter = Starter(command.spawn().unwrap());
    wait_until("the starter's shell", || folder.path().join("told").exists());
    let told = std::fs::read_to_string(folder.path().join("told")).unwrap();
    let [host_pid, shell_pid, name] = told.lines().collect::<Vec<_>>()[..] else { panic!("{told:?}") };
    let host_pid = host_pid.parse().unwrap();
    let _host = Held::open(host_pid);
    let shell = Held::open(shell_pid.parse().unwrap());

    starter.0.kill().unwrap();
    starter.0.wait().unwrap();

    let (link, listed) = HostLink::adopt(runtime.path(), name, host_pid, Instant::now() + LIMIT, &|| true).expect("adopt");
    let [info] = &listed[..] else { panic!("{listed:?}") };
    assert_eq!(info.shell_pid.to_string(), shell_pid);
    let session = Session::attach(&link, info.id, palette(), Instant::now() + LIMIT, |_| {}).expect("attach");
    wait_for_text(&session, "before");
    enter(&session, "echo af^ter");
    wait_for_text(&session, "after");
    assert!(shell.runs_after(Duration::ZERO));
}
