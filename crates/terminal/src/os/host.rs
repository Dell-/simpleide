//! What the host and its link need of the system: a folder a host may listen in, who is on the other end
//! of a socket, the socket files, paths as bytes, and the signals that end a host.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[cfg(unix)]
use rustix::{io::Errno, process::Pid};
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::{Listener, Stream};
use crate::values::{FolderFault, HelperProblem, WindowRights};

/// The keys a user expects in a terminal differ there.
pub const MACOS: bool = cfg!(target_os = "macos");

/// Why a folder is not one a host may listen in.
pub(crate) enum RuntimeFault {
    Unfit(String),
    /// This system has no terminal host.
    Unsupported,
}

/// The longest path of a Unix socket; `sun_path` holds it and its closing zero.
const SOCKET_PATH_LIMIT: usize = if cfg!(target_os = "macos") { 103 } else { 107 };
/// The longest name `host::run` gives a socket: the largest process id, and more hosts than a process starts.
const LONGEST_SOCKET_NAME: &str = "terminal-host-4294967295-999";

/// Whether a shell can be started here at all, as the window's own child at least.
pub fn starts_shells() -> bool {
    cfg!(any(unix, windows))
}

/// Whether this system has a terminal host: it needs to know the user and process of a peer (`peer`).
pub fn on_this_system() -> bool {
    cfg!(any(target_os = "linux", target_os = "macos"))
}

/// The rights this process runs with, as far as a host is concerned. Only Windows has a window that may not have one.
pub fn window_rights() -> WindowRights {
    #[cfg(windows)]
    return super::windows_access::window_rights();
    #[cfg(not(windows))]
    WindowRights::Ordinary
}

/// What the launch can say of the runtime folder before a host is tried. On Unix its maker has already refused or
/// repaired what is wrong; on Windows the maker leaves what is there as it is.
pub fn folder_fault(folder: &Path) -> Option<FolderFault> {
    #[cfg(windows)]
    return super::windows_access::folder_fault(folder);
    #[cfg(not(windows))]
    {
        let _ = folder;
        None
    }
}

/// Closes what the host inherited beside its standard streams, or every shell would inherit it too: a program that
/// starts the window can leave files, pipes and sockets open. What cannot be listed or closed stays: a shell with a
/// descriptor too many is better than none. On Windows it closes nothing: the helper is started with no handle of the
/// window's.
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

#[cfg(not(unix))]
pub(crate) fn keep_inherited_descriptors_from_children() {}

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
    // The tests run the host on Windows before the app offers one there.
    check_runtime_on(on_this_system() || cfg!(all(windows, feature = "test-support")), folder)
}

