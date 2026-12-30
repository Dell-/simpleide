//! The operating-system arm of the per-user places (AR-5: `cfg` only here). Private to the crate.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, PermissionsExt};

#[cfg(windows)]
mod windows;

use crate::places::RuntimeDirError;
use crate::shortcuts::System;

impl System {
    pub const HERE: System = if cfg!(target_os = "macos") {
        System::Macos
    } else if cfg!(windows) {
        System::Windows
    } else {
        System::Linux
    };
}

/// The environment variable that names the user's home.
pub(crate) const HOME_VARIABLE: &str = if cfg!(windows) { "USERPROFILE" } else { "HOME" };

/// The home that a shown path may be shortened to `~` against. None on Windows: `~` cannot be pasted into Explorer.
pub fn home_to_shorten(var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    var("HOME").filter(|_| !cfg!(windows)).map(PathBuf::from)
}

/// The app's own folder in the user's home.
pub(crate) const APP_HOME: &str = ".simple-ide";

/// The per-user state folder (`<state home>/simple-ide`) from an injected environment; `None` where there is
/// no home. Unix: an absolute `XDG_STATE_HOME`, else `$HOME/.local/state`.
#[cfg(unix)]
pub(crate) fn state_dir(env: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let state_home = absolute_var(env, "XDG_STATE_HOME")
        .or_else(|| absolute_var(env, "HOME").map(|home| home.join(".local/state")))?;
    Some(state_home.join("simple-ide"))
}

/// On Windows the app's own folder, where its other data lies already.
#[cfg(windows)]
pub(crate) fn state_dir(env: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    absolute_var(env, HOME_VARIABLE).map(|home| home.join(APP_HOME))
}

/// Create `dir` and the parents that are missing; every folder it creates gets mode 0700 (unix). A folder that
/// already exists keeps its content and mode.
pub(crate) fn ensure_private_dir(dir: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

/// The file these options create has mode 0600 (less what the umask takes) from the call that creates it, so nobody
/// else can open it in between; systems without modes keep theirs.
#[cfg(unix)]
pub(crate) fn owner_only(options: &mut impl std::os::unix::fs::OpenOptionsExt) {
    options.mode(0o600);
}

#[cfg(not(unix))]
pub(crate) fn owner_only<T>(_options: &mut T) {}

// std has no names for the open flags.
#[cfg(target_os = "linux")]
const O_NONBLOCK: i32 = 0o4000;
#[cfg(all(unix, not(target_os = "linux")))]
const O_NONBLOCK: i32 = 0x0004; // macOS and the BSDs
#[cfg(all(target_os = "linux", not(any(target_arch = "arm", target_arch = "aarch64"))))]
const O_NOFOLLOW: i32 = 0o400000;
#[cfg(all(target_os = "linux", any(target_arch = "arm", target_arch = "aarch64")))]
const O_NOFOLLOW: i32 = 0o100000;
#[cfg(all(unix, not(target_os = "linux")))]
const O_NOFOLLOW: i32 = 0x0100;

/// An open with these options fails on a link and does not wait for a pipe's writer; the caller then asks the open
/// file what it is. An error where the system is not built for it.
#[cfg(unix)]
pub(crate) fn unfollowed(options: &mut impl std::os::unix::fs::OpenOptionsExt) -> io::Result<()> {
    options.custom_flags(O_NOFOLLOW | O_NONBLOCK);
    Ok(())
}

#[cfg(not(unix))]
pub(crate) fn unfollowed<T>(_options: &mut T) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Sets the mode of the file or folder at `path`, whatever the umask made it; systems without modes keep theirs.
#[cfg(unix)]
pub fn set_mode(path: &Path, mode: u32) -> io::Result<()> {
    fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(mode))
}

#[cfg(not(unix))]
pub fn set_mode(_path: &Path, _mode: u32) -> io::Result<()> {
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    File,
    /// A junction too.
    Link,
    Pipe,
    Socket,
    Device,
}

pub(crate) fn file_kind(file_type: fs::FileType) -> Kind {
    if file_type.is_symlink() {
        return Kind::Link;
    }
    if file_type.is_file() {
        return Kind::File;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt;
        if file_type.is_fifo() {
            return Kind::Pipe;
        }
        if file_type.is_socket() {
            return Kind::Socket;
        }
    }
    Kind::Device
}

