//! Looking for a launch's program the way the terminal's own shell would: a scan of the shell's
//! `PATH`, then one question to the shell. The program itself is never run.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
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

/// How a terminal's shell starts on every system (what macOS adds: `os::login`): `shell` with the terminal's own variables (`TERM`,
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

/// Where installers put a user's programs below the home folder. An app started from the desktop may lack these in its `PATH`: a
/// shell's own files add them.
const BELOW_HOME: [&str; 9] = [
    ".local/bin",
    ".claude/local",
    ".opencode/bin",
    ".npm-global/bin",
    ".bun/bin",
    ".volta/bin",
    ".cargo/bin",
    ".amp/bin",
    "bin",
];
const NODE_VERSIONS: &str = ".nvm/versions/node";
const SHARED: [&str; 2] = ["/opt/homebrew/bin", "/usr/local/bin"];

/// What starts each of `programs` in a shell, none for one that is not there: its name when it lies on the `PATH` of `var`, the
/// environment's variables, else its path in one of the usual folders. It asks no shell, so it is quick, but it reads the disk: not
/// on the UI thread. Runs no program.
pub fn commands(programs: &[&str], var: impl Fn(&str) -> Option<OsString>) -> Vec<Option<String>> {
    let path = var("PATH").unwrap_or_default();
    let on_path: Vec<PathBuf> = std::env::split_paths(&path).filter(|folder| folder.is_absolute()).collect();
    let home = var("HOME").or_else(|| var("USERPROFILE")).map(PathBuf::from).filter(|home| home.is_absolute());
    let others = home.map(|home| usual_folders(&home)).unwrap_or_default();
    let command = |program: &&str| {
        let there = |folder: &PathBuf| os::program_in(folder, program);
        if on_path.iter().any(|folder| there(folder).is_some()) {
            return Some(program.to_string());
        }
        // The shell may not find it by its name either.
        others.iter().find_map(there).map(|file| os::shell_word(&file))
    };
    programs.iter().map(command).collect()
}

fn usual_folders(home: &Path) -> Vec<PathBuf> {
    let versions = fs::read_dir(home.join(NODE_VERSIONS)).into_iter().flatten().flatten();
    let mut node: Vec<PathBuf> = versions.map(|entry| entry.path().join("bin")).collect();
    // The newest is most likely the one in use.
    node.sort();
    node.reverse();
    BELOW_HOME.iter().map(|below| home.join(below)).chain(node).chain(SHARED.iter().map(PathBuf::from)).collect()
}
