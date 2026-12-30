//! Windows: a shell of this process. No host runs on this system yet: its transport reports "not supported".

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::process::{Child, ExitStatus};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use alacritty_terminal::tty;
use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, HANDLE};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_BASIC_PROCESS_ID_LIST, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectBasicAccountingInformation, JobObjectBasicProcessIdList, JobObjectExtendedLimitInformation,
    QueryInformationJobObject, SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories};
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, GetProcessId, INFINITE, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
};

use super::KILL_AFTER;
use super::list::{listed, running_in_job};

pub(crate) fn own_uid() -> u32 {
    0
}

pub(crate) fn is_executable(path: &Path) -> bool {
    path.is_file()
}

pub(crate) fn spawn_detached(_: &Path, _: &Path, _: &[(String, String)]) -> io::Result<Child> {
    Err(io::ErrorKind::Unsupported.into())
}

pub(crate) fn exit_status(_: i32) -> Option<ExitStatus> {
    None
}

pub(crate) fn make_blocking(_: &tty::Pty) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// The host's transport on this system is written with its build: binding reports "not supported",
/// so no value of these types exists.
pub(crate) enum Listener {}

impl Listener {
    pub fn bind(_: &Path) -> io::Result<Listener> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub fn try_clone(&self) -> io::Result<Listener> {
        match *self {}
    }

    pub fn set_nonblocking(&self, _: bool) -> io::Result<()> {
        match *self {}
    }
}

pub(crate) enum Stream {}

impl Stream {
    pub fn connect(_: &Path) -> io::Result<Stream> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub fn pair() -> io::Result<(Stream, Stream)> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub fn try_clone(&self) -> io::Result<Stream> {
        match *self {}
    }

    pub fn set_nonblocking(&self, _: bool) -> io::Result<()> {
        match *self {}
    }

    pub fn set_read_timeout(&self, _: Option<Duration>) -> io::Result<()> {
        match *self {}
    }

    pub fn set_write_timeout(&self, _: Option<Duration>) -> io::Result<()> {
        match *self {}
    }

    pub fn shutdown(&self, _: Shutdown) -> io::Result<()> {
        match *self {}
    }
}

impl std::os::windows::io::AsRawSocket for Stream {
    fn as_raw_socket(&self) -> std::os::windows::io::RawSocket {
        match *self {}
    }
}

// `Poller::modify_with_mode` and `delete` take `AsSource`, which is `AsSocket` on Windows.
impl std::os::windows::io::AsSocket for Stream {
    fn as_socket(&self) -> std::os::windows::io::BorrowedSocket<'_> {
        match *self {}
    }
}

impl Read for Stream {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        match *self {}
    }
}

impl Write for Stream {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        match *self {}
    }

    fn flush(&mut self) -> io::Result<()> {
        match *self {}
    }
}