/// The per-user config folder (`<config home>/simple-ide`); `None` without `XDG_CONFIG_HOME` or `HOME`.
#[cfg(unix)]
pub(crate) fn config_dir(env: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let config_home = absolute_var(env, "XDG_CONFIG_HOME").or_else(|| absolute_var(env, "HOME").map(|h| h.join(".config")))?;
    Some(config_home.join("simple-ide"))
}

#[cfg(not(unix))]
pub(crate) fn config_dir(_env: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    None
}

/// The runtime folder (`<runtime dir>/simple-ide`), else `<state>/run`.
#[cfg(unix)]
pub(crate) fn runtime_dir(env: &dyn Fn(&str) -> Option<OsString>, state: &Path) -> PathBuf {
    match absolute_var(env, "XDG_RUNTIME_DIR") {
        Some(dir) => dir.join("simple-ide"),
        None => state.join("run"),
    }
}

#[cfg(not(unix))]
pub(crate) fn runtime_dir(_env: &dyn Fn(&str) -> Option<OsString>, state: &Path) -> PathBuf {
    state.join("run")
}

/// A relative variable would put files in the working folder, so only absolute ones count.
pub(crate) fn absolute_var(env: &dyn Fn(&str) -> Option<OsString>, name: &str) -> Option<PathBuf> {
    env(name).map(PathBuf::from).filter(|path| path.is_absolute())
}

/// The runtime folder ready for use as the current user: made 0700 when missing, set to 0700 when it is the user's.
#[cfg(unix)]
pub(crate) fn prepare_runtime_dir(dir: &Path) -> Result<(), RuntimeDirError> {
    prepare_runtime_dir_as(dir, user_id()?)
}

/// The runtime folder ready for use as the current user: made with a list of the user alone when missing. One that is
/// there is not repaired: `terminal` says whether it is fit.
#[cfg(windows)]
pub(crate) fn prepare_runtime_dir(dir: &Path) -> Result<(), RuntimeDirError> {
    windows::make_runtime_folder(dir).map_err(|source| io_error(dir.to_path_buf(), source))?;
    // A junction is a link to `symlink_metadata`, so it is no folder here.
    let meta = fs::symlink_metadata(dir).map_err(|source| io_error(dir.to_path_buf(), source))?;
    if !meta.is_dir() {
        return Err(RuntimeDirError::NotAFolder(dir.to_path_buf()));
    }
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn user_id() -> Result<u32, RuntimeDirError> {
    // std has no `getuid`; the owner of `/proc/self` is the user of the process.
    fs::metadata("/proc/self").map(|meta| meta.uid()).map_err(|source| io_error("/proc/self".into(), source))
}

/// macOS has no `/proc`.
#[cfg(target_os = "macos")]
fn user_id() -> Result<u32, RuntimeDirError> {
    // SAFETY: takes nothing, writes nothing and cannot fail.
    Ok(unsafe { libc::getuid() })
}

/// `prepare_runtime_dir` for the user `uid` (a test gives another one).
#[cfg(unix)]
fn prepare_runtime_dir_as(dir: &Path, uid: u32) -> Result<(), RuntimeDirError> {
    // `symlink_metadata`: a link to somebody's folder is not a folder of the user.
    let meta = match fs::symlink_metadata(dir) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return ensure_private_dir(dir).map_err(|source| io_error(dir.to_path_buf(), source));
        }
        Err(source) => return Err(io_error(dir.to_path_buf(), source)),
    };
    if !meta.is_dir() {
        return Err(RuntimeDirError::NotAFolder(dir.to_path_buf()));
    }
    if meta.uid() != uid {
        return Err(RuntimeDirError::NotOwned(dir.to_path_buf()));
    }
    if meta.mode() & 0o777 == 0o700 {
        return Ok(());
    }
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).map_err(|source| io_error(dir.to_path_buf(), source))
}

fn io_error(path: PathBuf, source: io::Error) -> RuntimeDirError {
    RuntimeDirError::Io { path, source }
}

/// Whether a recorded process is still the same one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sameness {
    Alive,
    Gone,
    CannotTell,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    Signalled,
    Gone,
    CannotTell,
}

