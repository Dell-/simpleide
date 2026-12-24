//! The install of a build: check a copy of the build, keep the previous build, swap, write the manifest.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{self, Child, Command, Stdio};
use std::thread;
use std::time::Instant;

use crate::manifest::{Executable, published_name};
use crate::scan::check_file;
use crate::undo::Undo;
use crate::{Build, Install, Manifest, POLL, is_helper_name, os};

#[derive(Debug, PartialEq, Eq)]
pub enum InstallError {
    /// A write failed; nothing is changed.
    Write { path: PathBuf, kind: io::ErrorKind },
    /// The build is missing, of the wrong size, does not run or reports another version.
    Check(String),
    /// A `--version`, of the build or of an installed file, did not answer in time.
    Timeout,
    /// The install failed and these files could not be put back, so the folder may hold files of two builds.
    Mixed(Vec<PathBuf>),
}

enum VersionCall {
    Failed(String),
    TimedOut,
}

impl From<VersionCall> for InstallError {
    fn from(call: VersionCall) -> InstallError {
        match call {
            VersionCall::Failed(reason) => InstallError::Check(reason),
            VersionCall::TimedOut => InstallError::Timeout,
        }
    }
}

/// Checks a copy of each file of `build`, keeps the previous build, renames the copies in (the helpers, then the
/// program) and writes `D/manifest`. Starts nothing.
pub fn install_build(install: &Install, build: &Build, deadline: Instant) -> Result<(), InstallError> {
    let manifest = fs::read_to_string(&build.manifest)
        .map_err(|error| InstallError::Check(format!("{}: {error}", build.manifest.display())))
        .and_then(|text| Manifest::parse(&text).map_err(|error| InstallError::Check(format!("{error}"))))?;
    let executables = manifest.executables();
    // The program's file is the one the scan found; a helper's name in `updates/` follows from this reading.
    let source = |name: &str| {
        if manifest.helpers.iter().any(|helper| helper.name == name) {
            install.updates().join(published_name(name, &manifest.version))
        } else {
            build.binary.clone()
        }
    };
    for executable in &executables {
        check_file(&source(executable.name), executable.size).map_err(InstallError::Check)?;
    }

    let staged = |name: &str| install.state().join(os::program_file(&format!(".{name}.new-{}", process::id())));
    let done = executables
        .iter()
        .try_for_each(|executable| stage(&source(executable.name), &staged(executable.name), executable, deadline))
        .and_then(|()| swap(install, &manifest, &staged, deadline));
    if done.is_err() {
        for executable in &executables {
            let _ = fs::remove_file(staged(executable.name));
        }
    }
    done
}

fn write_error(path: &Path, error: io::Error) -> InstallError {
    InstallError::Write { path: path.into(), kind: error.kind() }
}

/// Copies a file of the build beside its target and runs the copy with `--version`.
fn stage(source: &Path, staged: &Path, executable: &Executable, deadline: Instant) -> Result<(), InstallError> {
    fs::copy(source, staged).map_err(|error| write_error(staged, error))?;
    os::make_executable(staged).map_err(|error| write_error(staged, error))?;
    let printed = run_version(staged, deadline)?;
    if printed.trim_end() != executable.version_line {
        let (printed, expected) = (printed.trim_end(), &executable.version_line);
        return Err(InstallError::Check(format!("the build prints `{printed}`, not `{expected}`")));
    }
    Ok(())
}

/// Whether `path` is the file a manifest names: its size and its version line, as two builds often differ in nothing
/// but that line. No answer by `deadline` is an error: it does not say which build the file is of.
pub(crate) fn is_the_named(path: &Path, executable: &Executable, deadline: Instant) -> Result<bool, InstallError> {
    if check_file(path, executable.size).is_err() {
        return Ok(false);
    }
    match run_version(path, deadline) {
        Ok(printed) => Ok(printed.trim_end() == executable.version_line),
        Err(VersionCall::Failed(_)) => Ok(false),
        Err(call @ VersionCall::TimedOut) => Err(call.into()),
    }
}

/// A fork in another thread while the copy was written can make the exec fail with "Text file busy": that
/// clears in moments, so try again until the deadline.
fn spawn_version(program: &Path, deadline: Instant) -> io::Result<Child> {
    loop {
        let spawned = Command::new(program)
            .arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        match spawned {
            Err(error) if error.kind() == io::ErrorKind::ExecutableFileBusy && Instant::now() < deadline => {
                thread::sleep(POLL);
            }
            other => return other,
        }
    }
}

