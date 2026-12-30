//! Windows: a shell of this process. No host runs on this system yet.

use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::sync::{Arc, Once, OnceLock};

use alacritty_terminal::tty;
use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, HANDLE};
use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;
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

pub(crate) use socket::{Listener, Stream};

use super::KILL_AFTER;
use super::list::{listed, running_in_job};
use super::windows_console::{CloseConsole, Console};

pub(crate) fn own_uid() -> u32 {
    0
}

pub(crate) fn is_executable(path: &Path) -> bool {
    path.is_file()
}

pub(crate) fn exit_status(code: i32) -> Option<ExitStatus> {
    // `wait_exit` keeps the bits of the unsigned code.
    Some(ExitStatus::from_raw(code as u32))
}

pub(super) fn done(result: i32) -> io::Result<()> {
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

/// A process started with a process group of its own, as a restarted window is, ignores Ctrl+C, and its children
/// inherit that: no program of a terminal would stop at Ctrl+C.
pub(crate) fn heed_ctrl_c() {
    static ASKED: Once = Once::new();
    ASKED.call_once(|| {
        // SAFETY: without a handler the call only says whether this process ignores Ctrl+C.
        if let Err(error) = done(unsafe { SetConsoleCtrlHandler(None, 0) }) {
            eprintln!("simple-ide: Ctrl+C may not stop programs in terminals: {error}");
        }
    });
}

/// A shell of this process. It is asked and ended through a handle, never by its number.
pub(crate) struct Process {
    shell: OwnedHandle,
    /// What the shell and its programs start is in it too; dropping the last reference ends all of them.
    job: Arc<OwnedHandle>,
    /// The pseudoconsole of a host's shell; a window's own is its event loop's.
    console: Option<Arc<Console>>,
}

impl Process {
    /// A shell that cannot be put in its job is ended: none runs without one.
    pub fn capture(pty: &tty::Pty) -> io::Result<Process> {
        let raw = pty.child_watcher().raw_handle();
        // SAFETY: the handle is the shell's and stays open while `pty` lives.
        let shell = unsafe { BorrowedHandle::borrow_raw(raw) };
        job_holding(raw)
            .and_then(|job| Ok(Process { shell: shell.try_clone_to_owned()?, job: Arc::new(job), console: None }))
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
        if let Some(console) = self.console.clone() {
            // An older Windows closes only once the output is read, so no caller waits for it. With no thread, the
            // kill is what ends the shell.
            let _ = std::thread::Builder::new().spawn(move || console.close());
        }
    }

    pub fn pid(&self) -> u32 {
        // SAFETY: the handle is open.
        unsafe { GetProcessId(self.shell.as_raw_handle()) }
    }

    /// Takes over a host's terminal so that threads can block on it (`master`); dropping what it gives back closes
    /// the pseudoconsole.
    pub fn make_blocking(&mut self, pty: tty::Pty) -> io::Result<CloseConsole> {
        let console = Arc::new(Console::new(pty)?);
        self.console = Some(console.clone());
        Ok(CloseConsole(console))
    }

    pub fn master(&self) -> &Console {
        self.console.as_deref().expect("a host's shell is made blocking before it is used")
    }

    pub fn resize(&self, size: crate::Size) -> io::Result<()> {
        self.master().resize(size.window_size())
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

/// Windows: the host's transport, a Unix socket of the system. A stream and a listener are `std`'s TCP types around
/// such a socket, which read, write and watch it; what they cannot do with it is called here.
pub mod socket {
    use std::io::{self, Read, Write};
    use std::net::{Shutdown, TcpListener, TcpStream};
    use std::os::windows::io::{
        AsRawSocket, AsSocket, BorrowedSocket, FromRawSocket, OwnedHandle, OwnedSocket, RawSocket,
    };
    use std::path::Path;
    use std::sync::{Arc, OnceLock};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;

    use windows_sys::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation};
    use windows_sys::Win32::Networking::WinSock::{
        AF_UNIX, INVALID_SOCKET, POLLERR, POLLHUP, POLLNVAL, POLLRDNORM, SOCK_STREAM, SOCKADDR, SOCKADDR_UN, SOMAXCONN,
        WSA_FLAG_NO_HANDLE_INHERIT, WSA_FLAG_OVERLAPPED, WSADATA, WSAIoctl, WSAPOLLFD, WSAPoll, WSASocketW, WSAStartup,
        accept, bind, connect, listen,
    };
    use windows_sys::Win32::System::IO::CancelIoEx;

    /// `_WSAIOR(IOC_VENDOR, 256)`, which the bindings lack.
    const SIO_AF_UNIX_GETPEERPID: u32 = 0x5800_0100;

    pub(super) fn done(result: i32) -> io::Result<()> {
        if result == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
    }

    fn owned(socket: usize) -> io::Result<OwnedSocket> {
        if socket == INVALID_SOCKET {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a new socket that nothing else owns.
        Ok(unsafe { OwnedSocket::from_raw_socket(socket as RawSocket) })
    }

    /// A socket that no started program inherits from the moment it exists.
    fn unix_socket() -> io::Result<OwnedSocket> {
        static STARTED: OnceLock<()> = OnceLock::new();
        STARTED.get_or_init(|| {
            // SAFETY: the call writes into the structure it is given. A failure shows at the first socket.
            unsafe { WSAStartup(0x0202, &mut std::mem::zeroed::<WSADATA>()) };
        });
        let flags = WSA_FLAG_OVERLAPPED | WSA_FLAG_NO_HANDLE_INHERIT;
        // SAFETY: no protocol information is given.
        owned(unsafe { WSASocketW(AF_UNIX.into(), SOCK_STREAM, 0, std::ptr::null(), 0, flags) })
    }

    fn address(path: &Path) -> io::Result<SOCKADDR_UN> {
        // SAFETY: a structure of numbers; zeros end the path.
        let mut address: SOCKADDR_UN = unsafe { std::mem::zeroed() };
        address.sun_family = AF_UNIX;
        let bytes = path.to_str().map(str::as_bytes).filter(|bytes| bytes.len() < address.sun_path.len());
        let bytes = bytes.ok_or(io::ErrorKind::InvalidInput)?;
        address.sun_path.iter_mut().zip(bytes).for_each(|(place, byte)| *place = *byte as _);
        Ok(address)
    }

    /// `bind` or `connect` of `socket` with the address of `path`.
    fn at_path(
        socket: &OwnedSocket,
        path: &Path,
        call: unsafe extern "system" fn(usize, *const SOCKADDR, i32) -> i32,
    ) -> io::Result<()> {
        let address = address(path)?;
        // SAFETY: the socket is open and the address is of the size given.
        done(unsafe {
            call(socket.as_raw_socket() as usize, std::ptr::from_ref(&address).cast(), size_of_val(&address) as i32)
        })
    }

    /// Waits `timeout` milliseconds, -1 for ever, for bytes, a client or the end on any of `sockets`; what each has.
    fn poll<const N: usize>(sockets: [RawSocket; N], timeout: i32) -> io::Result<[i16; N]> {
        let mut asked = sockets.map(|fd| WSAPOLLFD { fd: fd as usize, events: POLLRDNORM, revents: 0 });
        // SAFETY: the call writes into the entries it is given.
        if unsafe { WSAPoll(asked.as_mut_ptr(), N as u32, timeout) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(asked.map(|socket| socket.revents))
    }

    /// The process on the other end of `socket`.
    fn peer_pid(socket: &impl AsRawSocket) -> io::Result<u32> {
        let mut pid = 0u32;
        let mut length = 0;
        // SAFETY: the call writes at most the size it is given.
        let asked = unsafe {
            WSAIoctl(
                socket.as_raw_socket() as usize,
                SIO_AF_UNIX_GETPEERPID,
                std::ptr::null(),
                0,
                std::ptr::from_mut(&mut pid).cast(),
                size_of_val(&pid) as u32,
                &mut length,
                std::ptr::null_mut(),
                None,
            )
        };
        crate::os::windows_access::done(i32::from(asked == 0))?;
        Ok(pid)
    }

    pub struct Listener(TcpListener);

    impl Listener {
        pub fn bind(path: &Path) -> io::Result<Listener> {
            let socket = unix_socket()?;
            at_path(&socket, path, bind)?;
            let fit = crate::os::windows_access::give_socket_to_user(path)
                .and_then(|()| crate::os::windows_access::check_socket_file(path));
            if let Err(error) = fit {
                // A name left behind leads to a socket that never listened.
                let _ = std::fs::remove_file(path);
                return Err(error);
            }
            // SAFETY: the socket is open.
            done(unsafe { listen(socket.as_raw_socket() as usize, SOMAXCONN as i32) })?;
            Ok(Listener(socket.into()))
        }

        /// Called with `inheritance_lock` held: the flag of the accepted socket is cleared in a second call.
        pub fn accept(&self) -> io::Result<Stream> {
            // `TcpListener::accept` refuses an address that is no internet one.
            // SAFETY: the listener is open; no address is asked for.
            let socket = owned(unsafe {
                accept(self.0.as_raw_socket() as usize, std::ptr::null_mut(), std::ptr::null_mut())
            })?;
            // SAFETY: the socket is open.
            if unsafe { SetHandleInformation(socket.as_raw_socket() as HANDLE, HANDLE_FLAG_INHERIT, 0) } == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Stream::made(socket))
        }

        /// Whether a client waits; `false` once the other end of `stop` is closed.
        pub fn wait_for_client(&self, stop: &Stream) -> io::Result<bool> {
            let [_, stopped] = poll([self.0.as_raw_socket(), stop.socket.as_raw_socket()], -1)?;
            Ok(stopped == 0)
        }

        pub fn try_clone(&self) -> io::Result<Listener> {
            self.0.try_clone().map(Listener)
        }

        pub fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
            self.0.set_nonblocking(nonblocking)
        }
    }

    pub struct Stream {
        socket: TcpStream,
        /// The other end's process, opened when the connection was made; none if that failed.
        peer: Option<Arc<(u32, OwnedHandle)>>,
    }

    impl Stream {
        pub fn connect(path: &Path) -> io::Result<Stream> {
            let socket = unix_socket()?;
            at_path(&socket, path, connect)?;
            Ok(Stream::made(socket))
        }

        fn made(socket: OwnedSocket) -> Stream {
            let peer = peer_pid(&socket).and_then(|pid| Ok(Arc::new((pid, crate::os::windows_access::open_peer(pid)?))));
            Stream { socket: socket.into(), peer: peer.ok() }
        }

        /// The process on the other end, once it has proved to be one that may be there.
        pub(crate) fn checked_peer(&self) -> io::Result<u32> {
            let unopened = || io::Error::other("the other end's process could not be opened");
            let (pid, process) = &**self.peer.as_ref().ok_or_else(unopened)?;
            crate::os::windows_access::check_peer(process)?;
            Ok(*pid)
        }

        /// Two ends of a listener in `folder`, which should admit this user alone; the name is gone on return.
        pub fn pair_in(folder: &Path) -> io::Result<(Stream, Stream)> {
            Stream::pair_in_after(folder, |_| {})
        }

        /// `between` runs while the listener's name can be connected to and before this process does so.
        pub fn pair_in_after(folder: &Path, between: impl FnOnce(&Path)) -> io::Result<(Stream, Stream)> {
            static PAIRS: AtomicU64 = AtomicU64::new(0);
            let name = format!("pair-{}-{}", std::process::id(), PAIRS.fetch_add(1, Ordering::Relaxed));
            let path = folder.join(name);
            let listener = Listener::bind(&path)?;
            let paired = (|| {
                between(&path);
                let client = Stream::connect(&path)?;
                let _no_shell_starts = crate::os::inheritance_lock();
                let accepted = listener.accept()?;
                // Another process may have connected before this one did.
                if peer_pid(&accepted.socket)? != std::process::id() {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
                Ok((client, accepted))
            })();
            // A name left behind leads to a closed listener.
            let _ = std::fs::remove_file(&path);
            paired
        }

        pub fn try_clone(&self) -> io::Result<Stream> {
            self.socket.try_clone().map(|socket| Stream { socket, peer: self.peer.clone() })
        }

        pub fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
            self.socket.set_nonblocking(nonblocking)
        }

        pub fn set_read_timeout(&self, limit: Option<Duration>) -> io::Result<()> {
            self.socket.set_read_timeout(limit)
        }

        pub fn set_write_timeout(&self, limit: Option<Duration>) -> io::Result<()> {
            self.socket.set_write_timeout(limit)
        }

        /// A shutdown alone leaves a blocked read of this system waiting, so what is pending is cancelled after it: a
        /// read that starts later fails by the shutdown. A half-close of the sending side cancels nothing.
        pub fn shutdown(&self, how: Shutdown) -> io::Result<()> {
            let shut = self.socket.shutdown(how);
            if how != Shutdown::Write {
                // SAFETY: the socket is open. An error says that nothing was pending.
                unsafe { CancelIoEx(self.socket.as_raw_socket() as HANDLE, std::ptr::null()) };
            }
            shut
        }

        /// The peer has shut its sending side or closed; a look that fails counts as that too.
        pub fn peer_closed(&self) -> bool {
            let ended = POLLHUP | POLLERR | POLLNVAL;
            poll([self.socket.as_raw_socket()], 0).map_or(true, |[seen]| seen & ended != 0)
        }
    }

    impl AsRawSocket for Stream {
        fn as_raw_socket(&self) -> RawSocket {
            self.socket.as_raw_socket()
        }
    }

    // `Poller::modify_with_mode` and `delete` take `AsSource`, which is `AsSocket` on Windows.
    impl AsSocket for Stream {
        fn as_socket(&self) -> BorrowedSocket<'_> {
            self.socket.as_socket()
        }
    }

    impl Read for &Stream {
        fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
            (&self.socket).read(bytes)
        }
    }

    impl Write for &Stream {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            (&self.socket).write(bytes)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Read for Stream {
        fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
            self.socket.read(bytes)
        }
    }

    impl Write for Stream {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.socket.write(bytes)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
}
