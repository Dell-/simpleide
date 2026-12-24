//! What differs between the systems (AR-5): files only the user can read.

use std::fs::{DirBuilder, File, OpenOptions};
use std::io;
use std::path::Path;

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
