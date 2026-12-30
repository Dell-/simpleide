//! What the host's helper gets from the window that starts it, on a real Windows. The helper is this test program.
#![cfg(all(windows, feature = "test-support"))]

use std::ffi::OsStr;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use terminal::host::HelperProcess;
use terminal::test_transport::start_helper;
use windows_sys::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob, JOB_OBJECT_LIMIT_BREAKAWAY_OK,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, ResetEvent,
    SetEvent, TerminateProcess, WaitForSingleObject,
};

/// The folder the helper writes what it got into; without it the helper is a test that does nothing.
const REPORT: &str = "TERMINAL_HELPER_REPORT";
/// The number of an event that the helper signals: it means that event there only if the helper inherited it.
const EVENT: &str = "TERMINAL_HELPER_EVENT";
/// An argument of the helper that only a command line written with care carries whole.
const AWKWARD: &str = "a \"b\" \u{e9}\u{4e2d}\\";
const ARGS: [&str; 5] = ["--exact", "helper_reports_what_it_got", "--test-threads=1", "--skip", AWKWARD];
const LIMIT: Duration = Duration::from_secs(20);

#[test]
fn helper_reports_what_it_got() {
    let Some(folder) = std::env::var_os(REPORT).map(PathBuf::from) else {
        return;
    };
    let event: usize = std::env::var(EVENT).unwrap().parse().unwrap();
    // SAFETY: a number that means nothing here is answered with an error.
    unsafe { SetEvent(event as HANDLE) };
    let current = std::env::current_dir().unwrap();
    let last = std::env::args().next_back().unwrap();
    std::fs::write(folder.join("report"), format!("{}\n{last}", current.display())).unwrap();
}

/// Ends the helper also when the test fails.
struct Ended(HelperProcess);

impl Drop for Ended {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Ended {
    fn exits(&mut self) {
        let asked = Instant::now();
        let status = loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                break status;
            }
            assert!(asked.elapsed() < LIMIT, "the helper still runs");
            std::thread::sleep(Duration::from_millis(20));
        };
        assert!(status.success(), "{status}");
    }
}

/// An event a started program inherits.
fn inheritable_event() -> OwnedHandle {
    // SAFETY: no attributes and no name; a manual-reset event.
    let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
    assert!(!event.is_null());
    // SAFETY: the handle is open.
    assert_ne!(unsafe { SetHandleInformation(event, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) }, 0);
    // SAFETY: a new handle that nothing else owns.
    unsafe { OwnedHandle::from_raw_handle(event) }
}

fn waited(event: &OwnedHandle) -> u32 {
    // SAFETY: the handle is open.
    unsafe { WaitForSingleObject(event.as_raw_handle(), 0) }
}

fn environment(folder: &Path, event: &OwnedHandle) -> Vec<(String, String)> {
    let folder = folder.to_str().unwrap().to_string();
    vec![(REPORT.into(), folder), (EVENT.into(), (event.as_raw_handle() as usize).to_string())]
}

/// Starts the helper and gives what it reported: its current folder and its last argument.
fn started(event: &OwnedHandle) -> (PathBuf, String) {
    let folder = tempfile::tempdir().unwrap();
    let program = std::env::current_exe().unwrap();
    let args = ARGS.map(OsStr::new);
    let mut helper = Ended(start_helper(&program, &args, &environment(folder.path(), event)).unwrap());
    assert_ne!(helper.0.id(), 0);
    helper.exits();
    let report = std::fs::read_to_string(folder.path().join("report")).unwrap();
    let (current, last) = report.split_once('\n').unwrap();
    (current.into(), last.into())
}

// Bug: a pipe or a file of the window that stays open as long as the host lives.
#[test]
fn no_inheritable_handle_of_the_window_reaches_the_helper() {
    let event = inheritable_event();
    // The control: a program started the ordinary way has the event.
    let folder = tempfile::tempdir().unwrap();
    let env = environment(folder.path(), &event);
    let mut ordinary = Command::new(std::env::current_exe().unwrap());
    assert!(ordinary.args(ARGS).envs(env).status().unwrap().success());
    assert_eq!(waited(&event), WAIT_OBJECT_0, "the control");
    // SAFETY: the handle is open.
    unsafe { ResetEvent(event.as_raw_handle()) };

    started(&event);

    assert_eq!(waited(&event), WAIT_TIMEOUT, "the helper has the event");
}

