//! The notices of the project list.

use std::path::Path;

use crate::notices::display_path;
use crate::project_text::list_reason;
use crate::recent::RecentError;
use crate::{FolderError, Notice};

/// `file` is the list file, `kept` the kept copy's file name.
pub fn cannot_read_list(file: &Path, error: &RecentError, kept: &str, home: Option<&Path>) -> Notice {
    let path = display_path(file, home);
    let prefix = "Cannot read the recent projects list ";
    let before_kept = "The list starts empty. The old file is kept as ";
    Notice {
        id: 0,
        title: format!("{prefix}{path}: {}.", list_reason(error)),
        detail: format!("{before_kept}{kept}."),
        path: Some(prefix.len()..prefix.len() + path.len()),
        detail_path: Some(before_kept.len()..before_kept.len() + kept.len()),
    }
}

pub fn cannot_save_list(file: &Path, error: &RecentError, home: Option<&Path>) -> Notice {
    let path = display_path(file, home);
    let folder = file.parent().map(|parent| display_path(parent, home)).unwrap_or_default();
    let prefix = "Cannot save the recent projects list ";
    let before_folder = "The project is open, but the list does not change. Check that you can write to ";
    Notice {
        id: 0,
        title: format!("{prefix}{path}: {}.", list_reason(error)),
        detail: format!("{before_folder}{folder}."),
        path: Some(prefix.len()..prefix.len() + path.len()),
        detail_path: Some(before_folder.len()..before_folder.len() + folder.len()),
    }
}

/// The title for a folder that cannot be opened, with a line 2 of its own.
pub fn cannot_open_project(error: &FolderError, home: Option<&Path>) -> Notice {
    Notice {
        detail: "Choose another project, or a folder with Open Folder…".into(),
        ..Notice::cannot_open_folder(error, home)
    }
}

/// `reason` is what the system reported.
pub fn cannot_start_instance(path: &Path, reason: &str, home: Option<&Path>) -> Notice {
    let path = display_path(path, home);
    let reason = reason.trim_end_matches('.');
    let prefix = "Cannot open ";
    let before_path = "This window keeps its folder. Try again, or run simple-ide ";
    Notice {
        id: 0,
        title: format!("{prefix}{path} in a new window: {reason}."),
        detail: format!("{before_path}{path} from a terminal."),
        path: Some(prefix.len()..prefix.len() + path.len()),
        detail_path: Some(before_path.len()..before_path.len() + path.len()),
    }
}

#[cfg(test)]
mod tests;
