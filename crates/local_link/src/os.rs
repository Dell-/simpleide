//! What differs between the systems (AR-5): files only the user can read.

use std::fs::{DirBuilder, File, OpenOptions};
use std::io;
#[cfg(unix)]
use std::io::{IoSlice, IoSliceMut};
#[cfg(unix)]
use std::mem::MaybeUninit;
#[cfg(unix)]
use std::os::fd::{AsFd as _, BorrowedFd, OwnedFd};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::path::Path;

#[cfg(unix)]
use rustix::net::{
    RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer, SendAncillaryMessage, SendFlags,
};

/// Whether the lock file says that the program runs on Windows.
pub const WINDOWS: bool = cfg!(windows);

/// The environment variable that names the user's home, as Claude Code reads it.
pub const HOME_VARIABLE: &str = if WINDOWS { "USERPROFILE" } else { "HOME" };

/// Makes the folder, for the user only, unless it is there.
pub fn private_dir(path: &Path) -> io::Result<()> {
    let mut builder = DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    match builder.create(path) {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists && path.is_dir() => Ok(()),
        made => made,
    }
}

/// A new file, for the user only; an error when the path is taken.
pub fn private_file(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

/// A pair of connected streams with `message` and a copy of `descriptor` already waiting in the second one.
#[cfg(unix)]
pub fn pair_with(message: &[u8], descriptor: BorrowedFd<'_>) -> io::Result<(UnixStream, OwnedFd)> {
    let (first, second) = UnixStream::pair()?;
    let descriptors = [descriptor];
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut control = SendAncillaryBuffer::new(&mut space);
    control.push(SendAncillaryMessage::ScmRights(&descriptors));
    let sent = rustix::net::sendmsg(&first, &[IoSlice::new(message)], &mut control, SendFlags::empty())?;
    if sent != message.len() {
        return Err(io::Error::other("the message was cut"));
    }
    Ok((first, second.into()))
}

/// What waits in `stream`, without waiting for more: how much of `message` it filled, and the descriptors that came.
#[cfg(unix)]
pub fn receive(stream: &UnixStream, message: &mut [u8]) -> io::Result<(usize, Vec<OwnedFd>)> {
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut control = RecvAncillaryBuffer::new(&mut space);
    let flags = RecvFlags::DONTWAIT;
    // macOS has no flag for it; there the descriptors are marked after the call.
    #[cfg(not(target_vendor = "apple"))]
    let flags = flags | RecvFlags::CMSG_CLOEXEC;
    let received = rustix::net::recvmsg(stream, &mut [IoSliceMut::new(message)], &mut control, flags)?;
    let mut descriptors = Vec::new();
    for part in control.drain() {
        if let RecvAncillaryMessage::ScmRights(came) = part {
            descriptors.extend(came);
        }
    }
    #[cfg(target_vendor = "apple")]
    for descriptor in &descriptors {
        rustix::io::fcntl_setfd(descriptor, rustix::io::FdFlags::CLOEXEC)?;
    }
    Ok((received.bytes, descriptors))
}

/// The standard input, moved to a descriptor that no program started later gets; reading the standard input finds
/// nothing from then on.
#[cfg(unix)]
pub fn take_standard_input() -> io::Result<Option<File>> {
    let taken = io::stdin().as_fd().try_clone_to_owned()?;
    // Not closed: a file opened later would become the standard input.
    rustix::stdio::dup2_stdin(File::open("/dev/null")?)?;
    Ok(Some(taken.into()))
}

#[cfg(not(unix))]
pub fn take_standard_input() -> io::Result<Option<File>> {
    Ok(None)
}

/// The variable as the program has it from whose terminal this one was started, however little that program passes on:
/// Codex starts its servers with an environment of its own. A program without a terminal is not asked: a service in the
/// background keeps the environment of the place it was once started from.
#[cfg(target_os = "linux")]
pub fn variable_of_terminal(name: &str) -> Option<String> {
    let mut process = std::os::unix::process::parent_id();
    // A chain of this length is no agent's any more.
    for _ in 0..32 {
        let (parent, has_terminal) =
            parent_and_terminal(&std::fs::read_to_string(format!("/proc/{process}/stat")).ok()?)?;
        if has_terminal && let Ok(all) = std::fs::read(format!("/proc/{process}/environ")) {
            let value =
                all.split(|byte| *byte == 0).find_map(|one| one.strip_prefix(name.as_bytes())?.strip_prefix(b"="));
            if let Some(value) = value {
                return String::from_utf8(value.to_vec()).ok();
            }
        }
        process = parent;
    }
    None
}

#[cfg(not(target_os = "linux"))]
pub fn variable_of_terminal(_: &str) -> Option<String> {
    None
}

/// The process and those it was started from, itself first; empty where that cannot be told.
#[cfg(target_os = "linux")]
pub fn with_ancestors(process: u32) -> Vec<u32> {
    let mut line = Vec::new();
    let mut next = process;
    // A program under a shell is not deeper than this.
    while line.len() < 32
        && let Ok(stat) = std::fs::read_to_string(format!("/proc/{next}/stat"))
        && let Some((parent, _)) = parent_and_terminal(&stat)
    {
        line.push(next);
        next = parent;
    }
    line
}

#[cfg(not(target_os = "linux"))]
pub fn with_ancestors(_: u32) -> Vec<u32> {
    Vec::new()
}

/// From the line of `/proc/<process>/stat`: "pid (name) state parent group session terminal ...", where the name can hold
/// anything.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn parent_and_terminal(stat: &str) -> Option<(u32, bool)> {
    let mut fields = stat.rsplit_once(')')?.1.split_ascii_whitespace().skip(1);
    let parent = fields.next()?.parse().ok()?;
    Some((parent, fields.nth(2)? != "0"))
}
