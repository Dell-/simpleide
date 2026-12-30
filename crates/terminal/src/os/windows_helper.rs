//! Windows: the start of the host's helper, and the handle it is waited for and ended by.

use std::ffi::OsStr;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::ExitStatusExt;
use std::path::Path;
use std::process::ExitStatus;

use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::Win32::System::Threading::{
    CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, CreateProcessW,
    GetExitCodeProcess, INFINITE, PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOW, TerminateProcess,
    WaitForSingleObject,
};

use super::windows::done;
use super::windows_command::{command_line, environment_block};

pub struct HelperProcess {
    process: OwnedHandle,
    id: u32,
}

impl HelperProcess {
    pub fn id(&self) -> u32 {
        self.id
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.ended_within(0)
    }

    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        self.ended_within(INFINITE)?.ok_or_else(|| io::ErrorKind::TimedOut.into())
    }

    pub fn kill(&mut self) -> io::Result<()> {
        // SAFETY: the handle is open.
        match done(unsafe { TerminateProcess(self.process.as_raw_handle(), 1) }) {
            // An ended process refuses to be ended, which is what was asked.
            Err(error) if self.try_wait()?.is_none() => Err(error),
            _ => Ok(()),
        }
    }

    fn ended_within(&self, milliseconds: u32) -> io::Result<Option<ExitStatus>> {
        let process = self.process.as_raw_handle();
        // SAFETY: the handle is open.
        match unsafe { WaitForSingleObject(process, milliseconds) } {
            WAIT_OBJECT_0 => {
                let mut code = 0;
                // SAFETY: the handle is open.
                done(unsafe { GetExitCodeProcess(process, &mut code) })?;
                Ok(Some(ExitStatus::from_raw(code)))
            }
            WAIT_TIMEOUT => Ok(None),
            _ => Err(io::Error::last_os_error()),
        }
    }
}

pub(crate) fn spawn_detached(helper: &Path, runtime: &Path, env: &[(String, String)]) -> io::Result<HelperProcess> {
    start_helper(helper, &["--runtime".as_ref(), runtime.as_os_str()], env)
}

/// Starts `program`, a whole path, in its own folder, with no window, in a process group of its own, out of the
/// caller's job where the job lets it go, and with no handle of the caller's.
pub fn start_helper(program: &Path, args: &[&OsStr], env: &[(String, String)]) -> io::Result<HelperProcess> {
    let folder = program.parent().filter(|_| program.is_absolute()).ok_or(io::ErrorKind::InvalidInput)?;
    let wide = |text: &OsStr| text.encode_wide().collect::<Vec<u16>>();
    let args: Vec<_> = args.iter().map(|arg| wide(arg)).collect();
    let line = command_line(&wide(program.as_os_str()), &args)?;
    let inherited = std::env::vars_os().map(|(name, value)| (wide(&name), wide(&value)));
    let block = environment_block(inherited, env)?;
    let program: Vec<u16> = wide(program.as_os_str()).into_iter().chain([0]).collect();
    let folder: Vec<u16> = wide(folder.as_os_str()).into_iter().chain([0]).collect();
    let flags = CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP | CREATE_UNICODE_ENVIRONMENT;
    let create = |flags: u32| {
        // The call may write into the line.
        let mut line = line.clone();
        // SAFETY: structures of numbers and pointers, for which zeros mean none.
        let mut startup: STARTUPINFOW = unsafe { std::mem::zeroed() };
        startup.cb = size_of::<STARTUPINFOW>() as u32;
        // With none named, a program may be given copies of the caller's standard handles.
        startup.dwFlags = STARTF_USESTDHANDLES;
        // SAFETY: as above.
        let mut started: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: every text ends with its zero, and all of them outlive the call.
        done(unsafe {
            CreateProcessW(
                program.as_ptr(),
                line.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                flags,
                block.as_ptr().cast(),
                folder.as_ptr(),
                &startup,
                &mut started,
            )
        })?;
        // SAFETY: two new handles that nothing else owns; the thread's is closed at once.
        let (process, _) = unsafe {
            (OwnedHandle::from_raw_handle(started.hProcess), OwnedHandle::from_raw_handle(started.hThread))
        };
        Ok(HelperProcess { process, id: started.dwProcessId })
    };
    create(flags | CREATE_BREAKAWAY_FROM_JOB).or_else(|error: io::Error| {
        // A job that lets no process leave refuses the whole start.
        if error.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32) { create(flags) } else { Err(error) }
    })
}
