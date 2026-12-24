//! The words the Editor shows: pure functions and constants, no GPUI.

use std::io::ErrorKind;
use std::ops::Range;

use crate::compare;
use crate::file::{Encoding, LargeReason, OpenReason, TextFormat};
use crate::save::SaveReason;

/// The hint of an absent Editor's icon while a side view is registered.
pub const HINT_WITH_SIDE_VIEW: &str = "No file is open. Click a file in the tree to open it here.";
/// The same hint with no side view.
pub const HINT_WITHOUT_SIDE_VIEW: &str = "No file is open. Files open here when another part opens one.";

/// The find bar: tooltips, buttons, and the status in the count's place or after it.
pub const FIND_MATCH_CASE: &str = "Match Case";
pub const FIND_WHOLE_WORD: &str = "Whole Word";
pub const FIND_EXPRESSION: &str = "Regular Expression";
pub const FIND_TOGGLE_REPLACE: &str = "Toggle Replace";
pub const FIND_PREVIOUS: &str = "Previous Match";
pub const FIND_NEXT: &str = "Next Match";
pub const FIND_CLOSE: &str = "Close";
pub const REPLACE: &str = "Replace";
pub const REPLACE_ALL: &str = "Replace All";
pub const FIND_INVALID: &str = "Invalid expression";
pub const FIND_TOO_LARGE: &str = "Expression too large";
pub const FIND_CUT: &str = "Matches over 64 KB are cut.";
pub const FIND_ONE_LINE: &str = "A match stays within one line.";

/// The words of a tab that is locked: the notice bar's and the tab tooltip's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Locked {
    /// The bold start of the notice.
    pub lead: String,
    pub rest: String,
    /// The tab tooltip's second line.
    pub tooltip: &'static str,
    /// The file is locked by permission alone: the bar shows the lock, not the warning.
    pub no_permission: bool,
}

/// Why `name` opens locked, if it does. One reason is shown: bytes that were not read exactly come first.
pub fn locked(name: &str, format: &TextFormat, writable: bool) -> Option<Locked> {
    if format.exact {
        return (!writable).then(|| Locked {
            lead: "Read-only:".into(),
            rest: format!("you have no permission to write {name}."),
            tooltip: "Read-only: no permission to write",
            no_permission: true,
        });
    }
    let (failed, units, tooltip) = match format.encoding {
        Encoding::Utf8 => ("not UTF-8", "bytes that are not UTF-8", "Read-only: not UTF-8"),
        Encoding::Utf8Bom => ("not valid UTF-8", "bytes that are not valid UTF-8", "Read-only: not valid UTF-8"),
        Encoding::Utf16Le | Encoding::Utf16Be => {
            ("not valid UTF-16", "parts that are not valid UTF-16", "Read-only: not valid UTF-16")
        }
    };
    Some(Locked {
        lead: format!("{name} is {failed}:"),
        rest: format!("shown read-only; {units} show as \u{fffd}. It cannot be saved here."),
        tooltip,
        no_permission: false,
    })
}

/// The bold start of the notice of a deleted file, and the rest of it.
pub fn deleted(name: &str) -> (String, &'static str) {
    let rest = "Its text is kept here. Save writes it again; closing the tab asks first.";
    (format!("{name} was deleted on disk."), rest)
}

/// A toast: line 1 with the part of it that is the path, and line 2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    pub title: String,
    pub path: Range<usize>,
    pub detail: String,
    /// The part of `detail` that is a path.
    pub detail_path: Option<Range<usize>>,
}

fn open_reason(reason: OpenReason) -> &'static str {
    match reason {
        OpenReason::NotRegular => "not a regular file",
        OpenReason::Gone => "it no longer exists",
        OpenReason::Unreadable => "permission denied",
        OpenReason::NotText | OpenReason::Utf16NoMark => "not a text file",
        OpenReason::NotImage => "not an image",
    }
}

/// The second line of a file that did not open; a picture's is `unreadable_picture`'s.
fn open_advice(reason: OpenReason) -> &'static str {
    match reason {
        OpenReason::NotRegular => "Folders, pipes and devices do not open in the editor.",
        OpenReason::Gone => "It was deleted or renamed outside simple-ide.",
        OpenReason::Unreadable => "Check the file's permissions, then open it again.",
        OpenReason::NotText => "It holds a zero byte. Text files and images open here.",
        OpenReason::Utf16NoMark => "It looks like UTF-16 without a byte-order mark, which is not read here.",
        OpenReason::NotImage => DAMAGED,
    }
}

const DAMAGED: &str = "The file is damaged or not in a format simple-ide reads.";

pub fn cannot_open(path: &str, reason: OpenReason) -> Toast {
    toast("Cannot open ", path, open_reason(reason), open_advice(reason))
}

/// An image file that gave no picture: damaged, not the format its bytes promise, or over the limit.
pub fn unreadable_picture(path: &str) -> Toast {
    toast("Cannot open ", path, "not a readable image", DAMAGED)
}

/// A file that no panel has room for.
pub fn no_room(path: &str) -> Toast {
    toast("Cannot open ", path, "not enough room", "Hide or close a panel, then open the file again.")
}

