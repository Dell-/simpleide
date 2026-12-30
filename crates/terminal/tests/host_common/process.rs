//! What the tests ask the system about a process and do to one: Linux reads `/proc`, macOS asks `ps`, Windows is asked
//! through a handle.

#[cfg(windows)]
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
#[cfg(windows)]
use windows_sys::Win32::Foundation::WAIT_TIMEOUT;
#[cfg(windows)]
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess, WaitForSingleObject,
};

/// The letter of the process's state (`S` sleeping, `Z` zombie); none once it is reaped.
#[cfg(target_os = "linux")]
pub fn state(pid: u32) -> Option<char> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    stat.rsplit(')').next()?.trim().chars().next()
}

#[cfg(all(unix, not(target_os = "linux")))]
pub fn state(pid: u32) -> Option<char> {
    let ps = std::process::Command::new("ps").args(["-o", "stat=", "-p", &pid.to_string()]).output().expect("ps runs");
    String::from_utf8_lossy(&ps.stdout).trim().chars().next()
}

/// Alive = not reaped and not a zombie.
#[cfg(unix)]
pub fn pid_alive(pid: u32) -> bool {
    !matches!(state(pid), None | Some('Z'))
}

#[cfg(windows)]
pub fn pid_alive(pid: u32) -> bool {
    // SAFETY: the handle is open.
    opened(PROCESS_SYNCHRONIZE, pid).is_some_and(|p| unsafe { WaitForSingleObject(p.as_raw_handle(), 0) } == WAIT_TIMEOUT)
}

/// No handle for a number that no process has, or one of another user's.
#[cfg(windows)]
fn opened(access: u32, pid: u32) -> Option<OwnedHandle> {
    // SAFETY: the call takes numbers alone.
    let process = unsafe { OpenProcess(access, 0, pid) };
    // SAFETY: a new handle that nothing else owns.
    (!process.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(process) })
}

#[cfg(unix)]
pub fn end(pid: u32) {
    let _ = std::process::Command::new("kill").args(["-KILL", &pid.to_string()]).status();
}

#[cfg(windows)]
pub fn end(pid: u32) {
    if let Some(process) = opened(PROCESS_TERMINATE, pid) {
        // SAFETY: the handle is open; an ended process refuses, which is what was asked.
        unsafe { TerminateProcess(process.as_raw_handle(), 1) };
    }
}

/// The machine's load, for the panic of a wait; none where it is not told.
pub fn load() -> String {
    std::fs::read_to_string("/proc/loadavg").unwrap_or_default()
}
