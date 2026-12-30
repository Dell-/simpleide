//! The notices of the project list.

use std::path::Path;

use crate::notices::display_path;
use crate::project_text::list_reason;
use crate::recent::RecentError;
use crate::side::{self, SIDE_FOLDER, SideError};
use crate::{FolderError, Notice, arrived_text, signed};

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

/// The user's own file of the components switched off.
pub fn cannot_read_components(file: &Path, reason: &str, home: Option<&Path>) -> Notice {
    let path = display_path(file, home);
    let prefix = "Cannot read the component settings ";
    Notice {
        id: 0,
        title: format!("{prefix}{path}: {reason}."),
        detail: "Every component is on for now. The file is left as it is until you change a switch.".into(),
        path: Some(prefix.len()..prefix.len() + path.len()),
        detail_path: None,
    }
}

/// The program's own folder is there but cannot be had, so no choice in it is read.
pub fn cannot_use_app_home(folder: &Path, reason: &str, home: Option<&Path>) -> Notice {
    let path = display_path(folder, home);
    let prefix = "Cannot use the folder ";
    Notice {
        id: 0,
        title: format!("{prefix}{path}: {reason}."),
        detail: "Every component is on for now.".into(),
        path: Some(prefix.len()..prefix.len() + path.len()),
        detail_path: None,
    }
}

pub fn cannot_read_keys(file: &Path, reason: &str, home: Option<&Path>) -> Notice {
    let path = display_path(file, home);
    let prefix = "Cannot read the keyboard shortcuts ";
    Notice {
        id: 0,
        title: format!("{prefix}{path}: {reason}."),
        detail: "The default keys are used. The file is left as it is until you change a shortcut in Settings.".into(),
        path: Some(prefix.len()..prefix.len() + path.len()),
        detail_path: None,
    }
}

pub fn cannot_save_keys(file: &Path, reason: &str, home: Option<&Path>) -> Notice {
    let path = display_path(file, home);
    // For a project's file the folder to check is the project's, not its `.side`.
    let folder = file.ancestors().skip(1).find(|folder| !folder.ends_with(SIDE_FOLDER));
    let folder = folder.map(|folder| display_path(folder, home)).unwrap_or_default();
    let prefix = "Cannot save the keyboard shortcuts ";
    let before_folder = "The change is taken back. Check that you can write to ";
    Notice {
        id: 0,
        title: format!("{prefix}{path}: {reason}."),
        detail: format!("{before_folder}{folder}."),
        path: Some(prefix.len()..prefix.len() + path.len()),
        detail_path: Some(before_folder.len()..before_folder.len() + folder.len()),
    }
}

pub fn cannot_read_project_keys(project: &Path, reason: &str, home: Option<&Path>) -> Notice {
    Notice {
        detail: "The project uses the global keys. The file is left as it is until you change one of its shortcuts in \
                 Settings."
            .into(),
        ..cannot_read_keys(&side::side_folder(project).join(side::KEYS), reason, home)
    }
}

/// A file of the project's `.side` that cannot be read.
pub fn cannot_read_settings(file: &Path, reason: &str, home: Option<&Path>) -> Notice {
    let path = display_path(file, home);
    let prefix = "Cannot read the project settings ";
    Notice {
        id: 0,
        title: format!("{prefix}{path}: {reason}."),
        detail: "The project opens with the default layout. The file is left as it is until you change the layout.".into(),
        path: Some(prefix.len()..prefix.len() + path.len()),
        detail_path: None,
    }
}

/// `project` is the open folder.
pub fn cannot_save_layout(project: &Path, error: &SideError, home: Option<&Path>) -> Notice {
    let path = display_path(error.path(), home);
    let folder = display_path(project, home);
    let prefix = "Cannot save the layout in ";
    let before_folder = "The project works as usual, but its layout is not kept. Check that you can write to ";
    Notice {
        id: 0,
        title: format!("{prefix}{path}: {}.", error.reason()),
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

pub fn cannot_use_settings(error: &SideError, home: Option<&Path>) -> Notice {
    let path = display_path(error.path(), home);
    let folder = error.path().parent().map(|parent| display_path(parent, home)).unwrap_or_default();
    let verb = if matches!(error, SideError::Write { .. }) { "save" } else { "read" };
    let what = if signed::is_key_file(error.path()) { "installation key" } else { "list of known settings" };
    let prefix = format!("Cannot {verb} the {what} ");
    let before_folder =
        "Until then settings kept in projects are not used and not saved. Check that you can read and write ";
    Notice {
        id: 0,
        title: format!("{prefix}{path}: {}.", error.reason()),
        detail: format!("{before_folder}{folder}."),
        path: Some(prefix.len()..prefix.len() + path.len()),
        detail_path: Some(before_folder.len()..before_folder.len() + folder.len()),
    }
}

pub fn cannot_check_settings(project: &Path, error: &SideError) -> Notice {
    // The names under `.side` are a stranger's text.
    let inside = error.path().strip_prefix(side::side_folder(project)).unwrap_or(Path::new(""));
    let path = match signed::shown_name(&inside.to_string_lossy()) {
        name if name.is_empty() => SIDE_FOLDER.to_string(),
        name => format!("{SIDE_FOLDER}/{name}"),
    };
    let (prefix, detail) = match error {
        SideError::TooMuch { .. } => (
            "Cannot check all files in ",
            "Shortcuts, panels and open folders are checked. Nothing else there is used. Remove what does not \
             belong there.",
        ),
        _ => ("Cannot check ", "It is not used. The project's other settings are not affected."),
    };
    Notice {
        id: 0,
        title: format!("{prefix}{path}: {}.", error.reason()),
        detail: detail.into(),
        path: Some(prefix.len()..prefix.len() + path.len()),
        detail_path: None,
    }
}

/// `gone` are the files of `.side` that were in use and are deleted.
pub fn settings_gone(project: &Path, gone: &[&str]) -> Notice {
    let prefix = format!("Settings of {} are gone: ", arrived_text::project_name(project));
    let paths: Vec<String> = gone.iter().map(|concern| format!("{SIDE_FOLDER}/{concern}")).collect();
    let (paths, verb, path) = match paths.split_last() {
        Some((last, rest)) if !rest.is_empty() => (format!("{} and {last}", rest.join(", ")), "were", None),
        _ => {
            let paths = paths.concat();
            let range = prefix.len()..prefix.len() + paths.len();
            (paths, "was", Some(range))
        }
    };
    Notice {
        id: 0,
        title: format!("{prefix}{paths} {verb} deleted."),
        detail: "The defaults are in use again.".into(),
        path,
        detail_path: None,
    }
}

/// The keys file of `project` was deleted while the window has keys from it.
pub fn keys_gone(project: &Path) -> Notice {
    Notice {
        detail: "This window still uses them. Restore Settings writes the file again.".into(),
        ..settings_gone(project, &[side::KEYS])
    }
}

/// This window wrote `concern` again after it was deleted.
pub fn settings_restored(project: &Path, concern: &str) -> Notice {
    let prefix = format!("Settings of {} were restored: ", arrived_text::project_name(project));
    let path = format!("{SIDE_FOLDER}/{concern}");
    Notice {
        id: 0,
        title: format!("{prefix}{path} was deleted."),
        detail: "This window wrote the file again with what it has.".into(),
        path: Some(prefix.len()..prefix.len() + path.len()),
        detail_path: None,
    }
}

#[cfg(test)]
mod tests;
