//! The Git component: the state of the files in the File tree, the changed lines and Git Blame in the Editor. Git itself
//! is the crate `git`. Only `COMPONENT` is public.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use contract::{Component, Contributes, Point, Start};
use editor_points::{Attribution, BlameSpan, FileHistory, Version};
use file_tree_points::{FolderState, RowState, RowStates, StateKind};
use git::{FileHead, Status, Statuses, text};
use gpui_kit::component::IconName;

/// The descriptor the composition list names.
pub const COMPONENT: Component = Component {
    id: "git",
    name: "Git",
    icon: IconName::FolderOpen,
    written_for: 13,
    can_run: None,
    keeps: None,
    requires: &[],
    replaces: None,
    contributes: &[
        Contributes { point: RowStates::ID, what: "File tree: the Git state of the files" },
        Contributes { point: FileHistory::ID, what: "Editor: the lines changed since the commit, and Git Blame" },
    ],
    start,
};

fn start(start: &mut Start) {
    start.contribute::<RowStates>(RowStates { read: folder_state });
    start.contribute::<FileHistory>(FileHistory {
        blame_label: text::BLAME,
        blame_loading: text::BLAME_LOADING,
        version,
        read,
        revision: |path| git::blame_revision(path).map_err(text::no_blame),
        blame,
    });
}

fn folder_state(folder: &Path) -> FolderState {
    let (paths, folders) = Statuses::read(folder).into_parts();
    let states = |found: HashMap<PathBuf, Status>| found.into_iter().map(|(path, status)| (path, state(status))).collect();
    FolderState { paths: states(paths), folders: states(folders) }
}

fn state(status: Status) -> RowState {
    let kind = match status {
        Status::Modified => StateKind::Modified,
        Status::Added => StateKind::Added,
        Status::Deleted => StateKind::Deleted,
        Status::Renamed => StateKind::Renamed,
        Status::Conflicted => StateKind::Conflicted,
        Status::Untracked => StateKind::Untracked,
        Status::Ignored => StateKind::Ignored,
    };
    RowState { kind, words: text::status(status) }
}

fn version(path: &Path) -> Option<Version> {
    FileHead::find(path).map(|head| match head {
        FileHead::Blob(object) => Version::Committed(object),
        FileHead::Added => Version::Added(text::NOT_COMMITTED),
    })
}

fn read(path: &Path, version: &str, limit: u64) -> Option<Vec<u8>> {
    FileHead::Blob(version.to_string()).read(path, limit)
}

fn blame(path: &Path, content: &[u8]) -> Result<Vec<BlameSpan>, &'static str> {
    // The lines of one commit go on sharing one value.
    let mut known: HashMap<*const git::Attribution, Arc<Attribution>> = HashMap::new();
    let spans = git::blame(path, content).map_err(text::no_blame)?;
    let shown = spans.iter().map(|span| BlameSpan {
        rows: span.rows.clone(),
        attribution: span.attribution.as_ref().map(|by| {
            let made = || Arc::new(Attribution { author: by.author.clone(), date: by.date.clone() });
            known.entry(Arc::as_ptr(by)).or_insert_with(made).clone()
        }),
    });
    Ok(shown.collect())
}
