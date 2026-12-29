//! Removing a project from the recent list, and the cut names and paths.
//!
//! The ids of the elements: `project-remove-{i}` (row i's remove button; present only while row i is
//! hovered, highlighted or missing). The button's tooltip is read through `remove_tooltip`, the cut texts through
//! `drawn_projects`, the button's focus through `project_remove_focus`.

use super::projects_checks_support::*;
use super::projects_list_support::*;
use super::projects_support::{CANNOT_SAVE_LIST, bytes, entries, list_file};
use super::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use workbench::FolderError;
use workbench::project_text::{CivilTime, Weekday};

const REMOVE_TOOLTIP: &str = "Remove from Recent Projects";

impl Fixture {
    pub(crate) fn remove_focus(&self, cx: &mut TestAppContext) -> Option<usize> {
        cx.update_window(self.window.into(), |_, window, cx| self.app.read(cx).project_remove_focus(window, cx)).unwrap()
    }

    fn drawn_rows(&self, cx: &mut TestAppContext) -> Vec<::frame::test_support::DrawnProject> {
        cx.update_window(self.window.into(), |_, window, cx| self.app.read(cx).drawn_projects(window, cx)).unwrap()
    }

    fn remove_tooltip(&self, index: usize, cx: &mut TestAppContext) -> Option<String> {
        cx.update(|cx| self.app.read(cx).remove_tooltip(index, cx))
    }

    /// The pointer on row `index`, then a click on its remove button.
    fn remove_row(&self, index: usize, cx: &mut TestAppContext) {
        self.hover(format!("project-row-{index}"), cx);
        self.frame(cx);
        self.click(format!("project-remove-{index}"), cx);
        self.frame(cx);
    }

    fn press(&self, keystroke: &str, cx: &mut TestAppContext) {
        self.keys(keystroke, cx);
        self.frame(cx);
    }
}

/// `names` as real folders under a temp root, listed in a state folder (the first the top row).
fn window_on(
    cx: &mut TestAppContext,
    names: &[&str],
) -> (tempfile::TempDir, PathBuf, Vec<PathBuf>, Probe, Fixture) {
    let (guard, root) = dir();
    let state = guard.path().join("state");
    let paths = listed(&root, &state, names);
    let probe = Probe::real();
    let app = open_1280(cx, with_check(&state, probe.check()));
    (guard, state, paths, probe, app)
}

// Break (bug): the button on every row, or none on a missing row, or the name taking the button's room
// only while it is shown (the name jumps on hover and on the highlight).
#[gpui_kit::test]
fn the_button_shows_on_the_hovered_highlighted_and_missing_rows_and_the_name_does_not_move(cx: &mut TestAppContext) {
    let long = "n".repeat(120);
    let (guard, root) = dir();
    let state = guard.path().join("state");
    listed(&root, &state, &["a", "b", &long, "d"]);
    std::fs::remove_dir(root.join("d")).unwrap();
    let app = open_1280(cx, with_check(&state, Probe::real().check()));
    app.wait_muted("d", true, cx);

    assert!(app.shows("project-remove-0", cx), "the highlighted row");
    assert!(!app.shows("project-remove-1", cx) && !app.shows("project-remove-2", cx), "idle rows have none");
    assert!(app.shows("project-remove-3", cx), "a missing row always has its one action");
    assert_eq!(app.remove_tooltip(0, cx).as_deref(), Some(REMOVE_TOOLTIP), "icon-only button");
    assert_eq!(app.remove_tooltip(2, cx), None);

    let idle = app.drawn_rows(cx)[2].name.clone();
    assert!(idle.ends_with('…'), "the 120 characters do not fit: {idle}");
    app.hover("project-row-2", cx);
    app.frame(cx);
    assert!(app.shows("project-remove-2", cx), "the hovered row");
    assert!(!app.shows("project-remove-1", cx));
    assert_eq!(app.drawn_rows(cx)[2].name, idle, "hover does not move the name's end");
    app.press("down", cx);
    app.press("down", cx);
    assert_eq!(app.highlighted(cx), Some(2));
    assert_eq!(app.drawn_rows(cx)[2].name, idle, "the highlight does not move the name's end");
}

