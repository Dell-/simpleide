//! Git's working-tree and index status for the paths in the open folder.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::command::{SEARCH, output, run, working_tree_command};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Modified,
    Added,
    Deleted,
    Renamed,
    Conflicted,
    Untracked,
    Ignored,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Statuses {
    entries: HashMap<PathBuf, Status>,
    directories: HashMap<PathBuf, Status>,
}

impl Statuses {
    /// Runs off the UI thread. A folder outside a worktree or without Git has no statuses.
    pub fn read(root: &Path) -> Self {
        let Ok(prefix) = output(root, &["rev-parse", "--show-prefix"]) else {
            return Self::default();
        };
        let prefix = crate::os::prefix(&prefix);
        let Ok(listed) = working_tree_command(root).and_then(|mut command| {
            // A submodule is read by a Git of its own, with that submodule's settings: only its commit is compared.
            command.args(["status", "--porcelain=v1", "-z", "--untracked-files=normal", "--ignored=matching"]);
            command.args(["--renames", "--ignore-submodules=dirty", "--", "."]);
            run(command, &[], SEARCH)
        }) else {
            return Self::default();
        };

        let mut changes = Self::default();
        let mut records = listed.split(|byte| *byte == 0);
        while let Some(record) = records.next() {
            let [index, worktree, b' ', path @ ..] = record else { continue };
            if matches!(index, b'R' | b'C') || matches!(worktree, b'R' | b'C') {
                // With -z the first path is the destination, followed by the source.
                records.next();
            }
            let Some(status) = decode_status(*index, *worktree) else { continue };
            if path.ends_with(b"/") && prefix.starts_with(path) {
                // An ignored directory can be above the open folder.
                changes.directories.insert(PathBuf::new(), status);
                continue;
            }
            // Porcelain paths are always relative to the repository, even from an open subfolder.
            let Some(path) = path.strip_prefix(prefix) else { continue };
            // The tree uses lossy display names when listing non-UTF-8 paths.
            let path = String::from_utf8_lossy(path);
            if let Some(directory) = path.strip_suffix('/') {
                changes.directories.insert(PathBuf::from(directory), status);
            } else {
                changes.entries.insert(PathBuf::from(path.as_ref()), status);
            }
        }
        changes
    }

    /// The states of single paths, and those of folders, which hold for everything below them.
    pub fn into_parts(self) -> (HashMap<PathBuf, Status>, HashMap<PathBuf, Status>) {
        (self.entries, self.directories)
    }

    pub fn for_path(&self, path: &Path) -> Option<Status> {
        self.entries.get(path).copied().or_else(|| {
            // Git can collapse untracked and ignored directories into one record.
            path.ancestors().find_map(|directory| self.directories.get(directory).copied())
        })
    }
}

fn decode_status(index: u8, worktree: u8) -> Option<Status> {
    let code = [index, worktree];
    Some(match &code {
        b"??" => Status::Untracked,
        b"!!" => Status::Ignored,
        b"DD" | b"AU" | b"UD" | b"UA" | b"DU" | b"AA" | b"UU" => Status::Conflicted,
        _ if code.contains(&b'D') => Status::Deleted,
        _ if code.contains(&b'R') => Status::Renamed,
        _ if code.contains(&b'A') || code.contains(&b'C') => Status::Added,
        _ if code.contains(&b'M') || code.contains(&b'T') => Status::Modified,
        _ => return None,
    })
}