fn check_runtime_on(has_host: bool, folder: &Path) -> Result<(), RuntimeFault> {
    // Where no peer's user can be named, a host would refuse every client: it does not listen.
    if !has_host {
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

#[cfg(windows)]
fn check_folder(folder: &Path) -> Result<(), RuntimeFault> {
    super::windows_access::check_folder(folder).map_err(RuntimeFault::Unfit)
}

/// The user and process on the other end of `stream`, as the kernel names them.
#[cfg(target_os = "linux")]
pub(crate) fn peer(stream: &Stream) -> io::Result<(u32, u32)> {
    let credentials = rustix::net::sockopt::socket_peercred(stream)?;
    Ok((credentials.uid.as_raw(), credentials.pid.as_raw_nonzero().get() as u32))
}

#[cfg(target_os = "macos")]
pub(crate) fn peer(stream: &Stream) -> io::Result<(u32, u32)> {
    super::mac::peer(stream)
}

/// Windows names no user by a number: `own_uid` stands for this process's user, once the peer has proved to be it.
#[cfg(windows)]
pub(crate) fn peer(stream: &Stream) -> io::Result<(u32, u32)> {
    let pid = stream.checked_peer()?;
    Ok((super::own_uid(), pid))
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub(crate) fn peer(_: &Stream) -> io::Result<(u32, u32)> {
    Err(io::ErrorKind::Unsupported.into())
}

/// One answer of macOS's `getsockopt` on a Unix socket: how the call went, the length it wrote and the value.
#[cfg(any(target_os = "macos", test))]
pub(super) struct Answer<T> {
    pub(super) call: io::Result<()>,
    pub(super) length: usize,
    pub(super) value: T,
}

/// `xucred.cr_version` of the one layout there is.
#[cfg(any(target_os = "macos", test))]
const CREDENTIALS_VERSION: u32 = 0;

/// The user and process of a peer from macOS's two answers: `credentials` holds `cr_version` and `cr_uid` of a
/// structure of `size` bytes. Any doubt about either answer means no peer.
#[cfg(any(target_os = "macos", test))]
pub(super) fn named_peer(
    credentials: Answer<(u32, u32)>,
    size: usize,
    process: Answer<i32>,
) -> io::Result<(u32, u32)> {
    credentials.call?;
    process.call?;
    let (version, uid) = credentials.value;
    let whole = credentials.length == size && process.length == size_of::<i32>();
    match u32::try_from(process.value) {
        Ok(pid) if whole && version == CREDENTIALS_VERSION && pid > 0 => Ok((uid, pid)),
        _ => Err(io::ErrorKind::InvalidData.into()),
    }
}

/// The numbers alacritty's loop knows a terminal by. Those of `tty/unix.rs` are private, so they are copied and a test
/// pins them against a real `Pty`.
#[cfg(unix)]
pub(crate) const READ_WRITE_TOKEN: usize = 0;
#[cfg(unix)]
pub(crate) const CHILD_EVENT_TOKEN: usize = 1;
#[cfg(windows)]
pub(crate) use alacritty_terminal::tty::{
    PTY_CHILD_EVENT_TOKEN as CHILD_EVENT_TOKEN, PTY_READ_WRITE_TOKEN as READ_WRITE_TOKEN,
};

/// Two connected ends for this process alone. Windows makes them over a name, which stands in `runtime` for a moment.
#[cfg(unix)]
pub(crate) fn pair_in(_runtime: &Path) -> io::Result<(Stream, Stream)> {
    Stream::pair()
}

#[cfg(windows)]
pub(crate) fn pair_in(runtime: &Path) -> io::Result<(Stream, Stream)> {
    Stream::pair_in(runtime)
}

static INHERITANCE: Mutex<()> = Mutex::new(());

/// Held while a connection is accepted and while a shell starts. macOS cannot make a socket that no child inherits
/// in one call, so a shell started between the two calls would hold another terminal's connection.
pub(crate) fn inheritance_lock() -> MutexGuard<'static, ()> {
    INHERITANCE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The peer has shut its sending side or closed the connection, whatever it sent before that; a look that fails
/// counts as that too. Linux says so with `RDHUP`; macOS has none and answers `HUP` from the shutdown on.
#[cfg(unix)]
pub(crate) fn peer_closed(stream: &Stream) -> bool {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    #[cfg(target_os = "linux")]
    let shut = PollFlags::RDHUP;
    #[cfg(not(target_os = "linux"))]
    let shut = PollFlags::empty();
    let mut asked = [PollFd::new(stream, PollFlags::IN | shut)];
    let at_once = Timespec { tv_sec: 0, tv_nsec: 0 };
    let ended = shut | PollFlags::HUP | PollFlags::ERR | PollFlags::NVAL;
    poll(&mut asked, Some(&at_once)).is_err() || asked[0].revents().intersects(ended)
}

#[cfg(windows)]
pub(crate) fn peer_closed(stream: &Stream) -> bool {
    stream.peer_closed()
}

pub(crate) fn set_read_limit(stream: &Stream, limit: Option<Duration>) -> io::Result<()> {
    done_on_a_closed_socket(stream.set_read_timeout(limit))
}

pub(crate) fn set_write_limit(stream: &Stream, limit: Option<Duration>) -> io::Result<()> {
    done_on_a_closed_socket(stream.set_write_timeout(limit))
}

/// macOS answers `EINVAL` to a limit on a socket whose peer has closed, though its last bytes can still be read;
/// such a socket never blocks. Only the system's number: std's own refusal of a limit of zero has none.
#[cfg(target_os = "macos")]
fn done_on_a_closed_socket(set: io::Result<()>) -> io::Result<()> {
    let refused = Some(rustix::io::Errno::INVAL.raw_os_error());
    set.or_else(|error| if error.raw_os_error() == refused { Ok(()) } else { Err(error) })
}

#[cfg(not(target_os = "macos"))]
fn done_on_a_closed_socket(set: io::Result<()>) -> io::Result<()> {
    set
}

/// Which file `path` itself names (device and inode), a link not followed; none if nothing is there.
#[cfg(unix)]
pub(crate) fn file_identity(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(path).ok().map(|meta| (meta.dev(), meta.ino()))
}

#[cfg(windows)]
pub(crate) fn file_identity(path: &Path) -> Option<(u64, u64)> {
    super::windows_access::file_identity(path)
}

/// Whether `path` itself, a link not followed, is a socket of this user.
#[cfg(unix)]
pub(crate) fn is_own_socket(path: &Path) -> bool {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_socket() && meta.uid() == super::own_uid())
}

#[cfg(windows)]
pub(crate) fn is_own_socket(path: &Path) -> bool {
    super::windows_access::is_own_socket(path)
}

/// The next connection of `listener`, which does not block; `None` once the other end of `stop` is closed. One wait
/// over both, as a shutdown of the listener wakes an `accept` on Linux only.
#[cfg(unix)]
pub(crate) fn accept_until(listener: &Listener, stop: &Stream) -> io::Result<Option<Stream>> {
    use rustix::event::{PollFd, PollFlags, poll};
    let mut asked = [PollFd::new(listener, PollFlags::IN), PollFd::new(stop, PollFlags::IN)];
    poll(&mut asked, None)?;
    if !asked[1].revents().is_empty() {
        return Ok(None);
    }
    // Not over the wait above: the listener does not block, so nothing here waits for a client.
    let _no_shell_starts = inheritance_lock();
    let (stream, _) = listener.accept()?;
    // macOS hands the listener's flag on.
    stream.set_nonblocking(false)?;
    Ok(Some(stream))
}

#[cfg(windows)]
pub(crate) fn accept_until(listener: &Listener, stop: &Stream) -> io::Result<Option<Stream>> {
    if !listener.wait_for_client(stop)? {
        return Ok(None);
    }
    let _no_shell_starts = inheritance_lock();
    let stream = listener.accept()?;
    stream.set_nonblocking(false)?;
    Ok(Some(stream))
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

/// Whether the process `pid` is this one or is gone. Of the answers to `look`, only `ESRCH` says "gone".
#[cfg(unix)]
pub(crate) fn self_or_gone(pid: u32, look: impl FnOnce(Pid) -> Result<(), Errno>) -> bool {
    let named = i32::try_from(pid).ok().and_then(Pid::from_raw);
    pid == std::process::id() || named.is_some_and(|named| look(named) == Err(Errno::SRCH))
}

#[cfg(unix)]
pub(crate) fn is_self_or_gone(pid: u32) -> bool {
    self_or_gone(pid, rustix::process::test_kill_process)
}

#[cfg(windows)]
pub(crate) fn is_self_or_gone(pid: u32) -> bool {
    pid == std::process::id() || super::windows_access::is_gone(pid)
}

/// The open files that a host with every shell and connection it takes stays within.
#[cfg(unix)]
const OPEN_FILES: u64 = 1024;

/// The soft limit to set for `OPEN_FILES`; none when the limits, `None` for no limit, need or allow no change.
#[cfg(unix)]
fn raised_limit(soft: Option<u64>, hard: Option<u64>) -> Option<u64> {
    let wanted = hard.map_or(OPEN_FILES, |hard| hard.min(OPEN_FILES));
    soft.is_some_and(|soft| soft < wanted).then_some(wanted)
}

/// Lets this process hold as many open files as a full host needs: macOS allows 256 at first. The shells inherit it.
#[cfg(unix)]
pub(crate) fn raise_open_files() {
    use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
    let limit = getrlimit(Resource::Nofile);
    if let Some(current) = raised_limit(limit.current, limit.maximum) {
        // Refused, the host serves fewer terminals.
        let _ = setrlimit(Resource::Nofile, Rlimit { current: Some(current), maximum: limit.maximum });
    }
}

#[cfg(not(unix))]
pub(crate) fn raise_open_files() {}

/// Calls `stop` on SIGTERM and SIGHUP, from a thread of ours: a signal handler may not take a lock. Nothing is
/// blocked by a mask, which the shells would inherit and so never hang up. With `hard_end` that thread then ends the
/// process by `_exit`, which waits for no lock that a stuck host may hold.
#[cfg(unix)]
pub(crate) fn on_stop_signals(stop: impl Fn() + Send + 'static, hard_end: Option<Duration>) -> io::Result<()> {
    use signal_hook::consts::{SIGHUP, SIGTERM};
    let mut signals = signal_hook::iterator::Signals::new([SIGTERM, SIGHUP])?;
    std::thread::spawn(move || {
        for _ in signals.forever() {
            stop();
            if let Some(limit) = hard_end {
                std::thread::sleep(limit);
                signal_hook::low_level::exit(1);
            }
        }
    });
    Ok(())
}

#[cfg(not(unix))]
pub(crate) fn on_stop_signals(_: impl Fn() + Send + 'static, _: Option<Duration>) -> io::Result<()> {
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use std::io::Write;
    use std::net::Shutdown;
    use std::sync::mpsc::channel;
    use std::time::Instant;

    use rustix::fs::{OFlags, fcntl_getfl};

    use super::*;

    const LIMIT: Duration = Duration::from_secs(10);

    // Bug: a stop that reaches the wait for a connection only through a shutdown of the listener, which wakes
    // nobody on macOS; or a connection that keeps the listener's "do not block", as macOS hands it on.
    #[test]
    fn a_wait_for_a_connection_gives_a_blocking_one_and_ends_when_the_stop_closes() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("socket");
        let listener = Listener::bind(&path).unwrap();
        listener.set_nonblocking(true).unwrap();
        let (stopped, stop) = Stream::pair().unwrap();
        let _client = Stream::connect(&path).unwrap();
        let accepted = accept_until(&listener, &stopped).unwrap().expect("a waiting client");
        assert!(!fcntl_getfl(&accepted).unwrap().contains(OFlags::NONBLOCK));
        let (tell, told) = channel();
        std::thread::spawn(move || tell.send(accept_until(&listener, &stopped).map(|next| next.is_none())));
        assert!(told.recv_timeout(Duration::from_millis(200)).is_err(), "nothing to answer yet");
        drop(stop);
        assert!(told.recv_timeout(LIMIT).expect("the wait ends").unwrap());
    }

    // Bug: a shell that starts between a connection's accept and its mark "not for children" inherits it; or a wait
    // for a client that holds up every start of a shell.
    #[test]
    fn a_connection_is_accepted_only_while_no_shell_starts_and_the_wait_for_one_holds_no_start_up() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("socket");
        let listener = Listener::bind(&path).unwrap();
        listener.set_nonblocking(true).unwrap();
        let (stopped, _stop) = Stream::pair().unwrap();
        let (tell, told) = channel();
        std::thread::spawn(move || tell.send(accept_until(&listener, &stopped).map(|next| next.is_some())));
        assert!(told.recv_timeout(Duration::from_millis(200)).is_err(), "nothing to answer yet");
        let asked = Instant::now();
        let starting = loop {
            if let Ok(held) = INHERITANCE.try_lock() {
                break held;
            }
            assert!(asked.elapsed() < LIMIT, "held during the wait for a client");
            std::thread::sleep(Duration::from_millis(2));
        };
        let _client = Stream::connect(&path).unwrap();
        assert!(told.recv_timeout(Duration::from_millis(200)).is_err(), "accepted while a shell starts");
        drop(starting);
        assert!(told.recv_timeout(LIMIT).expect("accepted once the shell has started").unwrap());
    }

    // Bug: a host or a link that cannot name its own user and process, and so refuses every peer.
    #[test]
    fn a_peer_is_this_user_and_process_before_and_after_the_accept() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("socket");
        let listener = Listener::bind(&path).unwrap();
        let own = (crate::os::own_uid(), std::process::id());
        let client = Stream::connect(&path).unwrap();
        assert_eq!(peer(&client).unwrap(), own);
        let (accepted, _) = listener.accept().unwrap();
        assert_eq!(peer(&client).unwrap(), own);
        assert_eq!(peer(&accepted).unwrap(), own);
    }

    // Bug: a stranger taken for this user: an answer that failed or was not written, zeros that read as "the one
    // version, root", or a process no system has.
    #[test]
    fn a_peer_is_named_from_two_whole_answers_of_macos_alone() {
        const SIZE: usize = 76;
        let answer = |version, uid| Answer { call: Ok(()), length: SIZE, value: (version, uid) };
        let process = |value| Answer { call: Ok(()), length: 4, value };
        let failed = || Err(io::Error::from(io::ErrorKind::NotConnected));
        assert_eq!(named_peer(answer(0, 501), SIZE, process(42)).unwrap(), (501, 42));
        assert_eq!(named_peer(answer(0, 0), SIZE, process(42)).unwrap(), (0, 42));
        let refused = |credentials, pid| named_peer(credentials, SIZE, pid).map_err(|error| error.kind()).err();
        let gone = Some(io::ErrorKind::NotConnected);
        assert_eq!(refused(Answer { call: failed(), ..answer(0, 0) }, process(42)), gone);
        assert_eq!(refused(answer(0, 0), Answer { call: failed(), ..process(42) }), gone);
        let doubted = Some(io::ErrorKind::InvalidData);
        assert_eq!(refused(Answer { length: SIZE - 4, ..answer(0, 0) }, process(42)), doubted);
        assert_eq!(refused(Answer { length: 0, ..answer(0, 0) }, process(42)), doubted);
        assert_eq!(refused(answer(1, 0), process(42)), doubted);
        assert_eq!(refused(answer(u32::MAX, u32::MAX), process(42)), doubted);
        assert_eq!(refused(answer(0, 0), Answer { length: 0, ..process(42) }), doubted);
        assert_eq!(refused(answer(0, 0), process(0)), doubted);
        assert_eq!(refused(answer(0, 0), process(-1)), doubted);
    }

    // Bug: a host that cannot hold the terminals it takes; or a user's own higher or unlimited number made lower.
    #[test]
    fn the_open_files_are_raised_to_a_full_hosts_need_and_never_lowered() {
        assert_eq!(raised_limit(Some(256), None), Some(1024));
        assert_eq!(raised_limit(Some(256), Some(4096)), Some(1024));
        assert_eq!(raised_limit(Some(256), Some(512)), Some(512));
        assert_eq!(raised_limit(Some(512), Some(512)), None);
        assert_eq!(raised_limit(Some(1024), None), None);
        assert_eq!(raised_limit(None, None), None);
    }

    // Bug: a peer that has gone looks alive and is given the shells; or one with bytes still unread looks gone.
    #[test]
    fn a_peer_is_closed_once_it_has_shut_its_sending_side_and_not_before() {
        let (ours, mut theirs) = Stream::pair().unwrap();
        assert!(!peer_closed(&ours));
        theirs.write_all(b"unread").unwrap();
        assert!(!peer_closed(&ours));
        theirs.shutdown(Shutdown::Write).unwrap();
        assert!(peer_closed(&ours));
        let (ours, theirs) = Stream::pair().unwrap();
        drop(theirs);
        assert!(peer_closed(&ours));
    }

    // Bug: the refusal of a limit on a closed socket, which macOS gives, taken together with std's refusal of a
    // limit of zero, which is the caller's fault and stays an error.
    #[test]
    fn a_read_limit_is_set_also_once_the_peer_has_closed_and_a_limit_of_zero_stays_an_error() {
        let (ours, theirs) = Stream::pair().unwrap();
        set_read_limit(&ours, Some(LIMIT)).unwrap();
        assert_eq!(ours.read_timeout().unwrap(), Some(LIMIT));
        assert!(set_read_limit(&ours, Some(Duration::ZERO)).is_err());
        drop(theirs);
        set_read_limit(&ours, Some(LIMIT)).unwrap();
        set_read_limit(&ours, None).unwrap();
        assert!(set_read_limit(&ours, Some(Duration::ZERO)).is_err());
    }

    // Bug: a process that could not be looked at taken for gone, and its socket with it.
    #[test]
    fn only_this_process_and_one_the_system_does_not_know_count_as_gone() {
        let own = std::process::id();
        let other = own + 1;
        assert!(self_or_gone(own, |_| Ok(())));
        assert!(self_or_gone(other, |_| Err(Errno::SRCH)));
        assert!(!self_or_gone(other, |_| Ok(())));
        assert!(!self_or_gone(other, |_| Err(Errno::PERM)));
        assert!(!self_or_gone(other, |_| Err(Errno::INVAL)));
        // No process has these numbers, so nothing says that one has gone.
        assert!(!self_or_gone(0, |_| Err(Errno::SRCH)));
        assert!(!self_or_gone(u32::MAX, |_| Err(Errno::SRCH)));
    }

    // Breaks: a host that listens where it cannot name a client's user.
    #[test]
    fn a_system_without_a_host_refuses_every_runtime_folder() {
        let folder = Path::new("/nonexistent/simple-ide");
        assert!(matches!(check_runtime_on(false, folder), Err(RuntimeFault::Unsupported)));
    }
}
