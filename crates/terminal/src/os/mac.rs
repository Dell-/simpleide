//! macOS's calls that no crate of ours wraps. All of the crate's `unsafe` for macOS stands here.

use std::io;
use std::os::fd::AsRawFd;

use rustix::process::Pid;

use super::Stream;
use super::host::{Answer, named_peer};
use super::list::{listed, name_in_group, running_behind};
use crate::Running;

/// The user and process on the other end of `stream`, as `LOCAL_PEERCRED` and `LOCAL_PEERPID` name them.
pub(super) fn peer(stream: &Stream) -> io::Result<(u32, u32)> {
    // SAFETY: a structure of numbers and an array of them, for which zeros are a value.
    let mut unwritten: libc::xucred = unsafe { std::mem::zeroed() };
    // Zeros would read as the right version and root; no answer has these.
    unwritten.cr_version = u32::MAX;
    unwritten.cr_uid = u32::MAX;
    let credentials = local_option(stream, libc::LOCAL_PEERCRED, unwritten);
    let process = local_option::<libc::pid_t>(stream, libc::LOCAL_PEERPID, 0);
    let user = (credentials.value.cr_version, credentials.value.cr_uid);
    named_peer(
        Answer { call: credentials.call, length: credentials.length, value: user },
        size_of::<libc::xucred>(),
        process,
    )
}

/// `T` must be a C type that any bytes are a value of.
fn local_option<T>(stream: &Stream, option: libc::c_int, mut value: T) -> Answer<T> {
    let mut length = size_of::<T>() as libc::socklen_t;
    // SAFETY: the call writes at most `length` bytes, the size of `value`, any of which make a `T`; the descriptor
    // is open for as long as `stream` is borrowed.
    let answered = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_LOCAL,
            option,
            std::ptr::from_mut(&mut value).cast(),
            &mut length,
        )
    };
    let call = if answered == 0 { Ok(()) } else { Err(io::Error::last_os_error()) };
    Answer { call, length: length as usize, value }
}

/// What runs behind a shell that holds its terminal: one list of its children, taken under the kernel's lock.
pub(super) fn children_running(shell: Pid) -> Running {
    let shell = shell.as_raw_nonzero().get();
    running_behind(listed(|room| list_call(libc::proc_listchildpids, shell, room)), process)
}

/// The name of a program of the process group `group`; none for one of another user.
pub(super) fn program_name(group: Pid) -> Option<String> {
    let group = group.as_raw_nonzero().get();
    name_in_group(group, || listed(|room| list_call(libc::proc_listpgrppids, group, room)), process)
}

/// One of libproc's list calls: how many pids it wrote into `room`, and the error number it left.
fn list_call(
    list: unsafe extern "C" fn(libc::pid_t, *mut libc::c_void, libc::c_int) -> libc::c_int,
    of: libc::pid_t,
    room: &mut [libc::pid_t],
) -> (libc::c_int, libc::c_int) {
    let bytes = size_of_val(room) as libc::c_int;
    // SAFETY: `__error` points at this thread's error number; the call writes at most `bytes` bytes, the size of
    // `room`, any of which make a pid.
    unsafe {
        *libc::__error() = 0;
        let count = list(of, room.as_mut_ptr().cast(), bytes);
        (count, *libc::__error())
    }
}

/// The start time in microseconds and the name of the process `pid`; none unless the whole answer came.
fn process(pid: libc::pid_t) -> Option<(u64, String)> {
    // SAFETY: a structure of numbers and arrays of them, for which zeros are a value.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = size_of::<libc::proc_bsdinfo>() as libc::c_int;
    // SAFETY: the call writes at most `size` bytes, the size of `info`, any of which make the structure.
    let written =
        unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, std::ptr::from_mut(&mut info).cast(), size) };
    if written != size {
        return None;
    }
    let name: Vec<u8> = info.pbi_comm.iter().take_while(|byte| **byte != 0).map(|byte| *byte as u8).collect();
    let started = info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec;
    Some((started, String::from_utf8_lossy(&name).into_owned()))
}
