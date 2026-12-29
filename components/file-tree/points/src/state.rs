//! What a version control says of the files of the open folder.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use contract::{Point, PointId};

/// Picks the colour of the row's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateKind {
    Modified,
    Added,
    Deleted,
    Renamed,
    Conflicted,
    Untracked,
    Ignored,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowState {
    pub kind: StateKind,
    /// A line of the row's tooltip.
    pub words: &'static str,
}

/// All paths are relative to the open folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FolderState {
    pub paths: HashMap<PathBuf, RowState>,
    /// Each holds for the folder and everything below it; an empty path is the open folder.
    pub folders: HashMap<PathBuf, RowState>,
}

impl FolderState {
    pub fn of(&self, path: &Path) -> Option<RowState> {
        let folder = || path.ancestors().find_map(|folder| self.folders.get(folder));
        self.paths.get(path).or_else(folder).copied()
    }
}

/// The states of the rows. The tree reads them again every few seconds, less often when a read takes long.
#[derive(Clone, Copy)]
pub struct RowStates {
    /// Given the open folder, off the UI thread; it may start a program.
    pub read: fn(&Path) -> FolderState,
}

impl Point for RowStates {
    const ID: PointId = PointId { host: "file-tree", name: "row-states" };
    type Contribution = RowStates;
}