// Break (bug): the button's rectangle moves with the slider or is not 20 x 20 at x 877..897.
#[gpui_kit::test]
fn the_button_is_20_by_20_at_877_with_and_without_the_slider(cx: &mut TestAppContext) {
    let check = every_folder_is_there();
    for rows in [4, 50] {
        let (guard, _root) = dir();
        let state = guard.path().join("state");
        seed(&state, &numbered(rows));
        let app = open_1280(cx, with_check(&state, check.clone()));
        assert_eq!(app.shows("project-slider", cx), rows == 50);
        app.hover("project-row-1", cx);
        app.frame(cx);
        for index in [0, 1] {
            let row = app.edges_of(format!("project-row-{index}"), cx);
            let button = app.edges_of(format!("project-remove-{index}"), cx);
            assert_edges(&format!("{rows} rows, button {index}"), (button.0, button.1, button.2, button.1 + 20.), (877., button.1, 897., button.1 + 20.));
            assert!((button.3 - button.1 - 20.).abs() <= 0.5, "20 high: {button:?}");
            assert!(button.1 >= row.1 && button.3 <= row.3, "inside its row: {button:?} {row:?}");
        }
    }
}

/// The files of `root` with their contents, for "nothing else was touched".
fn tree_of(root: &Path) -> Vec<(String, Option<Vec<u8>>)> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, Option<Vec<u8>>)>) {
        let mut found: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).collect();
        found.sort();
        for path in found {
            let name = path.strip_prefix(root).unwrap().display().to_string();
            if path.is_dir() {
                out.push((name, None));
                walk(&path, root, out);
            } else {
                out.push((name, Some(std::fs::read(&path).unwrap())));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out
}

// Break (bug): a question first, the click opening the project too, the list file unchanged, or the folder or
// its `.side` deleted.
#[gpui_kit::test]
fn a_click_removes_the_row_at_once_and_touches_no_folder(cx: &mut TestAppContext) {
    let (guard, state, paths, _probe, app) = window_on(cx, &["a", "b", "c"]);
    std::fs::create_dir_all(paths[1].join(".side")).unwrap();
    std::fs::write(paths[1].join(".side/layout"), "keep").unwrap();
    std::fs::write(paths[1].join("main.rs"), "fn main() {}").unwrap();
    let before = tree_of(guard.path().join("state").parent().unwrap());

    app.remove_row(1, cx);
    assert_eq!(app.project_names(cx), ["a", "c"], "gone at once, no question");
    assert_eq!(app.folder(cx), None, "the click did not open the project");
    assert!(app.launched.borrow().is_empty());
    app.wait_for_list(&state, &[&paths[0], &paths[2]], cx);
    app.settle(cx);
    assert_eq!(app.project_names(cx), ["a", "c"]);
    let after = tree_of(guard.path().join("state").parent().unwrap());
    let strip = |t: Vec<(String, Option<Vec<u8>>)>| t.into_iter().filter(|(n, _)| !n.starts_with("state")).collect::<Vec<_>>();
    assert_eq!(strip(after), strip(before), "no folder or file of the project changed");

    let other = open_1280(cx, read_setup(&state));
    assert_eq!(other.project_names(cx), ["a", "c"], "another window's next showing has no row");
}

// Break (bug): a highlight on nothing or reset to the top, the focus lost on the last removal.
#[gpui_kit::test]
fn the_highlight_goes_to_the_next_row_else_the_previous_and_the_last_removal_leaves_no_list(cx: &mut TestAppContext) {
    let (_guard, _state, _paths, _probe, app) = window_on(cx, &["a", "b", "c", "d"]);
    app.press("down", cx);
    app.remove_row(1, cx);
    assert_eq!(app.project_names(cx), ["a", "c", "d"]);
    assert_eq!(app.highlighted(cx), Some(1), "the next row (c) took the place");

    // Another row removed: the highlight stays on its project.
    app.press("down", cx);
    assert_eq!(app.highlighted(cx), Some(2));
    app.remove_row(0, cx);
    assert_eq!(app.project_names(cx), ["c", "d"]);
    assert_eq!(app.highlighted(cx), Some(1), "still on d");

    app.remove_row(1, cx);
    assert_eq!(app.highlighted(cx), Some(0), "no next row: the previous");
    app.remove_row(0, cx);
    assert_eq!(app.rows(cx), 0);
    app.one_frame(cx);
    assert!(!app.shows("project-search", cx), "the screen without a list");
    assert!(app.button_focused(cx), "Open Folder… has the focus in the next frame");
}

// Break (bug): keyboard users stuck: the button not a Tab stop, a stop on every row, no removal by Enter / Space, the
// focus lost after a removal, or Tab / Shift+Tab not the cycle field > Open Folder… > button > the gear > field.
#[gpui_kit::test]
fn the_highlighted_rows_button_is_the_one_stop_and_enter_and_space_remove_in_turn(cx: &mut TestAppContext) {
    let (_guard, _state, _paths, _probe, app) = window_on(cx, &["a", "b", "c", "d"]);
    app.hover("project-row-2", cx);
    app.frame(cx);
    assert!(app.field_focused(cx));
    app.press("tab", cx);
    assert!(app.button_focused(cx) && app.remove_focus(cx).is_none());
    app.press("tab", cx);
    assert_eq!(app.remove_focus(cx), Some(0), "the highlighted row's button, not the hovered row's");
    app.press("tab", cx);
    assert!(app.shows("focus-settings-gear", cx) && app.remove_focus(cx).is_none(), "Tab goes on to the gear");
    app.press("tab", cx);
    assert!(app.field_focused(cx), "and round to the field");
    app.press("shift-tab", cx);
    assert!(app.shows("focus-settings-gear", cx));
    app.press("shift-tab", cx);
    assert_eq!(app.remove_focus(cx), Some(0));
    app.press("shift-tab", cx);
    assert!(app.button_focused(cx), "Shift+Tab is the exact reverse: Open Folder… first");
    app.press("shift-tab", cx);
    assert!(app.field_focused(cx));

    app.press("tab", cx);
    app.press("tab", cx);
    app.press_key("enter", cx);
    app.frame(cx);
    assert_eq!(app.project_names(cx), ["b", "c", "d"]);
    assert_eq!((app.highlighted(cx), app.remove_focus(cx)), (Some(0), Some(0)), "the next row's button");
    app.press_key("space", cx);
    app.frame(cx);
    assert_eq!(app.project_names(cx), ["c", "d"]);
    assert_eq!((app.highlighted(cx), app.remove_focus(cx)), (Some(0), Some(0)));

    // The last row: the previous row's button.
    app.press("shift-tab", cx);
    app.press("shift-tab", cx);
    assert!(app.field_focused(cx));
    app.press("down", cx);
    app.press("tab", cx);
    app.press("tab", cx);
    assert_eq!(app.remove_focus(cx), Some(1));
    app.press_key("enter", cx);
    app.frame(cx);
    assert_eq!(app.project_names(cx), ["c"]);
    assert_eq!((app.highlighted(cx), app.remove_focus(cx)), (Some(0), Some(0)), "else the previous");
    app.press_key("enter", cx);
    app.one_frame(cx);
    assert_eq!(app.rows(cx), 0);
    assert!(app.button_focused(cx), "the screen without a list, Open Folder… focused");
}

fn long_path(middle: &str, last: &str) -> PathBuf {
    let filler = "department-of-regional-offices/engineering-and-platform/2026/q4/archive/customers";
    PathBuf::from(format!("/srv/clients/alpha/{filler}/{middle}/{last}"))
}

// Break (bug): a long name or path not cut (overlap), the end cut instead of the middle (two same-named projects
// look alike), a tooltip on every row or repeating visible text, the time cut.
#[gpui_kit::test]
fn long_names_end_with_an_ellipsis_long_paths_are_cut_in_the_middle_and_only_a_cut_path_has_a_tooltip(
    cx: &mut TestAppContext,
) {
    let (guard, _root) = dir();
    let state = guard.path().join("state");
    let (a, b) = (long_path("billing", "app"), long_path("shipping", "app"));
    let long_name = PathBuf::from(format!("/srv/s/{}", "x".repeat(100)));
    let tiny = PathBuf::from("/srv/s/tiny");
    seed(&state, &[(tiny.clone(), 1_000), (long_name.clone(), 1_001), (b.clone(), 1_002), (a.clone(), 1_003)]);
    let app = open_1280(cx, with_check(&state, every_folder_is_there()));
    let drawn = app.drawn_rows(cx);
    let shown = app.projects(cx);
    assert_eq!(drawn.len(), 4);

    for (row, path) in [(&drawn[0], &a), (&drawn[1], &b)] {
        let full = path.display().to_string();
        assert_eq!(row.name, "app");
        assert!(row.path.starts_with("/srv/") && row.path.contains("/…/"), "start kept, middle cut: {}", row.path);
        assert!(row.path.chars().count() < full.chars().count() && row.path.chars().count() > 25, "{}", row.path);
        assert_eq!(row.tooltip.as_deref(), Some(full.as_str()), "the full path of a cut row");
    }
    assert!(drawn[0].path.ends_with("/billing/app") && drawn[1].path.ends_with("/shipping/app"), "last folders kept");
    assert_ne!(drawn[0].path, drawn[1].path, "two projects of one name stay apart");

    let name = &drawn[2].name;
    assert!(name.ends_with('…') && name.chars().count() > 20 && name.chars().count() < 100, "{name}");
    assert!(name.trim_end_matches('…').chars().all(|c| c == 'x'));
    // The path line is the full path with the name, so this one is cut too,
    // at its end (no middle folder to drop), and a cut path makes the tooltip whatever the cut place.
    let full = long_name.display().to_string();
    let path = &drawn[2].path;
    assert!(path.starts_with("/srv/s/") && path.ends_with('…') && path.chars().count() < full.chars().count(), "{path}");
    assert_eq!(drawn[2].tooltip.as_deref(), Some(full.as_str()));

    assert_eq!((drawn[3].name.as_str(), drawn[3].path.as_str(), drawn[3].tooltip.as_deref()), ("tiny", "/srv/s/tiny", None));
    for (row, shown) in drawn.iter().zip(&shown) {
        assert!(!row.time.is_empty() && !row.time.contains('…') && row.time == shown.time, "the time is never cut: {row:?}");
    }
}

// Break (bug): the filter measures the text of every row (or checks / reads the clock) on every key.
#[gpui_kit::test]
fn fifty_cut_rows_filter_in_the_frame_of_the_keystroke_without_checks_or_clock(cx: &mut TestAppContext) {
    let (guard, _root) = dir();
    let state = guard.path().join("state");
    let entries_: Vec<(PathBuf, u64)> = (0..50)
        .rev()
        .map(|i| (long_path(&format!("c{i:02}"), &format!("proj{i:02}")), 1_000 + (50 - i) as u64))
        .collect();
    seed(&state, &entries_);
    let probe = Probe::holding(vec![]);
    let release = ReleaseAtEnd(probe.clone());
    probe.release();
    let ok: Then = Arc::new(|path, _| Ok(path.to_path_buf()));
    let clock_calls = Arc::new(AtomicUsize::new(0));
    let mut projects = with_check(&state, probe.check_with(ok));
    projects.clock = counting_clock(1_700_000_000, &clock_calls);
    let zone_calls = Arc::new(AtomicUsize::new(0));
    let day = CivilTime { year: 2026, month: 12, day: 10, weekday: Weekday::Thursday, hour: 9, minute: 5 };
    projects.time = Arc::new(FixedZone { known: Vec::new(), fallback: Some(day), calls: zone_calls.clone() });
    let app = open_1280(cx, projects);
    app.wait_until("the 50 checks", cx, |_, _| probe.finished() == 50);
    assert_eq!(app.drawn_rows(cx).len(), 50);
    let (checks, clock) = (probe.total(), clock_calls.load(Ordering::SeqCst));
    let zone = zone_calls.load(Ordering::SeqCst);

    app.click("project-search", cx);
    let started = Instant::now();
    cx.update_window(app.window.into(), |_, window, cx| window.input("/c1", cx)).unwrap();
    app.one_frame(cx);
    let first = app.drawn_rows(cx);
    eprintln!("keystroke to the first frame with the filtered rows: {:?}", started.elapsed());
    let names: Vec<String> = first.iter().map(|r| r.name.clone()).collect();
    let want: Vec<String> = (10..20).map(|i| format!("proj{i}")).collect();
    assert_eq!(names, want, "the first frame after the key shows the filtered rows");
    assert!(first.iter().all(|r| r.path.contains("/…/") && r.tooltip.is_some()), "cut as the others");
    assert_eq!(probe.total(), checks, "the filter checks no folder");
    assert_eq!(clock_calls.load(Ordering::SeqCst), clock, "the filter reads no clock");
    assert_eq!(zone_calls.load(Ordering::SeqCst), zone, "the filter converts no time");

    app.keys("escape", cx);
    app.one_frame(cx);
    assert_eq!(app.drawn_rows(cx).len(), 50, "Escape: all rows in the first frame");
    drop(release);
}

// Break (bug): a result applied by index to the row that took the removed row's place.
#[gpui_kit::test]
fn a_removal_while_its_check_is_in_flight_leaves_no_stale_result_on_the_next_row(cx: &mut TestAppContext) {
    let (guard, root) = dir();
    let state = guard.path().join("state");
    let p = listed(&root, &state, &["a", "b", "c"]);
    let probe = Probe::holding(vec![p[1].clone()]);
    let _release = ReleaseAtEnd(probe.clone());
    let b = p[1].clone();
    let gone: Then = Arc::new(move |path, _| {
        if path == b {
            Err(FolderError { path: path.to_path_buf(), kind: workbench::FolderErrorKind::NotFound })
        } else {
            workbench::check_folder(path)
        }
    });
    let app = open_1280(cx, with_check(&state, probe.check_with(gone)));
    app.wait_until("the checks to start", cx, |_, _| probe.total() == 3);

    app.remove_row(1, cx);
    assert_eq!(app.project_names(cx), ["a", "c"]);
    probe.release();
    app.wait_until("the held check to end", cx, |_, _| probe.finished() == 3);
    app.settle(cx);
    assert_eq!(app.project_names(cx), ["a", "c"]);
    let c = app.shown_row("c", cx);
    assert!(!c.warning && c.name_color != MUTED, "c took b's place and must not get b's answer: {c:?}");
}

/// Common to the two tests of a failed removal: the window's list was read from `state`, which cannot be written.
fn failed_removals(cx: &mut TestAppContext, state: &Path, setup: ProjectsSetup) {
    let app = open_1280(cx, setup);
    assert_eq!(app.rows(cx), 3);
    app.remove_row(1, cx);
    app.wait_until("the save notice", cx, |a, cx| a.notices_with(CANNOT_SAVE_LIST, cx) == 1);
    app.settle(cx);
    assert_eq!(app.project_names(cx), ["a", "b", "c"], "the list does not change");
    assert_eq!(app.notices_with(CANNOT_SAVE_LIST, cx), 1);
    app.remove_row(2, cx);
    app.settle(cx);
    assert_eq!(app.notices_with(CANNOT_SAVE_LIST, cx), 1, "a second failure adds no second save notice");
    assert_eq!(app.project_names(cx), ["a", "b", "c"]);
    let other = open_1280(cx, read_setup(state));
    assert_eq!(other.project_names(cx), ["a", "b", "c"], "the next showing still has the row");
}

// Break (bug): the row vanishes here and is back at the next showing (the window dropped it before the write).
// Always runs: the state folder cannot be made, its parent being a regular file.
#[gpui_kit::test]
fn a_failed_removal_tells_it_once_and_the_row_stays_when_the_state_folder_cannot_be_made(cx: &mut TestAppContext) {
    let (guard, root) = dir();
    let seeded = guard.path().join("seeded");
    let paths = listed(&root, &seeded, &["a", "b", "c"]);
    let parent = guard.path().join("not-a-folder");
    std::fs::write(&parent, "I am a file").unwrap();
    let blocked = parent.join("state");
    let mut projects = read_setup(&seeded);
    projects.places = Some(workbench::places::Places::at(&blocked));
    failed_removals(cx, &seeded, projects);
    assert_eq!(std::fs::read_to_string(&parent).unwrap(), "I am a file", "nothing created or changed");
    assert!(!blocked.exists());
    assert_eq!(entries(&seeded), paths);
}

// Break (bug): as the test above, for a state folder that exists but cannot be written; SKIPPED where the user ignores modes.
#[gpui_kit::test]
#[cfg(unix)]
fn a_failed_removal_tells_it_once_and_the_row_stays_when_the_state_folder_is_read_only(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt;
    let (guard, root) = dir();
    let state = guard.path().join("state");
    let paths = listed(&root, &state, &["a", "b", "c"]);
    let before = bytes(&state);
    let projects = read_setup(&state);
    std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o555)).unwrap();
    struct Restore(PathBuf);
    impl Drop for Restore {
        fn drop(&mut self) {
            let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755));
        }
    }
    let _restore = Restore(state.clone());
    if std::fs::File::create(state.join("probe")).is_ok() {
        eprintln!("SKIPPED: the user writes into a read-only folder (root), nothing to check");
        return;
    }
    failed_removals(cx, &state, projects);
    assert_eq!(entries(&state), paths);
    assert_eq!(bytes(&state), before, "the file is as it was");
    assert!(list_file(&state).exists());
}

