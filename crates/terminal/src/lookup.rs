//! Looking for a launch's program the way the terminal's own shell would: a scan of the shell's
//! `PATH`, then one question to the shell. The program itself is never run.

use std::path::Path;
use std::time::Duration;

use crate::os;

/// How long `find` waits for the shell's answer: 3 s (a heavy start file can take 2 s;
/// the bound keeps a menu opening off a hang).
pub const BOUND: Duration = Duration::from_secs(3);

/// What the look-up found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lookup {
    Found,
    NotFound,
    NoAnswer,
}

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

    fn as_str(&self) -> &str {
        &self.0
    }
}

/// How a terminal's shell starts: the program and the variables a `Session` gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellStart {
    pub shell: String,
    pub env: Vec<(String, String)>,
}

/// The one place that says how a terminal's shell starts: `shell` with the terminal's own variables (`TERM`,
/// `COLORTERM`, `CLAUDE_CODE_FORCE_SYNC_OUTPUT`, in that order) followed by `env`, the caller's, last.
/// `Session` and the look-up both take their variables from here.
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

/// Asks whether `name` would be found by `start`'s shell: a scan of its `PATH`, then one question to the shell.
/// Blocks for at most `bound` plus the time to end the child. Never runs the program.
pub fn find(name: &ProgramName, start: &ShellStart, bound: Duration) -> Lookup {
    // The last value wins, as for the shell the terminal starts; with none, the process's own `PATH` is the shell's.
    let path = start.env.iter().rev().find(|(variable, _)| variable == "PATH").map(|(_, value)| value.into());
    let path = path.or_else(|| std::env::var_os("PATH"));
    let on_path = path
        .iter()
        .flat_map(|path| std::env::split_paths(path))
        .any(|folder| os::is_executable(&Path::new(&folder).join(name.as_str())));
    if on_path {
        return Lookup::Found;
    }
    os::ask_shell(&start.shell, &start.env, name.as_str(), bound)
}
