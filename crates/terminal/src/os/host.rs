//! What the host and its link need of the system: a folder a host may listen in, who is on the other end
//! of a socket, the socket files, paths as bytes, and the signals that end a host.

use std::io;
use std::path::{Path, PathBuf};

use super::{Listener, Stream};
use crate::values::{HelperProblem, ShellPath};

/// The keys a user expects in a terminal differ there.
pub const MACOS: bool = cfg!(target_os = "macos");

/// Why a folder is not one a host may listen in.
pub(crate) enum RuntimeFault {
    Unfit(String),
    /// This system has no terminal host.
    Unsupported,
}

/// The longest path of a Unix socket on Linux; `sun_path` holds it and its closing zero.
const SOCKET_PATH_LIMIT: usize = 107;
/// The longest name `host::run` gives a socket: the largest process id, and more hosts than a process starts.
const LONGEST_SOCKET_NAME: &str = "terminal-host-4294967295-999";

/// The host needs the peer's user (`peer`), which Linux alone names here.
pub fn shell_path() -> ShellPath {
    if cfg!(target_os = "linux") {
        ShellPath::Host
    } else if cfg!(unix) {
        ShellPath::Direct
    } else {
        ShellPath::None
    }
}

/// Closes what the host inherited beside its standard streams, or every shell would inherit it too: a program that
/// starts the window can leave files, pipes and sockets open. What cannot be listed or closed stays: a shell with a
/// descriptor too many is better than none. Windows gives a program only the handles meant for it.
///
/// # Safety
/// Call only at the start of the program, before another thread or an owner of a descriptor exists.
pub unsafe fn close_inherited_descriptors() {
    #[cfg(unix)]
    for fd in inherited_descriptors() {
        // SAFETY: nothing of this program owns it yet, says the caller.
        unsafe { rustix::io::close(fd) };
    }
}

/// The form of `close_inherited_descriptors` for a process that has threads and may need one of them itself
/// (`WAYLAND_SOCKET`): they stay open here and close in whatever it starts from now on.
#[cfg(unix)]
pub(crate) fn keep_inherited_descriptors_from_children() {
    for fd in inherited_descriptors() {
        // SAFETY: only its flag is set; a number closed meanwhile is answered with an error.
        let fd = unsafe { rustix::fd::BorrowedFd::borrow_raw(fd) };
        let _ = rustix::io::fcntl_setfd(fd, rustix::io::FdFlags::CLOEXEC);
    }
}

#[cfg(unix)]
fn inherited_descriptors() -> Vec<i32> {
    use rustix::fd::AsRawFd;
    use rustix::fs::{Dir, Mode, OFlags, open};

    // Linux and macOS both list a program's own descriptors here.
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
    let Ok(mut listing) = open("/dev/fd", flags, Mode::empty()).and_then(Dir::new) else { return Vec::new() };
    let Ok(own) = listing.fd().map(|fd| fd.as_raw_fd()) else { return Vec::new() };
    // Collected before the caller acts: closing changes the listing.
    let names = listing.by_ref().filter_map(|entry| entry.ok()?.file_name().to_str().ok()?.parse::<i32>().ok());
    names.filter(|fd| *fd > 2 && *fd != own).collect()
}

pub(crate) fn helper_problem(path: &Path) -> Option<HelperProblem> {
    let Ok(meta) = std::fs::metadata(path) else {
        return Some(HelperProblem::Missing);
    };
    if !meta.is_file() {
        return Some(HelperProblem::NotAFile);
    }
    (!super::is_executable(path)).then_some(HelperProblem::NotExecutable)
}

pub(crate) fn socket_fits(folder: &Path) -> bool {
    folder.join(LONGEST_SOCKET_NAME).as_os_str().len() <= SOCKET_PATH_LIMIT
}

/// The host listens only in a folder of its own user that nobody else can enter; it creates and corrects
/// nothing.
pub(crate) fn check_runtime(folder: &Path) -> Result<(), RuntimeFault> {
    // Where no peer's user can be named, a host would refuse every client: it does not listen.
    if shell_path() != ShellPath::Host {
        return Err(RuntimeFault::Unsupported);
    }
    check_folder(folder)
}

#[cfg(unix)]
fn check_folder(folder: &Path) -> Result<(), RuntimeFault> {
    use std::os::unix::fs::MetadataExt;
    let refused = |reason: &str| Err(RuntimeFault::Unfit(format!("{} {reason}", folder.display())));
    if !folder.is_absolute() {
        return refused("is not an absolute path");
    }
    // Not followed: whoever owns a link can point it elsewhere.
    let meta = match std::fs::symlink_metadata(folder) {
        Ok(meta) => meta,
        Err(error) => return refused(&format!("cannot be read: {error}")),
    };
    if !meta.is_dir() {
        return refused("is not a folder");
    }
    if meta.uid() != super::own_uid() {
        return refused("belongs to another user");
    }
    if meta.mode() & 0o077 != 0 {
        return refused("can be entered by others");
    }
    if meta.mode() & 0o300 != 0o300 {
        return refused("cannot be written");
    }
    if !socket_fits(folder) {
        return refused("has too long a path for a socket");
    }
    Ok(())
}