// Break (bug): removing by keyboard the only row a filter shows leaves the focus on a button that is no
// longer drawn, so typing reaches no field.
#[gpui_kit::test]
fn removing_the_only_filtered_row_by_keyboard_puts_the_focus_on_the_field(cx: &mut TestAppContext) {
    // The filter also matches the full path, whose temp folder name is random letters and digits: the text holds a
    // `-`, which no temp folder name has, so only the one folder matches (a plain "b" can match every row).
    let (_guard, _state, _paths, _probe, app) = window_on(cx, &["a", "k-b", "c"]);
    app.click("project-search", cx);
    app.type_text("-b", cx);
    app.wait_until("the filter", cx, |app, cx| app.project_names(cx) == ["k-b"]);
    app.press("tab", cx);
    app.press("tab", cx);
    assert_eq!(app.remove_focus(cx), Some(0));
    app.press_key("enter", cx);
    app.frame(cx);
    app.settle(cx);
    assert!(app.rows(cx) == 2 && app.project_names(cx).is_empty(), "the filter still shows no row");
    assert!(app.field_focused(cx), "the focus went to the search field");
    app.type_text("a", cx);
    app.wait_until("the text", cx, |app, cx| app.search_text(cx) == "-ba");
}

// Break (bug): the highlighted row painted as inactive grey while the focus is on its own x; a mouse
// click on the x moving the focus out of the field.
#[gpui_kit::test]
fn the_row_keeps_the_selection_colour_while_its_x_has_the_focus_and_a_click_leaves_the_field_focused(
    cx: &mut TestAppContext,
) {
    const SEL: u32 = 0x273555;
    let (_guard, _state, _paths, _probe, app) = window_on(cx, &["a", "b", "c", "d"]);
    // The highlighted row's x is the only one that can take the focus: a click on it must not.
    app.press("down", cx);
    app.remove_row(1, cx);
    assert!(app.field_focused(cx), "a click on the highlighted row's x leaves the focus where it was");
    app.press("tab", cx);
    app.press("tab", cx);
    assert_eq!(app.remove_focus(cx), Some(1));
    assert_eq!(app.fill(cx), Some(SEL), "list.sel while the focus is on the row's x");
    app.press_key("enter", cx);
    app.frame(cx);
    assert_eq!(app.remove_focus(cx), Some(1));
    assert_eq!(app.fill(cx), Some(SEL), "and after a removal by key");
}
