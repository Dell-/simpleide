//! Tests of `project_notices`: the two lines of each notice, and the ranges of their paths.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::*;
use crate::FolderErrorKind;

const HOME: &str = "/home/ann";
const LIST: &str = "/home/ann/.local/state/simple-ide/recent-projects";

fn home() -> Option<&'static Path> {
    Some(Path::new(HOME))
}

fn marked<'a>(text: &'a str, range: &Option<std::ops::Range<usize>>) -> Option<&'a str> {
    range.clone().map(|range| &text[range])
}

// Breaks: a bug when the title is wrong, `{reason}` is not the line number, the path is not shown with `~`, or
// the detail names the kept file by its path; the ranges mark exactly the path (title) and the kept name (line 2).
#[test]
fn the_list_cannot_be_read() {
    let error = RecentError::Format { path: PathBuf::from(LIST), line: 3 };
    let notice = cannot_read_list(Path::new(LIST), &error, "recent-projects.unreadable-1765324800", home());
    assert_eq!(
        notice.title,
        "Cannot read the recent projects list ~/.local/state/simple-ide/recent-projects: line 3 is not valid."
    );
    assert_eq!(notice.detail, "The list starts empty. The old file is kept as recent-projects.unreadable-1765324800.");
    assert_eq!(marked(&notice.title, &notice.path), Some("~/.local/state/simple-ide/recent-projects"));
    assert_eq!(marked(&notice.detail, &notice.detail_path), Some("recent-projects.unreadable-1765324800"));
}

// Breaks: a bug when `{folder}` is the file instead of its folder, or the lock's reason is another text.
#[test]
fn the_list_cannot_be_saved() {
    let error = RecentError::Write { path: PathBuf::from(LIST), kind: ErrorKind::PermissionDenied };
    let notice = cannot_save_list(Path::new(LIST), &error, home());
    assert_eq!(
        notice.title,
        "Cannot save the recent projects list ~/.local/state/simple-ide/recent-projects: permission denied."
    );
    assert_eq!(
        notice.detail,
        "The project is open, but the list does not change. Check that you can write to ~/.local/state/simple-ide."
    );
    assert_eq!(marked(&notice.title, &notice.path), Some("~/.local/state/simple-ide/recent-projects"));
    assert_eq!(marked(&notice.detail, &notice.detail_path), Some("~/.local/state/simple-ide"));

    let locked = cannot_save_list(Path::new(LIST), &RecentError::Lock, home());
    assert_eq!(
        locked.title,
        "Cannot save the recent projects list ~/.local/state/simple-ide/recent-projects: it stayed locked for 2 s."
    );
}

// Breaks: a bug when the notice for a folder gets a path range in line 2 (nothing there is a path), or its
// lines are wrong.
#[test]
fn a_row_cannot_be_opened() {
    let error = FolderError { path: PathBuf::from("/home/ann/gone"), kind: FolderErrorKind::NotFound };
    let notice = cannot_open_project(&error, home());
    assert_eq!(notice.title, "Cannot open folder ~/gone: no such folder.");
    assert_eq!(notice.detail, "Choose another project, or a folder with Open Folder…");
    assert_eq!(marked(&notice.title, &notice.path), Some("~/gone"));
    assert_eq!(notice.detail_path, None);

    let denied = FolderError { path: PathBuf::from("/srv/x"), kind: FolderErrorKind::Io(ErrorKind::PermissionDenied) };
    assert_eq!(cannot_open_project(&denied, home()).title, "Cannot open folder /srv/x: permission denied.");
}

// Breaks: a bug when line 2's `{path}` stays unmarked (drawn in the proportional font) or is not the title's `~` form.
#[test]
fn the_new_window_does_not_come_up() {
    let notice = cannot_start_instance(Path::new("/home/ann/proj"), "permission denied", home());
    assert_eq!(notice.title, "Cannot open ~/proj in a new window: permission denied.");
    assert_eq!(notice.detail, "This window keeps its folder. Try again, or run simple-ide ~/proj from a terminal.");
    assert_eq!(marked(&notice.title, &notice.path), Some("~/proj"));
    assert_eq!(marked(&notice.detail, &notice.detail_path), Some("~/proj"));
}

// Breaks: a bug when a reason that ends in a full stop gives ".." in the title.
#[test]
fn a_reason_with_its_own_full_stop_gets_one() {
    let notice = cannot_start_instance(Path::new("/home/ann/proj"), "permission denied.", home());
    assert_eq!(notice.title, "Cannot open ~/proj in a new window: permission denied.");
}
