//! Tests of `project_list`: rows, highlight, the middle cut. The `Rows` tests build a `RecentList` with
//! `opened` and filter with `RecentList::filter`.

use std::path::{Path, PathBuf};

use super::*;

fn list(paths_newest_first: &[&str]) -> RecentList {
    let mut list = RecentList::default();
    for (i, path) in paths_newest_first.iter().rev().enumerate() {
        list.opened(Path::new(path), 1_000 + i as u64);
    }
    list
}

fn paths(rows: &Rows) -> Vec<&str> {
    rows.rows().iter().map(|row| row.entry.path.to_str().unwrap()).collect()
}

fn states(rows: &Rows) -> Vec<RowState> {
    rows.rows().iter().map(|row| row.state).collect()
}

// Breaks: a bug when rows are sorted, deduplicated or dropped, or a check result lands on another path's row.
#[test]
fn one_row_per_entry_in_order_with_its_own_check() {
    let list = list(&["/p/c", "/p/b", "/p/a"]);
    let mut checks = Checks::new();
    checks.insert(PathBuf::from("/p/b"), Ok(()));
    checks.insert(PathBuf::from("/p/a"), Err(FolderErrorKind::NotAFolder));
    let rows = Rows::new(&list, "", None, None, &checks);
    assert_eq!(paths(&rows), ["/p/c", "/p/b", "/p/a"]);
    assert_eq!(states(&rows), [RowState::Unchecked, RowState::Ready, RowState::Missing(FolderErrorKind::NotAFolder)]);
    assert_eq!(rows.rows()[1].entry.opened, 1_001);
}

// Breaks: a bug when this window's project offers to be opened or removed because its check says Missing / Ready.
#[test]
fn this_windows_project_is_this_window_whatever_its_check_says() {
    let list = list(&["/p/c", "/p/b", "/p/a"]);
    let mut checks = Checks::new();
    checks.insert(PathBuf::from("/p/b"), Err(FolderErrorKind::NotFound));
    checks.insert(PathBuf::from("/p/c"), Ok(()));
    let own_missing = Rows::new(&list, "", None, Some(Path::new("/p/b")), &checks);
    assert_eq!(states(&own_missing), [RowState::Ready, RowState::ThisWindow, RowState::Unchecked]);
    let own_ready = Rows::new(&list, "", None, Some(Path::new("/p/c")), &checks);
    assert_eq!(
        states(&own_ready),
        [RowState::ThisWindow, RowState::Missing(FolderErrorKind::NotFound), RowState::Unchecked]
    );
}

// Breaks: a bug when the field's text is ignored, or the filtered rows change order (the list's order is kept).
#[test]
fn the_field_text_filters_and_keeps_the_order() {
    let list = list(&["/w/alpha-two", "/w/beta", "/w/Alpha", "/w/gamma"]);
    let mut checks = Checks::new();
    checks.insert(PathBuf::from("/w/Alpha"), Ok(()));
    let rows = Rows::new(&list, "alpha", None, None, &checks);
    assert_eq!(paths(&rows), ["/w/alpha-two", "/w/Alpha"]);
    assert_eq!(states(&rows), [RowState::Unchecked, RowState::Ready]);
    assert!(Rows::new(&list, "zzz", None, None, &checks).rows().is_empty());
}

use RowState::{Missing, Ready, ThisWindow, Unchecked};

// Breaks: a bug when the first highlight is not row 0 on the start screen, or in the popup is this window's row.
#[test]
fn at_show_the_first_row_and_in_the_popup_the_first_that_is_not_this_windows() {
    let rows = [ThisWindow, Ready, Unchecked];
    assert_eq!(Highlight::at_show(&rows, false).row(), Some(0));
    assert_eq!(Highlight::at_show(&rows, true).row(), Some(1));
    // a missing row can be highlighted, also as the first
    let rows = [Missing(FolderErrorKind::NotFound), Ready];
    assert_eq!(Highlight::at_show(&rows, true).row(), Some(0));
    assert_eq!(Highlight::at_show(&rows, false).row(), Some(0));
}

// Breaks: a bug when no row is shown and the highlight still names a row (Enter would open something).
#[test]
fn at_show_with_no_rows_there_is_no_highlight() {
    assert_eq!(Highlight::at_show(&[], false).row(), None);
    assert_eq!(Highlight::at_show(&[], true).row(), None);
}

