//! Files and folders renamed inside the app: the tree announces each one, the views that show a
//! path observe the global and follow it.

use std::path::{Path, PathBuf};

use gpui_kit::{App, BorrowAppContext as _, Global};

/// Every rename so far, oldest first: `(from, to)`, both absolute.
#[derive(Default)]
pub struct Renames {
    pub log: Vec<(PathBuf, PathBuf)>,
}

impl Global for Renames {}

/// Records `from` → `to` and wakes the observers of `Renames`.
pub fn announce(from: PathBuf, to: PathBuf, cx: &mut App) {
    cx.default_global::<Renames>();
    cx.update_global::<Renames, _>(|renames, _| renames.log.push((from, to)));
}

/// Where `path` is after `from` became `to`: itself renamed, or inside a renamed folder; none when untouched.
pub fn moved(path: &Path, from: &Path, to: &Path) -> Option<PathBuf> {
    let rest = path.strip_prefix(from).ok()?;
    Some(if rest.as_os_str().is_empty() { to.to_path_buf() } else { to.join(rest) })
}

/// Folders a part asked to open a terminal in, newest last, each with the line to type there, if any; the window whose
/// folder holds one opens it as a new terminal tab.
#[derive(Default)]
pub struct TerminalHere {
    pub log: Vec<(PathBuf, Option<String>)>,
}

impl Global for TerminalHere {}

pub fn open_terminal_in(folder: PathBuf, line: Option<String>, cx: &mut App) {
    cx.default_global::<TerminalHere>();
    cx.update_global::<TerminalHere, _>(|here, _| here.log.push((folder, line)));
}
