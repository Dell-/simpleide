//! The one question to the user's shell: which `PATH` it has after its start files.

use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::time::{Duration, SystemTime};

use super::{System, shell_start};
use crate::os;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AskedPath {
    Answered(OsString),
    /// Not started in time, no answer by the bound, or no line after the marker.
    NoAnswer,
    /// This system has no such question, or `env` has no absolute `HOME`.
    NotAsked,
}

/// The folder the shell of `system` is asked in; none where no shell is asked.
pub fn shell_home(system: System, home: Option<&OsStr>) -> Option<&Path> {
    home.map(Path::new).filter(|home| system != System::Windows && home.is_absolute())
}

/// Starts `shell` once, as a terminal does, and reads the `PATH` it has after its start files. Blocks for at most
/// `bound`: the caller gives it a thread of its own. What still runs of the shell's session is left alone until the
/// bound and then ended, on another thread. `env` is the whole environment of the shell: nothing is inherited.
pub fn path_of_shell(shell: &str, env: &[(OsString, OsString)], bound: Duration) -> AskedPath {
    // Without a home bash takes it from the password file and runs the start files found there.
    let home = env.iter().rev().find(|(name, _)| name == "HOME").map(|(_, value)| value.as_os_str());
    let Some(home) = shell_home(System::running(), home) else { return AskedPath::NotAsked };
    let terminal = shell_start(shell, &[]).env;
    // These keep a start file from updating itself or from moving into a multiplexer, and let it tell this start apart.
    let quiet = [
        ("DISABLE_AUTO_UPDATE", "true"),
        ("ZSH_TMUX_AUTOSTART", "false"),
        ("SIMPLE_IDE_RESOLVING_ENVIRONMENT", "1"),
    ];
    let own = terminal.iter().map(|(name, value)| (name.as_str(), value.as_str())).chain(quiet);
    let mut variables = env.to_vec();
    variables.extend(own.map(|(name, value)| (name.into(), value.into())));
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    let marker = format!("path-{}-{}", std::process::id(), now.as_nanos());
    // One command for the shell, so that what a start file has it print before each command (a `DEBUG` trap) comes
    // before the first mark. Another line between the two marks (a job) cannot be told from the `PATH`.
    let line = format!("/bin/sh -c 'echo {marker}; /usr/bin/printenv PATH; echo {marker}-end'");
    os::ask_path(shell, &line, &variables, home, [&format!("{marker}\n"), &format!("{marker}-end\n")], bound)
}

/// The shell a Unix terminal starts for these variables: `SHELL`, else `/bin/sh`.
pub fn shell_of(var: &dyn Fn(&str) -> Option<OsString>) -> String {
    os::shell_or_default(var("SHELL"))
}
