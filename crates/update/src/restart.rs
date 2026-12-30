//! Starts the installed build in place of the running one; puts the previous build back when the new one does not start.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::Path;
use std::process::{self, Child, ExitStatus};
use std::thread;
use std::time::Instant;

use crate::install_build::is_the_named;
use crate::{Install, Manifest, POLL, RestartRequest, RunningCopy, STEP_LIMIT, Version, os};

#[derive(Debug, PartialEq, Eq)]
pub enum RestartCause {
    Spawn(String),
    Exited(String),
    Timeout,
}

#[derive(Debug, PartialEq, Eq)]
pub enum PutBack {
    NotNeeded,
    Done,
    Failed(String),
}

#[derive(Debug, PartialEq, Eq)]
pub struct RestartError {
    pub cause: RestartCause,
    pub put_back: PutBack,
}

/// Starts the installed program with the restart file and `folder`; waits until the new window is up (the file
/// is gone), it fails, or `deadline`. Success hands back the started process. On a failure the previous program is put
/// back only when `D/manifest.previous` names `own`: this window runs the build the failed one replaced.
pub fn restart(
    install: &Install,
    request: &RestartRequest,
    record: Option<&str>,
    folder: Option<&Path>,
    own: &Version,
    start: &dyn Fn(&Path, &[OsString]) -> io::Result<Child>,
    deadline: Instant,
) -> Result<Child, RestartError> {
    let request = RestartRequest { record: record.map(str::to_owned), ..request.clone() };
    launch(&install.binary(), &install.restarts(), &request, folder, start, deadline)
        .map_err(|cause| RestartError { cause, put_back: put_back(install, own) })
}

impl RunningCopy {
    /// Starts this copy's program again, as `restart` does. `restarts`: the folder of the restart file for a copy that is
    /// not the installed one; there nothing is put back.
    pub fn restart(
        &self,
        restarts: &Path,
        request: &RestartRequest,
        folder: Option<&Path>,
        own: &Version,
        start: &dyn Fn(&Path, &[OsString]) -> io::Result<Child>,
        deadline: Instant,
    ) -> Result<Child, RestartError> {
        match self.installed() {
            Some(install) => restart(install, request, request.record.as_deref(), folder, own, start, deadline),
            None => launch(self.program(), restarts, request, folder, start, deadline)
                .map_err(|cause| RestartError { cause, put_back: PutBack::NotNeeded }),
        }
    }
}

/// One start of `program` with a restart file in `restarts`, which is gone at the return.
fn launch(
    program: &Path,
    restarts: &Path,
    request: &RestartRequest,
    folder: Option<&Path>,
    start: &dyn Fn(&Path, &[OsString]) -> io::Result<Child>,
    deadline: Instant,
) -> Result<Child, RestartCause> {
    let restart_file = restarts.join(process::id().to_string());
    fs::create_dir_all(restarts)
        .and_then(|()| request.write(&restart_file))
        .map_err(|error| RestartCause::Spawn(format!("{}: {error}", restart_file.display())))?;
    let mut args = vec![OsString::from("--restart-file"), restart_file.as_os_str().to_owned()];
    args.extend(folder.map(|folder| folder.as_os_str().to_owned()));
    let outcome = start(program, &args)
        .map_err(|error| RestartCause::Spawn(error.to_string()))
        .and_then(|child| wait_until_up(child, &restart_file, deadline));
    let _ = fs::remove_file(&restart_file);
    outcome
}

fn wait_until_up(mut child: Child, restart_file: &Path, deadline: Instant) -> Result<Child, RestartCause> {
    loop {
        // Not `exists`: it also answers "no" for a look that failed.
        if matches!(restart_file.try_exists(), Ok(false)) {
            return Ok(child);
        }
        let waited = child.try_wait();
        let end = || {
            let _ = child.kill();
            let _ = child.wait();
        };
        if let Some(outcome) = decide(restart_file, waited, Instant::now() >= deadline, end) {
            return outcome.map(|()| child);
        }
        thread::sleep(POLL);
    }
}

/// One look at the child; `None`: it is still awaited. A failure stands only if this window can still remove the
/// restart file: a file already gone was taken by the new window, which then has committed and is left alone.
fn decide(
    restart_file: &Path,
    waited: io::Result<Option<ExitStatus>>,
    overdue: bool,
    end: impl FnOnce(),
) -> Option<Result<(), RestartCause>> {
    let cause = match waited {
        Ok(Some(status)) => RestartCause::Exited(status.to_string()),
        Ok(None) if overdue => RestartCause::Timeout,
        Ok(None) => return None,
        Err(error) => RestartCause::Exited(error.to_string()),
    };
    match fs::remove_file(restart_file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Some(Ok(())),
        _ => {
            end();
            Some(Err(cause))
        }
    }
}

fn put_back(install: &Install, own: &Version) -> PutBack {
    let previous = fs::read_to_string(install.previous_manifest()).ok().and_then(|text| Manifest::parse(&text).ok());
    let Some(previous) = previous.filter(|previous| previous.version == *own) else {
        return PutBack::NotNeeded;
    };
    let executables = previous.executables();
    // All of them before the first change: files of two builds must never be put together.
    for executable in &executables {
        let kept = install.previous_of(executable.name);
        if !matches!(is_the_named(&kept, executable, Instant::now() + STEP_LIMIT), Ok(true)) {
            return PutBack::Failed(format!("{} is not the file of build {own}", kept.display()));
        }
    }
    let restored = executables
        .iter()
        .try_for_each(|executable| {
            os::link_over(&install.previous_of(executable.name), &install.file_of(executable.name))
        })
        .and_then(|()| os::link_over(&install.previous_manifest(), &install.manifest()));
    match restored {
        Ok(()) => PutBack::Done,
        Err(error) => PutBack::Failed(error.to_string()),
    }
}

impl std::fmt::Display for RestartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.cause {
            RestartCause::Spawn(reason) => write!(f, "cannot start the new process: {reason}")?,
            RestartCause::Exited(reason) => write!(f, "the new process ended: {reason}")?,
            RestartCause::Timeout => f.write_str("the new window did not come up in time")?,
        }
        match &self.put_back {
            PutBack::Failed(reason) => write!(f, "; the previous build was not put back: {reason}"),
            PutBack::NotNeeded | PutBack::Done => Ok(()),
        }
    }
}

impl std::error::Error for RestartError {}

#[cfg(test)]
#[path = "restart_tests.rs"]
mod restart_tests;
