//! Forgetting a session: the one place that removes Claude Code's files.

use std::fs;
use std::path::{Path, PathBuf};

use crate::home::ClaudeHome;
use crate::registry::{self, Known};
use crate::sessions::{is_candidate, slug};
use crate::threads;

/// Why a session was not forgotten (or not wholly).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ForgetError {
    /// `session` is not a UUID.
    NotAnId,
    /// A live registry entry names the session.
    Running,
    /// No candidate folder of `folder` holds `<id>.jsonl`.
    NotFound,
    /// Removing `path` failed; `left` are the paths of the session's table not removed (the thread files among them).
    Failed { path: PathBuf, left: Vec<PathBuf>, reason: String },
}

/// A path of the session's table: a file is removed as a file, a folder with what it holds.
struct Target {
    path: PathBuf,
    is_folder: bool,
}

fn file(path: PathBuf) -> Target {
    Target { path, is_folder: false }
}

fn folder(path: PathBuf) -> Target {
    Target { path, is_folder: true }
}

/// Removes the session's per-session table and its thread files and images folder under `app_home`.
/// Every path is built from the validated id and the name of a listed `projects/` folder, never from a file's text.
pub fn forget(
    home: &ClaudeHome,
    app_home: &Path,
    folder_open: &Path,
    session: &str,
    start_time: &dyn Fn(u32) -> Option<u64>,
) -> Result<(), ForgetError> {
    if !is_uuid(session) {
        return Err(ForgetError::NotAnId);
    }
    if registry::read(home, &Known::default(), start_time).entries.iter().any(|entry| entry.session == session) {
        return Err(ForgetError::Running);
    }
    let project = project_of(home, folder_open, session).ok_or(ForgetError::NotFound)?;
    delete_table(&session_targets(home, app_home, &project, session), false)
}

pub(crate) fn forget_transcript(
    home: &ClaudeHome,
    app_home: &Path,
    transcript: &Path,
    session: &str,
) -> Result<(), ForgetError> {
    let project = transcript.parent().ok_or(ForgetError::NotFound)?;
    let mut targets = session_targets(home, app_home, project, session);
    // Retain the discovery record until the other removals succeed so the same key can be retried.
    targets.rotate_left(1);
    delete_table(&targets, true)
}

fn session_targets(home: &ClaudeHome, app_home: &Path, project: &Path, session: &str) -> Vec<Target> {
    let name = project.file_name().and_then(|name| name.to_str()).unwrap_or_default();
    let mut table = vec![
        file(project.join(format!("{session}.jsonl"))),
        folder(project.join(session)),
        folder(home.dir().join("file-history").join(session)),
        folder(home.dir().join("session-env").join(session)),
    ];
    if let Some(temp) = home.temp() {
        table.push(folder(temp.join(name).join(session)));
    }
    table.push(file(threads::thread_file(app_home, session)));
    table.push(file(threads::lock_file(app_home, session)));
    table.push(folder(threads::images_dir(app_home, session)));
    table
}

fn delete_table(table: &[Target], strict: bool) -> Result<(), ForgetError> {
    for (index, target) in table.iter().enumerate() {
        if let Err(error) = remove(target, strict) {
            let left = table[index + 1..]
                .iter()
                .map(|target| target.path.clone())
                .filter(|path| path.symlink_metadata().is_ok())
                .collect();
            return Err(ForgetError::Failed { path: target.path.clone(), left, reason: error.to_string() });
        }
    }
    Ok(())
}

/// The `projects/` folder, a candidate of `folder_open`, that holds `<session>.jsonl`. A link in place of the
/// folder is never entered.
fn project_of(home: &ClaudeHome, folder_open: &Path, session: &str) -> Option<PathBuf> {
    let slug = slug(folder_open);
    let mut found: Vec<PathBuf> = fs::read_dir(home.dir().join("projects"))
        .ok()?
        .flatten()
        .filter(|entry| entry.file_name().to_str().is_some_and(|name| is_candidate(name, &slug)))
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
        .filter(|path| path.join(format!("{session}.jsonl")).symlink_metadata().is_ok())
        .collect();
    found.sort();
    found.into_iter().next()
}

/// A path that is not there is already forgotten; a link is removed as a link; a parent that is a link is not entered.
fn remove(target: &Target, strict: bool) -> std::io::Result<()> {
    let path = &target.path;
    if strict {
        for parent in path.ancestors().skip(1).filter(|parent| !parent.as_os_str().is_empty()) {
            match parent.symlink_metadata() {
                Ok(meta) if meta.is_dir() => {}
                Ok(_) => return Err(std::io::Error::other("linked or invalid session data directory")),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
                Err(error) => return Err(error),
            }
        }
    } else if path.parent().is_some_and(|parent| parent.symlink_metadata().is_ok_and(|meta| meta.is_symlink())) {
        return Ok(());
    }
    let meta = match path.symlink_metadata() {
        Ok(meta) => meta,
        Err(error) if strict && error.kind() != std::io::ErrorKind::NotFound => return Err(error),
        Err(_) => return Ok(()),
    };
    if target.is_folder && meta.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) }
}

/// `8-4-4-4-12` hexadecimal digits.
pub(crate) fn is_uuid(text: &str) -> bool {
    let groups: Vec<&str> = text.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(group, len)| group.len() == len && group.bytes().all(|byte| byte.is_ascii_hexdigit()))
}
