//! The folder tree of the open folder: listing, order and expand state. No UI code.

mod disk;
mod file_type;
mod hidden;
mod kept;
mod model;
pub mod ops;
mod os;
mod reading;
mod sort;
mod text;

pub use disk::{FolderWatch, WatchError, below_linked_folder, list_directory, list_directory_counting};
pub use file_type::{FILE_TYPES, FileType, file_type};
pub use hidden::{Hidden, HiddenBy, HideList, HideRow, HideRules, Rule, RuleFault};
pub use kept::{KEPT_BYTES, read_kept, write_kept};
pub use os::{SYSTEM_HIDES, is_system_hidden_name};
pub use model::{FileTree, LoadOutcome, LoadRequest, LoadState, Message, Reveal, Row};
pub use reading::Reading;
use sort::sort_entries;
pub use text::{
    EMPTY_FOLDER, broken_link_tooltip, cannot_read, link_tooltip, not_built, only_hidden, reading_folder,
};

use std::path::PathBuf;

/// A path relative to the open folder; the folder itself is the empty path.
pub type RelPath = PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Folder,
    LinkToFile,
    LinkToFolder,
    BrokenLink,
}

impl EntryKind {
    /// Folders and links to folders can be expanded and sort first.
    pub fn is_folder(self) -> bool {
        matches!(self, EntryKind::Folder | EntryKind::LinkToFolder)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub kind: EntryKind,
    /// Where a link points, as the link says it; None for everything else.
    pub target: Option<String>,
    /// The system hides it: a dot in front of the name, or the attribute on Windows.
    pub system_hidden: bool,
}

/// What the disk says changed, relative to the open folder; absolute for `FolderWatch::start_folders`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum DiskChange {
    /// The entries of this directory changed (the open folder itself is the empty path).
    Dir(RelPath),
    /// Events were lost or not understood: every loaded directory must be listed again.
    Rescan,
}

/// A directory could not be listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListError {
    pub path: PathBuf,
    pub kind: std::io::ErrorKind,
}

impl std::fmt::Display for ListError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "cannot list {}: {}", self.path.display(), self.kind)
    }
}

impl std::error::Error for ListError {}