pub fn cannot_save(path: &str, reason: &str) -> Toast {
    toast("Cannot save ", path, reason, "Your changes are still in the editor.")
}

/// A browser that did not start.
pub fn cannot_open_in(path: &str, browser: &str, reason: &str) -> Toast {
    toast("Cannot open ", path, reason, &format!("{browser} did not start."))
}

pub fn open_in(browser: &str) -> String {
    format!("Open in {browser}")
}

const KEPT: &str = "Your edits are kept in the tab.";

/// The toast of a save that failed: why, and what to do about it. `folder` is the file's, or
/// with `folder_closed`, where a folder refused the permission and not the file, that one.
pub fn save_failed(path: &str, reason: &SaveReason, folder: &str, folder_closed: bool) -> Toast {
    // What to do, and whether it is about the folder, which the line then names.
    let (said, todo, names_folder) = match reason {
        SaveReason::PermissionDenied if folder_closed => {
            ("no permission to write to its folder".into(), "Change the permissions of the folder", true)
        }
        SaveReason::PermissionDenied => (save_reason(reason), "Change the file's permissions and save again.", false),
        SaveReason::DiskFull => (save_reason(reason), "Free some disk space and save again.", false),
        SaveReason::FolderGone => (save_reason(reason), "Create the folder", true),
        SaveReason::Other(ErrorKind::IsADirectory) => {
            (save_reason(reason), "Move or rename the folder, then save again.", false)
        }
        SaveReason::SetAside(name) => {
            let todo = format!("{KEPT} The version on disk is now beside it as {name}. Save again.");
            return toast("Cannot save ", path, &save_reason(reason), &todo);
        }
        SaveReason::ChangedOnDisk | SaveReason::GivenUp | SaveReason::Other(_) => {
            (save_reason(reason), "Save again, or copy the text elsewhere.", false)
        }
    };
    let mut toast = toast("Cannot save ", path, &said, &format!("{KEPT} {todo}"));
    if names_folder {
        toast.detail.push(' ');
        let start = toast.detail.len();
        toast.detail.push_str(folder);
        toast.detail_path = Some(start..toast.detail.len());
        toast.detail.push_str(" and save again.");
    }
    toast
}

/// The words of the large file view: the lead names why the file is read in parts.
pub fn large(name: &str, reason: LargeReason, bytes: u64) -> Locked {
    let lead = match reason {
        LargeReason::Size => format!("{name} is large ({}):", size(bytes)),
        LargeReason::Lines => format!("{name} has more than 2 million lines:"),
        LargeReason::LongLine => format!("{name} has a line longer than 16 KB:"),
    };
    Locked {
        lead,
        rest: "read-only, read in parts as you scroll. Line numbers appear once the lines before them are counted."
            .into(),
        tooltip: "Large file: read-only",
        no_permission: false,
    }
}

/// Takes the lead of a large file's notice after a copy that was cut.
pub const COPY_CUT: &str = "Only the first 16 MB were copied.";

/// A large file that stops being readable while it is shown.
pub fn read_failed(path: &str, kind: ErrorKind) -> Toast {
    let kept = "The rows already shown are kept. Close the tab and open the file again.";
    let (reason, detail) = match kind {
        ErrorKind::UnexpectedEof => (
            "it became shorter".into(),
            "What was past the new end is no longer in the file. Close the tab and open the file again.",
        ),
        ErrorKind::PermissionDenied => (save_reason(&SaveReason::PermissionDenied), kept),
        kind => (save_reason(&SaveReason::Other(kind)), kept),
    };
    toast("Cannot read ", path, &reason, detail)
}

fn large_reason(reason: LargeReason, bytes: u64) -> String {
    match reason {
        LargeReason::Size => format!("it is large ({})", size(bytes)),
        LargeReason::Lines => "it has more than 2 million lines".into(),
        LargeReason::LongLine => "it has a line longer than 16 KB".into(),
    }
}

pub const OVERWRITE: &str = "Overwrite";
pub const COMPARE: &str = "Compare";
pub const BACK_TO_EDITING: &str = "Back to Editing";
pub const YOUR_EDITS: &str = "Your edits";

/// The bold start of the notice of the compare view, and the rest of it.
pub fn comparing(name: &str) -> (String, &'static str) {
    (format!("Comparing {name}:"), "the disk's version (left) with your edits (right).")
}

pub const ACCEPT: &str = "Accept";
pub const ACCEPT_ANYWAY: &str = "Accept Anyway";
pub const REJECT: &str = "Reject";
pub const EDIT: &str = "Edit";
pub const SHOW_CHANGES: &str = "Show Changes";
pub const COPY_TEXT: &str = "Copy Text";
pub const NOT_ON_DISK: &str = "Not on disk yet";
pub const ON_DISK_NOW: &str = "On disk now";

/// The bold start of the notice over a proposed change of the file `path`, and the rest of it.
pub fn proposed(asker: &str, path: &str, new: bool) -> (String, &'static str) {
    if new {
        (format!("{asker} proposes a new file {path}:"), "nothing is written before you accept.")
    } else {
        (format!("{asker} proposes a change of {path}:"), "nothing is written before you accept.")
    }
}