/// `record::end_process` with the check of the process as an argument (a test gives another one).
pub(crate) fn end_process(pid: u32, start: u64, same: impl Fn(u32, u64) -> Sameness) -> io::Result<Ended> {
    // 0 and the numbers over `i32::MAX` name groups or nobody to the system's calls, 1 is the system's own.
    let Some(id) = i32::try_from(pid).ok().filter(|&id| id > 1 && pid != std::process::id()) else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    signal_to_end(id, || same(pid, start))
}

/// SIGTERM, then SIGCONT so that a stopped process gets to act on it.
#[cfg(target_os = "linux")]
fn signal_to_end(id: i32, same: impl Fn() -> Sameness) -> io::Result<Ended> {
    use rustix::io::Errno;
    use rustix::process::{Pid, PidfdFlags, Signal, pidfd_open, pidfd_send_signal};
    let Some(id) = Pid::from_raw(id) else { return Ok(Ended::Gone) };
    // Opened before the check, so the check and both signals mean one process. No `kill` where this cannot be had: the
    // pid may be another process by then.
    let process = match pidfd_open(id, PidfdFlags::empty()) {
        Ok(process) => process,
        Err(Errno::SRCH) => return Ok(Ended::Gone),
        Err(_) => return Ok(Ended::CannotTell),
    };
    match same() {
        Sameness::Alive => {}
        Sameness::Gone => return Ok(Ended::Gone),
        Sameness::CannotTell => return Ok(Ended::CannotTell),
    }
    match pidfd_send_signal(&process, Signal::TERM) {
        Ok(()) => {}
        Err(Errno::SRCH) => return Ok(Ended::Gone),
        Err(error) => return Err(error.into()),
    }
    // It may have ended already.
    let _ = pidfd_send_signal(&process, Signal::CONT);
    Ok(Ended::Signalled)
}

/// SIGTERM, then SIGCONT so that a stopped process gets to act on it. macOS has no handle to a process, so each signal
/// follows its own check with nothing between.
#[cfg(target_os = "macos")]
fn signal_to_end(id: i32, same: impl Fn() -> Sameness) -> io::Result<Ended> {
    let send = |signal| {
        match same() {
            Sameness::Alive => {}
            Sameness::Gone => return Ok(Ended::Gone),
            Sameness::CannotTell => return Ok(Ended::CannotTell),
        }
        // SAFETY: takes two numbers and writes nothing.
        if unsafe { libc::kill(id, signal) } == 0 {
            return Ok(Ended::Signalled);
        }
        // The same number on macOS and Linux; std gives it no `ErrorKind`.
        const ESRCH: i32 = 3;
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(ESRCH) { Ok(Ended::Gone) } else { Err(error) }
    };
    let ended = send(libc::SIGTERM)?;
    if ended == Ended::Signalled {
        // It may have ended already.
        let _ = send(libc::SIGCONT);
    }
    Ok(ended)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn signal_to_end(_id: i32, _same: impl Fn() -> Sameness) -> io::Result<Ended> {
    Ok(Ended::CannotTell)
}

/// The process `pid` is the one that started at `start`, in the unit of `process_start`.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn same_process(pid: u32, start: u64) -> Sameness {
    match process_start(pid) {
        Ok(found) if found == start => Sameness::Alive,
        Ok(_) => Sameness::Gone,
        Err(error) if error.kind() == io::ErrorKind::NotFound => Sameness::Gone,
        Err(_) => Sameness::CannotTell,
    }
}

/// Other systems are not built yet: they cannot tell, never "gone".
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(crate) fn same_process(_pid: u32, _start: u64) -> Sameness {
    Sameness::CannotTell
}

/// The start time of `pid`, as `same_process` compares it: field 22 of `/proc/<pid>/stat`.
#[cfg(target_os = "linux")]
pub(crate) fn process_start(pid: u32) -> io::Result<u64> {
    let path = format!("/proc/{pid}/stat");
    let stat = fs::read(&path)?;
    parse_start_time(&String::from_utf8_lossy(&stat))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, format!("no start time in {path}")))
}