// Breaks: a bug when Up / Down wrap around at the ends, or step past the last row (outside the shown rows).
#[test]
fn up_and_down_stop_at_both_ends() {
    let top = Highlight::at_show(&[Ready, Ready, Ready], false);
    assert_eq!(top.up(3).row(), Some(0));
    let middle = top.down(3);
    assert_eq!(middle.row(), Some(1));
    let last = middle.down(3);
    assert_eq!(last.row(), Some(2));
    assert_eq!(last.down(3).row(), Some(2));
    assert_eq!(last.up(3).row(), Some(1));
}

// Breaks: a bug when the highlight is left outside the shown rows after a removal, or jumps to the top.
#[test]
fn after_a_removal_the_next_row_else_the_previous_else_none() {
    // row 1 of 4 removed: the next row is now at index 1
    assert_eq!(Highlight::after_removal(1, 3).row(), Some(1));
    // the first row removed
    assert_eq!(Highlight::after_removal(0, 3).row(), Some(0));
    // the last row removed (3 of 4): no next, the previous one is index 2
    assert_eq!(Highlight::after_removal(3, 3).row(), Some(2));
    // the only row removed
    assert_eq!(Highlight::after_removal(0, 0).row(), None);
}

// Breaks: a bug when the highlight stays on an old index after the filter shrank the rows, or stays with none shown.
#[test]
fn after_a_filter_the_first_shown_row_or_none() {
    assert_eq!(Highlight::after_filter(5).row(), Some(0));
    assert_eq!(Highlight::after_filter(1).row(), Some(0));
    assert_eq!(Highlight::after_filter(0).row(), None);
}

fn chars(text: &str) -> f32 {
    text.chars().count() as f32
}

// Breaks: a bug when a text that fits is changed (a short path shows "…" and no tooltip would be needed).
#[test]
fn a_text_that_fits_is_returned_unchanged() {
    assert_eq!(cut_middle("/home/anna/app", chars, 14.0), "/home/anna/app");
    assert_eq!(cut_middle("/home/anna/app", chars, 40.0), "/home/anna/app");
    assert_eq!(cut_middle("", chars, 0.0), "");
}

// Breaks: a bug when the start or the last folder is lost, "…" is missing or twice, or the result is wider than the room
// (two projects named "server" in different places would look alike if the start were lost).
#[test]
fn a_long_path_keeps_the_start_and_the_last_folder_with_an_ellipsis_between() {
    let text = "/home/anna/projects/work/app/server";
    for room in [16.0, 20.0, 25.0, 30.0] {
        let cut = cut_middle(text, chars, room);
        assert!(chars(&cut) <= room, "room {room}: {cut}");
        assert_eq!(cut.matches('…').count(), 1, "room {room}: {cut}");
        assert!(cut.starts_with("/home"), "room {room}: {cut}");
        assert!(cut.ends_with("/server"), "room {room}: {cut}");
    }
    // the widths come from the caller: 8 units per character
    let cut = cut_middle(text, |t| chars(t) * 8.0, 25.0 * 8.0);
    assert!(chars(&cut) <= 25.0 && cut.starts_with("/home") && cut.ends_with("/server"), "{cut}");
}

// Breaks: a bug when the cut works on bytes: a panic inside a multi-byte character of a non-ASCII path.
#[test]
fn the_cut_is_by_characters_never_inside_one() {
    let text = "/home/ann/projets/réseau/über-serveur-intégré";
    for room in 1..=text.chars().count() {
        let cut = cut_middle(text, chars, room as f32);
        assert!(chars(&cut) <= room as f32, "room {room}: {cut}");
    }
    let cut = cut_middle(text, chars, 32.0);
    assert!(cut.starts_with("/home") && cut.ends_with("über-serveur-intégré") && cut.contains('…'), "{cut}");
}

// Breaks: a bug when a last folder longer than the room is returned whole (the row would overflow into the lane),
// or "…" is missing at its end.
#[test]
fn a_name_too_long_ends_with_an_ellipsis() {
    let cut = cut_middle("/p/a-very-long-project-folder-name", chars, 10.0);
    assert!(chars(&cut) <= 10.0 && cut.ends_with('…'), "{cut}");
    let cut = cut_middle("a-very-long-project-folder-name", chars, 10.0);
    assert!(chars(&cut) <= 10.0 && cut.ends_with('…') && cut.starts_with("a-ver"), "{cut}");
}

// Breaks: a bug when a room smaller than "…" panics (underflow) or returns the text.
#[test]
fn a_room_smaller_than_the_ellipsis_gives_the_ellipsis() {
    assert_eq!(cut_middle("/home/anna/app", chars, 0.5), "…");
    assert_eq!(cut_middle("/home/anna/app", chars, 0.0), "…");
    assert_eq!(cut_middle("/home/anna/app", chars, 1.0), "…");
}