// Bug: a host that keeps the project's folder, which then cannot be renamed or removed, for as long as it lives.
#[test]
fn the_helper_runs_in_its_own_folder_and_gets_its_arguments_whole() {
    let program = std::env::current_exe().unwrap();
    let own = program.parent().unwrap();
    assert_ne!(std::env::current_dir().unwrap(), own, "the test stands elsewhere, as a window in its project");

    let (current, last) = started(&inheritable_event());

    assert_eq!(current, own);
    assert_eq!(last, AWKWARD);
}

/// The folder the starter and the helper it starts meet in; without it each is a test that does nothing.
const MEET: &str = "TERMINAL_STARTER_FOLDER";

fn waits_for(file: &Path) {
    let asked = Instant::now();
    while !file.exists() {
        assert!(asked.elapsed() < LIMIT, "no {}", file.display());
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn starter_starts_a_helper_and_stays() {
    let Some(folder) = std::env::var_os(MEET).map(PathBuf::from) else {
        return;
    };
    // Sent once this process is in the test's job: what it starts before is in none.
    waits_for(&folder.join("go"));
    let program = std::env::current_exe().unwrap();
    let args = ["--exact", "helper_stays"].map(OsStr::new);
    let helper = start_helper(&program, &args, &[]).unwrap();
    std::fs::write(folder.join("written"), helper.id().to_string()).unwrap();
    std::fs::rename(folder.join("written"), folder.join("helper")).unwrap();
    std::thread::sleep(LIMIT * 2);
}

#[test]
fn helper_stays() {
    if std::env::var_os(MEET).is_some() {
        std::thread::sleep(LIMIT * 2);
    }
}

/// A job that ends what is in it when it is closed and lets a process leave that asks to.
fn job_that_allows_breakaway() -> OwnedHandle {
    // SAFETY: no attributes and no name.
    let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    assert!(!job.is_null());
    // SAFETY: a new handle that nothing else owns.
    let job = unsafe { OwnedHandle::from_raw_handle(job) };
    // SAFETY: a structure of numbers.
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK;
    let size = size_of_val(&limits) as u32;
    let info = (&raw const limits).cast();
    // SAFETY: the structure and its size belong to the class named.
    let set = unsafe { SetInformationJobObject(job.as_raw_handle(), JobObjectExtendedLimitInformation, info, size) };
    assert_ne!(set, 0);
    job
}

/// Ends the starter also when the test fails.
struct Starter(Child);

impl Drop for Starter {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A process that is not this one's child; ended when dropped.
struct Other(OwnedHandle);

impl Other {
    fn open(id: u32) -> Other {
        let access = PROCESS_SYNCHRONIZE | PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION;
        // SAFETY: the call takes numbers alone.
        let process = unsafe { OpenProcess(access, 0, id) };
        assert!(!process.is_null(), "{}", std::io::Error::last_os_error());
        // SAFETY: a new handle that nothing else owns.
        Other(unsafe { OwnedHandle::from_raw_handle(process) })
    }
}

impl Drop for Other {
    fn drop(&mut self) {
        // SAFETY: the handle is open; an ended process refuses, which is what was asked.
        unsafe { TerminateProcess(self.0.as_raw_handle(), 1) };
        // SAFETY: as above.
        unsafe { WaitForSingleObject(self.0.as_raw_handle(), LIMIT.as_millis() as u32) };
    }
}

// Bug: the helper stays in the job of whatever launched the window, and ends with it, and the shells with the helper.
#[test]
fn the_helper_leaves_a_job_that_lets_it_and_outlives_its_starter() {
    let folder = tempfile::tempdir().unwrap();
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(["--exact", "starter_starts_a_helper_and_stays"]).env(MEET, folder.path());
    let mut starter = Starter(command.spawn().unwrap());
    let job = job_that_allows_breakaway();
    // SAFETY: both handles are open.
    assert_ne!(unsafe { AssignProcessToJobObject(job.as_raw_handle(), starter.0.as_raw_handle()) }, 0);
    std::fs::write(folder.path().join("go"), "").unwrap();
    waits_for(&folder.path().join("helper"));
    let helper = Other::open(std::fs::read_to_string(folder.path().join("helper")).unwrap().parse().unwrap());
    let mut inside = 0;
    // SAFETY: both handles are open.
    assert_ne!(unsafe { IsProcessInJob(helper.0.as_raw_handle(), job.as_raw_handle(), &mut inside) }, 0);
    assert_eq!(inside, 0, "the helper is in the starter's job");

    drop(job);

    starter.0.wait().unwrap();
    assert_eq!(waited(&helper.0), WAIT_TIMEOUT, "the helper ended with its starter");
}
