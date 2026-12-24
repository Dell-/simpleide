//! Starts the installed build in place of the running one; puts the previous build back when the new one does not start.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::Path;
use std::process::{self, Child};
use std::thread;
use std::time::Instant;

use crate::install_build::is_the_named;
use crate::{Install, Manifest, POLL, RestartRequest, STEP_LIMIT, Version, os};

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
/// is gone), it fails, or `deadline`. On a failure the previous program is put back only when
/// `D/manifest.previous` names `own`: this window runs the build the failed one replaced.
pub fn restart(
    install: &Install,
    request: &RestartRequest,
    folder: Option<&Path>,
    own: &Version,
    start: &dyn Fn(&Path, &[OsString]) -> io::Result<Child>,
    deadline: Instant,
) -> Result<(), RestartError> {
    let restart_file = install.restarts().join(process::id().to_string());
    let outcome = launch(install, &restart_file, request, folder, start, deadline);
    let _ = fs::remove_file(&restart_file);
    outcome.map_err(|cause| RestartError { cause, put_back: put_back(install, own) })
}

fn launch(
    install: &Install,
    restart_file: &Path,
    request: &RestartRequest,
    folder: Option<&Path>,
    start: &dyn Fn(&Path, &[OsString]) -> io::Result<Child>,
    deadline: Instant,
) -> Result<(), RestartCause> {
    fs::create_dir_all(install.restarts())
        .and_then(|()| request.write(restart_file))
        .map_err(|error| RestartCause::Spawn(format!("{}: {error}", restart_file.display())))?;
    let mut args = vec![OsString::from("--restart-file"), restart_file.as_os_str().to_owned()];
    args.extend(folder.map(|folder| folder.as_os_str().to_owned()));
    let child = start(&install.binary(), &args).map_err(|error| RestartCause::Spawn(error.to_string()))?;
    wait_until_up(child, restart_file, deadline)
}

fn wait_until_up(mut child: Child, restart_file: &Path, deadline: Instant) -> Result<(), RestartCause> {
    loop {
        if !restart_file.exists() {
            return Ok(());
        }
        match child.try_wait() {
            // It may have removed the file and ended between the two checks.
            Ok(Some(_)) if !restart_file.exists() => return Ok(()),
            Ok(Some(status)) => return Err(RestartCause::Exited(status.to_string())),
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(RestartCause::Timeout);
            }
            Ok(None) => thread::sleep(POLL),
            Err(error) => return Err(RestartCause::Exited(error.to_string())),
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
            os::link_over(&install.previous_of(executable.name), &install.dir().join(executable.name))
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