fn done(result: i32) -> io::Result<()> {
    if result == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

fn set_job<T>(job: &OwnedHandle, class: i32, limits: &T) -> io::Result<()> {
    // SAFETY: the handle is open and the call reads the size it is given.
    done(unsafe {
        SetInformationJobObject(job.as_raw_handle(), class, std::ptr::from_ref(limits).cast(), size_of::<T>() as u32)
    })
}

/// A job that holds `shell` and ends it and all it starts when the job's last handle closes. It has no name and its
/// handle is not inherited: a child with a copy would keep the job open after this process has died.
fn job_holding(shell: HANDLE) -> io::Result<OwnedHandle> {
    // SAFETY: no attributes and no name.
    let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if job.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a new handle that nothing else owns.
    let job = unsafe { OwnedHandle::from_raw_handle(job) };
    // SAFETY: a zeroed structure asks for no limit.
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    set_job(&job, JobObjectExtendedLimitInformation, &limits)?;
    let target = job.as_raw_handle();
    #[cfg(feature = "test-support")]
    let target = if super::TEST_JOB_FAILS.get() { std::ptr::null_mut() } else { target };
    // SAFETY: both handles are open; a null job is refused.
    done(unsafe { AssignProcessToJobObject(target, shell) })?;
    Ok(job)
}

/// One look at the job's processes, written into `room`, in the form `listed` asks for.
fn job_pids(job: &OwnedHandle, room: &mut [i32]) -> (i32, i32) {
    // The list's two counts, then its pids; `usize` for the alignment.
    let head = std::mem::offset_of!(JOBOBJECT_BASIC_PROCESS_ID_LIST, ProcessIdList) / size_of::<usize>();
    let mut buffer = vec![0usize; head + room.len()];
    // SAFETY: the call writes at most the size it is given.
    let asked = unsafe {
        QueryInformationJobObject(
            job.as_raw_handle(),
            JobObjectBasicProcessIdList,
            buffer.as_mut_ptr().cast(),
            size_of_val(buffer.as_slice()) as u32,
            std::ptr::null_mut(),
        )
    };
    if asked == 0 {
        let error = io::Error::last_os_error().raw_os_error().unwrap_or(-1);
        // A list that does not fit counts as one that filled its room.
        return if error == ERROR_MORE_DATA as i32 { (room.len() as i32, 0) } else { (0, error) };
    }
    // SAFETY: the call succeeded, so the buffer starts with the list.
    let written = unsafe { (*buffer.as_ptr().cast::<JOBOBJECT_BASIC_PROCESS_ID_LIST>()).NumberOfProcessIdsInList };
    let written = room.len().min(written as usize);
    room.iter_mut().zip(&buffer[head..head + written]).for_each(|(place, pid)| *place = *pid as i32);
    (written as i32, 0)
}

/// The file name, without its extension, of the program that is process `pid`.
fn program_name(pid: i32) -> Option<String> {
    // SAFETY: the call takes numbers alone.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid as u32) };
    if process.is_null() {
        return None;
    }
    // SAFETY: a new handle that nothing else owns.
    let process = unsafe { OwnedHandle::from_raw_handle(process) };
    let mut path = [0u16; 1024];
    let mut length = path.len() as u32;
    // SAFETY: the call writes at most the length it is given.
    done(unsafe { QueryFullProcessImageNameW(process.as_raw_handle(), 0, path.as_mut_ptr(), &mut length) }).ok()?;
    let path = PathBuf::from(OsString::from_wide(&path[..length as usize]));
    Some(path.file_stem()?.to_string_lossy().into_owned())
}

fn terminate(job: &OwnedHandle) {
    // SAFETY: the handle is open. An error leaves the job to its close.
    unsafe { TerminateJobObject(job.as_raw_handle(), 1) };
}

/// From the first call on, a library asked for by its name is taken from the system's folder alone, for the life of
/// the process: the pseudoconsole's opener asks for `conpty.dll`, which the current folder or `Path` could offer.
/// A refusal is the answer of every later call too.
pub(crate) fn restrict_library_search() -> io::Result<()> {
    static REFUSED: OnceLock<Option<i32>> = OnceLock::new();
    let refused = REFUSED.get_or_init(|| {
        let flags = LOAD_LIBRARY_SEARCH_SYSTEM32;
        #[cfg(feature = "test-support")]
        let flags = if super::TEST_LIBRARY_RULE_FAILS.get() { 0 } else { flags };
        // SAFETY: the call takes flags alone; none at all is refused.
        done(unsafe { SetDefaultDllDirectories(flags) }).err().and_then(|error| error.raw_os_error())
    });
    refused.map_or(Ok(()), |code| Err(io::Error::from_raw_os_error(code)))
}

/// A shell of this process. It is asked and ended through a handle, never by its number.
pub(crate) struct Process {
    shell: OwnedHandle,
    /// What the shell and its programs start is in it too; dropping the last reference ends all of them.
    job: Arc<OwnedHandle>,
}

impl Process {
    /// A shell that cannot be put in its job is ended: none runs without one.
    pub fn capture(pty: &tty::Pty) -> io::Result<Process> {
        let raw = pty.child_watcher().raw_handle();
        // SAFETY: the handle is the shell's and stays open while `pty` lives.
        let shell = unsafe { BorrowedHandle::borrow_raw(raw) };
        job_holding(raw)
            .and_then(|job| Ok(Process { shell: shell.try_clone_to_owned()?, job: Arc::new(job) }))
            .inspect_err(|_| {
                // SAFETY: as above.
                unsafe { TerminateProcess(raw, 1) };
            })
    }

    /// Nothing to remember: the job and the handles name processes, so no number can pass to another one.
    pub fn shell_exited(&self) {}

    /// The pseudoconsole's close, which follows, tells the attached programs; what is left after the limit is ended.
    pub fn end(&self) {
        let job = self.job.clone();
        let timer = std::thread::Builder::new().spawn(move || {
            std::thread::sleep(KILL_AFTER);
            terminate(&job);
        });
        // With no thread to be had there is no later, so the kill is now.
        if timer.is_err() {
            self.kill();
        }
    }

    pub fn pid(&self) -> u32 {
        // SAFETY: the handle is open.
        unsafe { GetProcessId(self.shell.as_raw_handle()) }
    }

    pub fn master(&self) -> &File {
        unreachable!("no host runs on Windows: Listener::bind refuses")
    }

    pub fn resize(&self, _: crate::Size) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub fn wait_exit(&self) -> i32 {
        let mut code = 0;
        // SAFETY: the handle is open.
        unsafe {
            WaitForSingleObject(self.shell.as_raw_handle(), INFINITE);
            GetExitCodeProcess(self.shell.as_raw_handle(), &mut code);
        }
        // Windows codes are unsigned; the ones above `i32::MAX` keep their bits.
        code as i32
    }

    pub fn kill(&self) {
        terminate(&self.job);
    }

    /// No process is left in the job. A job that cannot be asked counts as not gone.
    pub fn is_gone(&self) -> bool {
        // SAFETY: the structure holds only numbers.
        let mut counts: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: the handle is open and the call writes at most the size it is given.
        let asked = unsafe {
            QueryInformationJobObject(
                self.job.as_raw_handle(),
                JobObjectBasicAccountingInformation,
                std::ptr::from_mut(&mut counts).cast(),
                size_of_val(&counts) as u32,
                std::ptr::null_mut(),
            )
        };
        asked != 0 && counts.ActiveProcesses == 0
    }

    /// Windows has no group in front: every program of the job counts as one, since each ends with the terminal.
    pub fn foreground(&self) -> crate::Foreground {
        match self.running() {
            crate::Running::Idle => crate::Foreground::Shell,
            crate::Running::Front(name) => crate::Foreground::Program(name),
            crate::Running::Background(_) | crate::Running::Unknown => crate::Foreground::Unknown,
        }
    }

    pub fn folders(&self) -> Vec<PathBuf> {
        Vec::new()
    }

    pub fn running(&self) -> crate::Running {
        running_in_job(listed(|room| job_pids(&self.job, room)), self.pid() as i32, program_name)
    }
}