/// The start time of `pid`, as `same_process` compares it: microseconds since 1970.
#[cfg(target_os = "macos")]
pub(crate) fn process_start(pid: u32) -> io::Result<u64> {
    let pid = libc::c_int::try_from(pid).map_err(|_| io::Error::from(io::ErrorKind::NotFound))?;
    let whole = size_of::<libc::proc_bsdinfo>();
    // SAFETY: a structure of numbers and byte arrays, for which zeros are a value.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    // SAFETY: the call writes at most `whole` bytes, the size of `info`.
    let answered = unsafe {
        libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, std::ptr::from_mut(&mut info).cast(), whole as libc::c_int)
    };
    let error = io::Error::last_os_error();
    start_of(answered, error, whole, (info.pbi_start_tvsec, info.pbi_start_tvusec))
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(crate) fn process_start(_pid: u32) -> io::Result<u64> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Field 22 of a `/proc/<pid>/stat` text; the command name (field 2) may hold spaces and `)`, so the fields are
/// counted after the last `)`.
#[cfg(target_os = "linux")]
fn parse_start_time(stat: &str) -> Option<u64> {
    let after_command = &stat[stat.rfind(')')? + 1..];
    // The first field after the command is field 3.
    after_command.split_ascii_whitespace().nth(19)?.parse().ok()
}

/// The start time in microseconds from what `proc_pidinfo` of macOS gave: `answered` bytes of the `whole` structure,
/// `error` as `errno` stood right after the call, `started` as its seconds and microseconds. `NotFound` is "gone".
#[cfg(any(target_os = "macos", test))]
fn start_of(answered: i32, error: io::Error, whole: usize, started: (u64, u64)) -> io::Result<u64> {
    // The same number on macOS and Linux; std gives it no `ErrorKind`.
    const ESRCH: i32 = 3;
    match usize::try_from(answered) {
        Ok(length) if length == whole => Ok(started.0 * 1_000_000 + started.1),
        // The call answers 0 for every error, so only `errno` tells them apart.
        Ok(0) if error.raw_os_error() == Some(ESRCH) => Err(io::ErrorKind::NotFound.into()),
        // Wrapped: an `errno` of kind `NotFound` must not read as "gone".
        Ok(0) | Err(_) => Err(io::Error::other(error)),
        Ok(length) => Err(io::Error::new(io::ErrorKind::InvalidData, format!("{length} of {whole} bytes"))),
    }
}

/// The bytes of a path as the system stores them (the list file escapes what is not UTF-8).
pub(crate) fn path_to_bytes(path: &Path) -> Vec<u8> {
    #[cfg(unix)]
    return std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str()).to_vec();
    #[cfg(not(unix))]
    return path.to_string_lossy().into_owned().into_bytes();
}

/// The inverse of `path_to_bytes`.
pub(crate) fn path_from_bytes(bytes: Vec<u8>) -> PathBuf {
    #[cfg(unix)]
    return PathBuf::from(<OsString as std::os::unix::ffi::OsStringExt>::from_vec(bytes));
    #[cfg(not(unix))]
    return PathBuf::from(String::from_utf8_lossy(&bytes).into_owned());
}

#[cfg(test)]
pub(crate) const HAS_SH: bool = cfg!(unix);

#[cfg(test)]
mod tests {
    use super::*;

    // Break (bug): a command called "a b) c" shifts the fields and every window looks gone.
    #[cfg(target_os = "linux")]
    #[test]
    fn start_time_is_read_after_the_last_paren() {
        let stat = "4242 (a b) c) S 1 4242 4242 0 -1 4194560 100 0 0 0 1 2 0 0 20 0 1 0 987654 1000000 50 18446744073709551615 0 0 0";
        assert_eq!(parse_start_time(stat), Some(987654));
        assert_eq!(parse_start_time("4242 (x) S 1"), None);
        assert_eq!(parse_start_time(""), None);
    }

    // Break (bug): a refused or cut answer is taken for a process that has gone, or for a start time.
    #[test]
    fn the_systems_answer_is_a_start_time_or_gone_or_cannot_tell() {
        const EPERM: i32 = 1;
        const ENOENT: i32 = 2;
        const ESRCH: i32 = 3;
        let read = |answered, errno| start_of(answered, io::Error::from_raw_os_error(errno), 136, (10, 5));
        assert_eq!(read(136, ESRCH).expect("the whole structure"), 10_000_005);
        assert_eq!(read(0, ESRCH).expect_err("no such process").kind(), io::ErrorKind::NotFound);
        for (answered, errno) in [(0, EPERM), (0, ENOENT), (-1, EPERM), (64, ESRCH)] {
            let error = read(answered, errno).expect_err("not a start time");
            assert_ne!(error.kind(), io::ErrorKind::NotFound, "{answered} bytes, errno {errno}");
        }
    }