#[cfg(not(unix))]
fn check_folder(_: &Path) -> Result<(), RuntimeFault> {
    Err(RuntimeFault::Unsupported)
}

/// The user and process on the other end of `stream`, as the kernel names them. macOS's `getpeereid` is not
/// used yet, so there every peer is refused.
#[cfg(target_os = "linux")]
pub(crate) fn peer(stream: &Stream) -> io::Result<(u32, u32)> {
    let credentials = rustix::net::sockopt::socket_peercred(stream)?;
    Ok((credentials.uid.as_raw(), credentials.pid.as_raw_nonzero().get() as u32))
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn peer(_: &Stream) -> io::Result<(u32, u32)> {
    Err(io::ErrorKind::Unsupported.into())
}

/// The peer has shut its sending side or closed the connection, whatever it sent before that.
#[cfg(target_os = "linux")]
pub(crate) fn peer_closed(stream: &Stream) -> bool {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    let mut asked = [PollFd::new(stream, PollFlags::RDHUP)];
    let at_once = Timespec { tv_sec: 0, tv_nsec: 0 };
    let ended = PollFlags::RDHUP | PollFlags::HUP | PollFlags::ERR;
    poll(&mut asked, Some(&at_once)).is_ok() && asked[0].revents().intersects(ended)
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn peer_closed(_: &Stream) -> bool {
    true
}

/// Which file `path` itself names (device and inode), a link not followed; none if nothing is there.
#[cfg(unix)]
pub(crate) fn file_identity(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(path).ok().map(|meta| (meta.dev(), meta.ino()))
}

#[cfg(not(unix))]
pub(crate) fn file_identity(_: &Path) -> Option<(u64, u64)> {
    None
}

/// Whether `path` itself, a link not followed, is a socket of this user.
#[cfg(unix)]
pub(crate) fn is_own_socket(path: &Path) -> bool {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_socket() && meta.uid() == super::own_uid())
}

#[cfg(not(unix))]
pub(crate) fn is_own_socket(_: &Path) -> bool {
    false
}

/// Ends the listening, so that a thread blocked in `accept` returns (Linux answers it with an error).
#[cfg(unix)]
pub(crate) fn stop_listening(listener: &Listener) {
    // An error means it does not listen.
    let _ = rustix::net::shutdown(listener, rustix::net::Shutdown::Both);
}

#[cfg(not(unix))]
pub(crate) fn stop_listening(listener: &Listener) {
    match *listener {}
}

/// A connection is read and written through a shared reference; here none exists.
#[cfg(not(unix))]
impl io::Read for &Stream {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        match **self {}
    }
}

#[cfg(not(unix))]
impl io::Write for &Stream {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        match **self {}
    }

    fn flush(&mut self) -> io::Result<()> {
        match **self {}
    }
}

/// A path as the protocol carries it: the bytes the system gives it.
#[cfg(unix)]
pub(crate) fn path_bytes(path: &Path) -> Vec<u8> {
    std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str()).to_vec()
}

#[cfg(not(unix))]
pub(crate) fn path_bytes(path: &Path) -> Vec<u8> {
    path.to_string_lossy().into_owned().into_bytes()
}

#[cfg(unix)]
pub(crate) fn path_from_bytes(bytes: Vec<u8>) -> PathBuf {
    <std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(bytes).into()
}

#[cfg(not(unix))]
pub(crate) fn path_from_bytes(bytes: Vec<u8>) -> PathBuf {
    String::from_utf8_lossy(&bytes).into_owned().into()
}

/// Calls `stop` on SIGTERM and SIGHUP, from a thread of ours: a signal handler may not take a lock. Nothing is
/// blocked by a mask, which the shells would inherit and so never hang up.
#[cfg(unix)]
pub(crate) fn on_stop_signals(stop: impl Fn() + Send + 'static) -> io::Result<()> {
    use signal_hook::consts::{SIGHUP, SIGTERM};
    let mut signals = signal_hook::iterator::Signals::new([SIGTERM, SIGHUP])?;
    std::thread::spawn(move || signals.forever().for_each(|_| stop()));
    Ok(())
}

#[cfg(not(unix))]
pub(crate) fn on_stop_signals(_: impl Fn() + Send + 'static) -> io::Result<()> {
    Ok(())
}