fn run_version(program: &Path, deadline: Instant) -> Result<String, VersionCall> {
    let failed = |error: io::Error| VersionCall::Failed(format!("--version: {error}"));
    let mut child = spawn_version(program, deadline).map_err(failed)?;
    loop {
        match child.try_wait().map_err(failed)? {
            Some(status) if status.success() => {
                let mut printed = String::new();
                let stdout = child.stdout.as_mut().expect("stdout is piped");
                stdout.read_to_string(&mut printed).map_err(failed)?;
                return Ok(printed);
            }
            Some(status) => return Err(VersionCall::Failed(format!("--version ended with {status}"))),
            None if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(VersionCall::TimedOut);
            }
            None => thread::sleep(POLL),
        }
    }
}

/// What an install does to the previous build: `D/manifest.previous` becomes the installed manifest, the files that
/// manifest names become `.previous`, so that all of them describe one build. A file that is not the named one (an
/// interrupted install) leaves the `.previous` there is.
#[derive(Default)]
struct Keep {
    /// Installed files that become `.previous`.
    names: Vec<String>,
    /// `.previous` files of helpers the installed manifest does not name.
    stale: Vec<PathBuf>,
}

impl Keep {
    fn of(install: &Install, deadline: Instant) -> Result<Keep, InstallError> {
        let installed = fs::read_to_string(install.manifest()).ok().and_then(|text| Manifest::parse(&text).ok());
        let Some(installed) = installed else { return Ok(Keep::default()) };
        let mut names = Vec::new();
        for executable in installed.executables() {
            if is_the_named(&install.file_of(executable.name), &executable, deadline)? {
                names.push(executable.name.to_string());
            }
        }
        let entries = fs::read_dir(install.state()).into_iter().flatten().flatten();
        let stale = entries
            .filter(|entry| {
                let file_name = entry.file_name();
                let name = file_name.to_str().and_then(|name| name.strip_suffix(".previous"));
                name.is_some_and(|name| {
                    is_helper_name(name) && installed.helpers.iter().all(|helper| helper.name != name)
                })
            })
            .map(|entry| entry.path())
            .collect();
        Ok(Keep { names, stale })
    }
}

/// Renames the checked copies over the installed files and writes the manifest; a failure leaves every file as it was,
/// or says which of them could not be put back.
fn swap(
    install: &Install,
    manifest: &Manifest,
    staged: &dyn Fn(&str) -> PathBuf,
    deadline: Instant,
) -> Result<(), InstallError> {
    let keep = Keep::of(install, deadline)?;
    let executables = manifest.executables();
    let mut changed = vec![install.manifest(), install.previous_manifest()];
    changed.extend(executables.iter().map(|executable| install.file_of(executable.name)));
    changed.extend(keep.names.iter().map(|name| install.previous_of(name)));
    changed.extend(keep.stale.iter().cloned());
    let undo = Undo::save(changed).map_err(|(path, error)| write_error(&path, error))?;
    let Err(error) = replace(install, manifest, &keep, staged) else {
        undo.discard();
        return Ok(());
    };
    let left = undo.restore();
    Err(if left.is_empty() { error } else { InstallError::Mixed(left) })
}

fn replace(
    install: &Install,
    manifest: &Manifest,
    keep: &Keep,
    staged: &dyn Fn(&str) -> PathBuf,
) -> Result<(), InstallError> {
    let link = |from: PathBuf, to: PathBuf| os::link_over(&from, &to).map_err(|error| write_error(&to, error));
    if install.manifest().exists() {
        link(install.manifest(), install.previous_manifest())?;
    }
    for name in &keep.names {
        link(install.file_of(name), install.previous_of(name))?;
    }
    for path in &keep.stale {
        fs::remove_file(path).map_err(|error| write_error(path, error))?;
    }
    for executable in manifest.executables() {
        let target = install.file_of(executable.name);
        os::replace(&staged(executable.name), &target).map_err(|error| write_error(&target, error))?;
    }

    let installed = Manifest { binary: "simple-ide".into(), ..manifest.clone() };
    let temporary = install.state().join(format!(".manifest.new-{}", process::id()));
    let written = fs::write(&temporary, installed.write()).and_then(|()| fs::rename(&temporary, install.manifest()));
    written.map_err(|error| {
        let _ = fs::remove_file(&temporary);
        write_error(&install.manifest(), error)
    })
}

impl std::fmt::Display for InstallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            InstallError::Write { path, kind } => write!(f, "cannot write {}: {kind}", path.display()),
            InstallError::Check(reason) => f.write_str(reason),
            InstallError::Timeout => f.write_str("no answer to --version in time"),
            InstallError::Mixed(left) => {
                f.write_str("the install may hold files of two builds, not put back:")?;
                left.iter().try_for_each(|path| write!(f, " {}", path.display()))
            }
        }
    }
}

impl std::error::Error for InstallError {}