    // Break (bug): a live window's record is called a leftover, or the reused pid is called alive.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn same_process_tells_alive_gone_and_a_reused_pid() {
        let me = std::process::id();
        let start = process_start(me).expect("own start time");
        assert_eq!(same_process(me, start), Sameness::Alive);
        assert_eq!(same_process(me, start + 1), Sameness::Gone);
        let mut child = std::process::Command::new("true").spawn().unwrap();
        let child_pid = child.id();
        let child_start = process_start(child_pid);
        child.wait().unwrap();
        assert_eq!(same_process(child_pid, child_start.unwrap_or(1)), Sameness::Gone);
        std::thread::sleep(std::time::Duration::from_secs(1));
        assert_eq!(process_start(me).expect("own start time"), start);
    }

    // Break (bug): a child that ended and waits to be collected is told otherwise than the system tells it: macOS has
    // no such process any more, Linux keeps it until it is collected.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn a_child_not_yet_waited_for_is_what_the_system_says() {
        let mut child = std::process::Command::new("sleep").arg("30").spawn().unwrap();
        let pid = child.id();
        let start = process_start(pid).expect("start of a living child");
        child.kill().unwrap();
        let expected = if cfg!(target_os = "macos") { Sameness::Gone } else { Sameness::Alive };
        // The kill is delivered after the call returns.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while same_process(pid, start) != expected && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let told = same_process(pid, start);
        child.wait().unwrap();
        assert_eq!(told, expected);
    }

    // Not run on Linux. Break (bug): another user's process is called gone, and its record is removed.
    #[cfg(target_os = "macos")]
    #[test]
    fn another_users_process_cannot_be_told() {
        assert_eq!(same_process(1, 1), Sameness::CannotTell);
        assert!(process_start(1).is_err());
    }

    // Other systems; not run on Linux. Break (bug): "gone" where nothing can be told.
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    #[test]
    fn other_systems_cannot_tell() {
        assert_eq!(same_process(std::process::id(), 1), Sameness::CannotTell);
        assert!(process_start(std::process::id()).is_err());
    }

    // Break (bug): created folders keep the umask default 0755, so the list of the user's folders is
    // readable by others; or an existing folder is chmod-ed / emptied.
    #[cfg(unix)]
    #[test]
    fn ensure_private_dir_is_0700_for_new_folders_and_leaves_existing_alone() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let scratch = tempfile::tempdir().unwrap();
        std::fs::set_permissions(scratch.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
        let deep = scratch.path().join("a/b/c");
        ensure_private_dir(&deep).expect("created");
        for p in [scratch.path().join("a"), scratch.path().join("a/b"), deep.clone()] {
            assert_eq!(mode(&p), 0o700, "{p:?}");
        }
        assert_eq!(mode(scratch.path()), 0o755, "an existing parent is not changed");

        std::fs::write(deep.join("keep.txt"), b"mine").unwrap();
        std::fs::set_permissions(&deep, std::fs::Permissions::from_mode(0o750)).unwrap();
        ensure_private_dir(&deep).expect("existing is fine");
        assert_eq!(std::fs::read(deep.join("keep.txt")).unwrap(), b"mine");
        assert_eq!(mode(&deep), 0o750, "an existing folder keeps its mode");
    }

    #[cfg(unix)]
    fn mode_of(p: &Path) -> u32 {
        std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(p).unwrap().permissions()) & 0o777
    }

    #[cfg(unix)]
    fn my_uid() -> u32 {
        // Whoever makes a folder owns it; not every Unix has `/proc`.
        std::os::unix::fs::MetadataExt::uid(&tempfile::tempdir().unwrap().path().metadata().unwrap())
    }

    // Break (bug): sockets in a world-readable folder; or the variable's own parent is changed.
    #[cfg(unix)]
    #[test]
    fn a_missing_runtime_dir_is_made_0700_and_the_parent_keeps_its_mode() {
        use std::os::unix::fs::PermissionsExt;
        let scratch = tempfile::tempdir().unwrap();
        std::fs::set_permissions(scratch.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
        let var_dir = scratch.path().join("simple-ide");
        prepare_runtime_dir_as(&var_dir, my_uid()).expect("made");
        assert_eq!(mode_of(&var_dir), 0o700);
        assert_eq!(mode_of(scratch.path()), 0o755);
        let fallback = scratch.path().join("state/simple-ide/run");
        prepare_runtime_dir_as(&fallback, my_uid()).expect("made");
        for p in [scratch.path().join("state"), scratch.path().join("state/simple-ide"), fallback] {
            assert_eq!(mode_of(&p), 0o700, "{p:?}");
        }
    }

    // Break (bug): a folder made by an older run stays open to others, or a good one is touched.
    #[cfg(unix)]
    #[test]
    fn an_own_folder_is_set_to_0700_and_a_0700_one_is_untouched() {
        use std::os::unix::fs::PermissionsExt;
        let scratch = tempfile::tempdir().unwrap();
        let dir = scratch.path().join("run");
        std::fs::create_dir(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        prepare_runtime_dir_as(&dir, my_uid()).expect("ready");
        assert_eq!(mode_of(&dir), 0o700);
        let before = std::fs::metadata(&dir).unwrap().modified().unwrap();
        prepare_runtime_dir_as(&dir, my_uid()).expect("ready");
        assert_eq!(std::fs::metadata(&dir).unwrap().modified().unwrap(), before);
        assert_eq!(mode_of(&dir), 0o700);
    }

    // Break (bug): another user's folder is adopted, or a file makes the call panic.
    #[cfg(unix)]
    #[test]
    fn a_foreign_folder_and_a_file_are_errors_naming_the_path_and_change_nothing() {
        use std::os::unix::fs::PermissionsExt;
        let scratch = tempfile::tempdir().unwrap();
        let dir = scratch.path().join("run");
        std::fs::create_dir(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        let err = prepare_runtime_dir_as(&dir, my_uid() + 1).expect_err("foreign");
        assert!(matches!(err, RuntimeDirError::NotOwned(_)), "{err:?}");
        assert!(err.to_string().contains(dir.to_str().unwrap()), "{err}");
        assert_eq!(mode_of(&dir), 0o755);

        let file = scratch.path().join("file");
        std::fs::write(&file, b"x").unwrap();
        let err = prepare_runtime_dir_as(&file, my_uid()).expect_err("file");
        assert!(matches!(err, RuntimeDirError::NotAFolder(_)), "{err:?}");
        assert!(err.to_string().contains(file.to_str().unwrap()), "{err}");
        assert_eq!(std::fs::read(&file).unwrap(), b"x");
    }

    // Break (bug): the second window of a start fails because the first made the folder.
    #[cfg(unix)]
    #[test]
    fn two_threads_on_one_new_path_both_succeed() {
        let scratch = tempfile::tempdir().unwrap();
        for round in 0..100 {
            let dir = scratch.path().join(format!("r{round}/run"));
            std::thread::scope(|s| {
                let a = s.spawn(|| prepare_runtime_dir_as(&dir, my_uid()));
                let b = s.spawn(|| prepare_runtime_dir_as(&dir, my_uid()));
                a.join().unwrap().expect("first");
                b.join().unwrap().expect("second");
            });
        }
    }

    // Break (bug): the public call reads another uid than the user's, so it fails for the real folder.
    #[cfg(unix)]
    #[test]
    fn prepare_runtime_dir_works_for_the_current_user() {
        let scratch = tempfile::tempdir().unwrap();
        let dir = scratch.path().join("run");
        prepare_runtime_dir(&dir).expect("ready");
        assert_eq!(mode_of(&dir), 0o700);
    }

    // Break (bug): a path that is not UTF-8 changes on its way through the list file.
    #[cfg(unix)]
    #[test]
    fn path_bytes_round_trip_any_unix_path() {
        let bytes = b"/home/ann/\xff\xfe odd".to_vec();
        let path = path_from_bytes(bytes.clone());
        assert_eq!(path_to_bytes(&path), bytes);
    }
}