/// While the user changes the proposed text itself.
pub fn editing_change(path: &str) -> (String, &'static str) {
    (format!("Editing the proposed {path}:"), "nothing is written. Show the changes to accept them.")
}

pub fn edited_change_not_shown(path: &str) -> (String, &'static str) {
    (format!("Cannot show the changes of {path}:"), "a line is longer than 64 KB, or there are too many lines.")
}

/// Whoever asked no longer does, and the user has typed in the proposal.
pub fn change_is_over(asker: &str, path: &str) -> (String, &'static str) {
    (format!("{asker} no longer asks about {path}:"), "your edits are only in this tab. Copy what you want to keep.")
}

pub fn change_is_old(path: &str) -> (String, &'static str) {
    (
        format!("{path} has changed on disk:"),
        "this change can no longer be accepted here. Reject it, or answer in the chat.",
    )
}

pub fn change_beside_unsaved(path: &str) -> (String, &'static str) {
    (
        format!("{path} has unsaved text in its tab:"),
        "the change goes into the file on disk, and the tab keeps your text.",
    )
}

/// The header of the compare view's left side; `time` is when the disk's file was changed.
pub fn on_disk(time: &str) -> String {
    format!("On disk (changed {time})")
}

/// The toast of a Compare that could not read the disk's version.
pub fn cannot_compare(path: &str, reason: OpenReason) -> Toast {
    let todo = match reason {
        OpenReason::Unreadable => format!("{KEPT} Check the file's permissions, then choose Compare again."),
        OpenReason::Gone => format!("{KEPT} Save writes the file again."),
        OpenReason::NotRegular | OpenReason::NotText | OpenReason::Utf16NoMark | OpenReason::NotImage => KEPT.into(),
    };
    toast("Cannot compare ", path, open_reason(reason), &todo)
}

/// The same for a file that grew over what the editor opens.
pub fn too_large_to_compare(path: &str, reason: LargeReason, bytes: u64) -> Toast {
    toast("Cannot compare ", path, &large_reason(reason, bytes), KEPT)
}

/// The same for a pair with a line Compare does not draw.
pub fn too_long_a_line_to_compare(path: &str) -> Toast {
    let reason = format!("it has a line longer than {}", size(compare::LONGEST_LINE as u64));
    toast("Cannot compare ", path, &reason, KEPT)
}

/// The second line of a tab's tooltip.
pub const DELETED: &str = "Deleted on disk";
pub const UNSAVED: &str = "Unsaved changes";

/// The question a save asks when the file is no longer the version the tab holds.
pub fn changed_on_disk(path: &str) -> Toast {
    let detail = "Compare your version with the disk's, or overwrite the disk's version.";
    toast("Cannot save ", path, &save_reason(&SaveReason::ChangedOnDisk), detail)
}

/// Compare's own Overwrite met a version newer than the one it showed.
pub fn changed_again(path: &str) -> Toast {
    let reason = format!("{} again", save_reason(&SaveReason::ChangedOnDisk));
    toast("Cannot save ", path, &reason, "Check the newer version on the left, then choose Overwrite again.")
}

/// A save refused while Compare is open, whose buttons answer it.
pub fn changed_under_compare(path: &str) -> Toast {
    let detail = "Choose Overwrite or Back to Editing above the two versions.";
    toast("Cannot save ", path, &save_reason(&SaveReason::ChangedOnDisk), detail)
}

pub fn save_reason(reason: &SaveReason) -> String {
    match reason {
        SaveReason::ChangedOnDisk => "it changed on disk".into(),
        SaveReason::PermissionDenied => "permission denied".into(),
        SaveReason::DiskFull => "the disk is full".into(),
        SaveReason::FolderGone => "its folder is gone".into(),
        SaveReason::SetAside(_) => "the replace stopped halfway".into(),
        SaveReason::GivenUp => "the save was given up".into(),
        SaveReason::Other(ErrorKind::IsADirectory) => "a folder has its name".into(),
        SaveReason::Other(kind) => match kind.to_string() {
            // The two kinds whose text names nothing.
            text if text == "other error" || text == "uncategorized error" => "an unexpected error".into(),
            text => text,
        },
    }
}

/// A byte count in units of 1024: the unit is the one the rounded figure fits into.
pub fn size(bytes: u64) -> String {
    let in_unit = |unit: u64| bytes as f64 / unit as f64;
    if bytes < 1 << 10 {
        format!("{bytes} B")
    } else if in_unit(1 << 10).round() < 1024. {
        format!("{:.0} KB", in_unit(1 << 10))
    } else if in_unit(1 << 20).round() < 1024. {
        format!("{:.0} MB", in_unit(1 << 20))
    } else {
        format!("{:.1} GB", in_unit(1 << 30))
    }
}

fn toast(lead: &str, path: &str, reason: &str, detail: &str) -> Toast {
    let start = lead.len();
    let title = format!("{lead}{path}: {reason}.");
    Toast { title, path: start..start + path.len(), detail: detail.into(), detail_path: None }
}
