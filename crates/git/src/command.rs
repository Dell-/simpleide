//! How `git` is run. Opening a folder must not start a program the folder names (AR-31): a repository's own settings can
//! name filters, converters, a file monitor and the transport that fetches a missing object. Those of the user's own
//! settings (Git LFS, for one) go on working.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use crate::os::{is_installed, no_window};

/// What Git tells the programs it starts about its own repository (`git rev-parse --local-env-vars`, but for
/// `GIT_CONFIG_COUNT`, which only a user sets): a window started from a hook or as Git's editor would be shown that one.
pub(crate) const OTHER_REPOSITORY: [&str; 15] = [
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_CONFIG",
    "GIT_CONFIG_PARAMETERS",
    "GIT_DIR",
    "GIT_GRAFT_FILE",
    "GIT_IMPLICIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_INTERNAL_SUPER_PREFIX",
    "GIT_NO_REPLACE_OBJECTS",
    "GIT_OBJECT_DIRECTORY",
    "GIT_PREFIX",
    "GIT_REPLACE_REF_BASE",
    "GIT_SHALLOW_FILE",
    "GIT_WORK_TREE",
];

/// Why there is no answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failed {
    /// Git ended with an error, or there is no Git to run.
    Refused,
    /// Git did not end in time: nothing is known of what was asked.
    Stopped,
}

/// The longest wait for an answer about one file or about the repository.
pub(crate) const ANSWER: Duration = Duration::from_secs(15);
/// The longest wait for what goes through the working tree or the history.
pub(crate) const SEARCH: Duration = Duration::from_secs(120);

/// For what reads only the repository's objects and its index.
pub(crate) fn command(root: &Path) -> Result<Command, Failed> {
    if !is_installed() {
        return Err(Failed::Refused);
    }
    let mut command = Command::new("git");
    command.current_dir(root).args(["--no-optional-locks", "-c", "core.fsmonitor=false"]);
    for name in OTHER_REPOSITORY {
        command.env_remove(name);
    }
    // A partial clone would fetch what it lacks. Not every Git in use knows `GIT_NO_LAZY_FETCH`; for the others there is
    // no transport, no bundle to load before one is chosen, and no program to ask for a password.
    for setting in ["fetch.bundleURI=", "credential.helper=", "core.askPass="] {
        command.arg("-c").arg(setting);
    }
    command.env("GIT_NO_LAZY_FETCH", "1").env("GIT_ALLOW_PROTOCOL", "none").env("GIT_TERMINAL_PROMPT", "0");
    no_window(&mut command);
    Ok(command)
}

/// For what also reads files of the working tree, which pass through the filters of the settings. Refused when the
/// repository's filters cannot be switched off: then nothing is run.
pub(crate) fn working_tree_command(root: &Path) -> Result<Command, Failed> {
    let listed = output(root, &["config", "--list", "--show-scope", "--name-only", "-z"])?;
    let mut command = command(root)?;
    for setting in switched_off(&listed).ok_or(Failed::Refused)? {
        command.arg("-c").arg(setting);
    }
    Ok(command)
}

pub(crate) fn output(root: &Path, args: &[&str]) -> Result<Vec<u8>, Failed> {
    let mut command = command(root)?;
    command.args(args);
    run(command, &[], ANSWER)
}

/// What the command prints, once it has ended well. At the limit it is killed: a pipe in the place of a file, or a disk
/// that has gone, would hold it and this thread for good.
pub(crate) fn run(mut command: Command, input: &[u8], limit: Duration) -> Result<Vec<u8>, Failed> {
    command.stdin(if input.is_empty() { Stdio::null() } else { Stdio::piped() });
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|_| Failed::Refused)?;
    if let Some(mut stdin) = child.stdin.take() {
        let input = input.to_vec();
        thread::spawn(move || {
            let _ = stdin.write_all(&input);
        });
    }
    let mut stdout = child.stdout.take().ok_or(Failed::Refused)?;
    let (sender, printed) = mpsc::channel();
    // Not joined: a program that Git started may keep the pipe open after Git is gone.
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = sender.send(stdout.read_to_end(&mut bytes).map(|_| bytes));
    });
    let printed = printed.recv_timeout(limit);
    if printed.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|_| Failed::Refused)?;
    match printed {
        Err(_) => Err(Failed::Stopped),
        Ok(Ok(bytes)) if status.success() => Ok(bytes),
        Ok(_) => Err(Failed::Refused),
    }
}

/// `listed` holds a scope and a name in turn, each ended by a zero byte.
pub(crate) fn switched_off(listed: &[u8]) -> Option<Vec<String>> {
    let mut settings = Vec::new();
    let mut fields = listed.split(|byte| *byte == 0);
    while let (Some(scope), Some(name)) = (fields.next(), fields.next()) {
        if matches!(scope, b"system" | b"global" | b"command") {
            continue;
        }
        // The user's own Git LFS would run these.
        if name.to_ascii_lowercase().starts_with(b"lfs.extension.") {
            return None;
        }
        if !name.starts_with(b"filter.") {
            continue;
        }
        let name = std::str::from_utf8(name).ok()?;
        let (filter, _) = name.rsplit_once('.')?;
        // `-c` ends the name at the first "=": such a filter would stay on.
        if filter.contains('=') {
            return None;
        }
        for setting in ["clean=", "smudge=", "process=", "required=false"] {
            settings.push(format!("{filter}.{setting}"));
        }
    }
    Some(settings)
}
