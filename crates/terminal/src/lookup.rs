//! Looking for a launch's program the way the terminal's own shell would: the `PATH` and the usual folders, and the
//! question for the shell's own `PATH`. The program itself is never run.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::Duration;

mod folders;
mod given;
mod program;
mod search;
mod shell;
pub use folders::{System, home, usual};
pub use given::{Fault, given};
use program::program_in;
pub use program::{command_of, is_typable};
pub use search::{Env, Found, Program, Step, search};
pub use shell::{AskedPath, path_of_shell, shell_home, shell_of};

/// How long the shell is given to answer: 3 s, as a heavy start file can take 2 s.
pub const BOUND: Duration = Duration::from_secs(3);

/// A program name that is safe to hand to a shell: `[A-Za-z0-9._+-]`, not starting with `-`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgramName(String);

impl ProgramName {
    /// `None` for an illegal name.
    pub fn parse(name: &str) -> Option<ProgramName> {
        let legal = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-');
        if name.is_empty() || name.starts_with('-') || !name.chars().all(legal) {
            return None;
        }
        Some(ProgramName(name.to_string()))
    }
}

/// How a terminal's shell starts: the program and the variables a `Session` gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellStart {
    pub shell: String,
    pub env: Vec<(String, String)>,
}

/// How a terminal's shell starts on every system (what macOS adds: `os::login`): `shell` with the terminal's own variables (`TERM`,
/// `COLORTERM`, `CLAUDE_CODE_FORCE_SYNC_OUTPUT`, in that order) followed by `env`, the caller's, last.
/// `Session` and the question to the shell both take their variables from here.
pub fn shell_start(shell: &str, env: &[(String, String)]) -> ShellStart {
    let own = [
        ("TERM", "xterm-256color"),
        ("COLORTERM", "truecolor"),
        // Claude Code decides on synchronized output (DEC 2026) by the environment only, never by asking
        // the terminal; the grid holds a frame between 2026 h and l, so we say we want it.
        ("CLAUDE_CODE_FORCE_SYNC_OUTPUT", "1"),
    ];
    let mut variables: Vec<(String, String)> = own.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect();
    variables.extend(env.iter().cloned());
    ShellStart { shell: shell.to_string(), env: variables }
}

pub(crate) fn path_variable(system: System, var: &dyn Fn(&str) -> Option<OsString>) -> OsString {
    // The environment given here is looked up by the exact name, and Windows writes it in more than one way.
    let names: &[&str] = if system == System::Windows { &["Path", "PATH", "path"] } else { &["PATH"] };
    names.iter().find_map(|name| var(name)).unwrap_or_default()
}

/// The folders of a path value. A relative one would be taken below the working folder, which can be a project.
pub(crate) fn folders_of(system: System, path: &OsStr) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = match system {
        System::Windows => windows_split(&path.to_string_lossy()),
        System::Linux | System::Macos => std::env::split_paths(path).collect(),
    };
    folders.retain(|folder| folder.is_absolute() && !(system == System::Windows && is_windows_apps(folder)));
    folders
}

/// As Windows reads its `Path`: a `;` inside double quotes does not split, and the quotes are not part of a folder.
fn windows_split(path: &str) -> Vec<PathBuf> {
    let mut quoted = false;
    let parts = path.split(|c| {
        quoted ^= c == '"';
        c == ';' && !quoted
    });
    parts.map(|part| PathBuf::from(part.replace('"', ""))).collect()
}

/// Whether no entry of a `PATH` value leads elsewhere with the working folder. A shell takes an entry that is not
/// absolute from that folder, which can be a project: a bare name then starts the project's file, ahead of the listed
/// one or once that one is gone.
fn is_all_absolute(path: &OsStr) -> bool {
    std::env::split_paths(path).all(|folder| folder.is_absolute())
}

/// The folder of the Store apps' aliases, where `claude.exe` is the desktop app and not Claude Code.
fn is_windows_apps(folder: &Path) -> bool {
    let is = |folder: Option<&Path>, wanted: &str| {
        folder.and_then(Path::file_name).is_some_and(|name| name.eq_ignore_ascii_case(wanted))
    };
    is(Some(folder), "WindowsApps") && is(folder.parent(), "Microsoft")
}
