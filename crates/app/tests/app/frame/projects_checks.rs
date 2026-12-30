//! The checks of the list's folders and the muted rows (MC-14).

use super::projects_checks_support::*;
use super::projects_list_support::*;
use super::*;
use std::sync::Arc;
use std::os::unix::fs::PermissionsExt;
use workbench::FolderError;

/// The reasons' words.
const NOT_FOUND: &str = "Folder not found";
const NO_PERMISSION: &str = "No permission";
const NOT_A_FOLDER: &str = "Not a folder";
const CANNOT_OPEN_TITLE: &str = "Cannot open folder ";
const CANNOT_OPEN_DETAIL: &str = "Choose another project, or a folder with Open Folder…";

/// Gives the folder its mode back, so the temporary place can be removed.
struct Restore(PathBuf);

impl Drop for Restore {
    fn drop(&mut self) {
        let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755));
    }
}

// Break (bug): a wrong word for a reason, the raw error text in the slot, no icon, or the colours of a normal row.
#[gpui_kit::test]
fn a_missing_folder_shows_its_reason_and_the_icon_in_place_of_the_time(cx: &mut TestAppContext) {
    let (guard, root) = dir();
    let state = guard.path().join("state");
    let p = listed(&root, &state, &["ok", "gone", "file", "noperm"]);
    std::fs::remove_dir(&p[1]).unwrap();
    std::fs::remove_dir(&p[2]).unwrap();
    std::fs::write(&p[2], b"not a folder").unwrap();
    std::fs::set_permissions(&p[3], std::fs::Permissions::from_mode(0o000)).unwrap();
    let _restore = Restore(p[3].clone());
    let readable = std::fs::read_dir(&p[3]).is_ok();
    if readable {
        println!("SKIPPED: mode 000 does not stop this user (root?); the No permission row is not checked");
    }

    let app = open_1280(cx, read_setup(&state));
    app.wait_muted("gone", true, cx);
    app.wait_muted("file", true, cx);
    assert_eq!(app.shown_row("gone", cx).time, NOT_FOUND);
    assert_eq!(app.shown_row("file", cx).time, NOT_A_FOLDER);
    if !readable {
        app.wait_muted("noperm", true, cx);
        assert_eq!(app.shown_row("noperm", cx).time, NO_PERMISSION);
    }
    let ok = app.shown_row("ok", cx);
    assert!(!ok.warning && ok.name_color != MUTED && !ok.time.is_empty(), "a folder that is there looks normal: {ok:?}");
    assert!(![NOT_FOUND, NOT_A_FOLDER, NO_PERMISSION].contains(&ok.time.as_str()), "{ok:?}");
}

// Break (bug): a click on a muted row opens its dead folder or toasts, or changes more than the highlight.
#[gpui_kit::test]
fn a_click_on_a_muted_row_opens_nothing_and_changes_only_the_highlight(cx: &mut TestAppContext) {
    let (guard, root) = dir();
    let state = guard.path().join("state");
    let p = listed(&root, &state, &["a", "b", "c"]);
    std::fs::remove_dir(&p[1]).unwrap();
    let app = open_1280(cx, read_setup(&state));
    app.wait_muted("b", true, cx);
    assert_eq!(app.highlighted(cx), Some(0));

    app.click("project-row-1", cx);
    app.settle(cx);
    assert_eq!(app.folder(cx), None);
    assert!(app.launched.borrow().is_empty());
    assert!(app.notices(cx).is_empty(), "nothing but the highlight changes: {:?}", app.notices(cx));
    assert!(app.shown_row("b", cx).warning, "the row stays muted");
}

// Break (bug): a muted row that opens by the keys, or one that traps or skips the highlight.
#[gpui_kit::test]
fn the_keys_move_the_highlight_onto_and_past_a_muted_row_and_enter_opens_nothing(cx: &mut TestAppContext) {
    let (guard, root) = dir();
    let state = guard.path().join("state");
    let p = listed(&root, &state, &["a", "b", "c"]);
    std::fs::remove_dir(&p[1]).unwrap();
    let app = open_1280(cx, read_setup(&state));
    app.wait_muted("b", true, cx);

    app.press_key("down", cx);
    assert_eq!(app.highlighted(cx), Some(1), "Down goes onto the muted row");
    app.press_enter(cx);
    app.settle(cx);
    assert_eq!(app.folder(cx), None);
    assert!(app.launched.borrow().is_empty());
    assert!(app.notices(cx).is_empty(), "Enter changed nothing: {:?}", app.notices(cx));
    app.press_key("down", cx);
    assert_eq!(app.highlighted(cx), Some(2), "and past it");
    app.press_key("up", cx);
    app.press_key("up", cx);
    assert_eq!(app.highlighted(cx), Some(0), "Up passes it too");
}

// Break (bug): a dead row stays dead for good: no check at the refocus.
#[gpui_kit::test]
fn the_folder_back_and_the_window_refocused_makes_the_row_open_again(cx: &mut TestAppContext) {
    let (guard, root) = dir();
    let state = guard.path().join("state");
    let p = listed(&root, &state, &["a", "b"]);
    let moved = root.join("b-away");
    std::fs::rename(&p[1], &moved).unwrap();
    let app = open_1280(cx, read_setup(&state));
    app.wait_muted("b", true, cx);
    app.refocus(cx);
    app.settle(cx);
    assert!(app.shown_row("b", cx).warning, "still gone after a refocus");

    std::fs::rename(&moved, &p[1]).unwrap();
    app.refocus(cx);
    app.wait_muted("b", false, cx);
    app.click_row("b", cx);
    app.wait_until("the folder to open", cx, |a, cx| a.folder(cx).as_deref() == Some(p[1].as_path()));
}

// Break (bug): a crash or a silent no-op when the folder went after its check: the notice with its text, the row muted,
// the window kept.
#[gpui_kit::test]
fn a_folder_that_vanished_after_its_check_gives_the_open_notice_and_a_muted_row(cx: &mut TestAppContext) {
    let (guard, root) = dir();
    let state = guard.path().join("state");
    let p = listed(&root, &state, &["a", "b"]);
    let probe = Probe::real();
    let app = open_1280(cx, with_check(&state, probe.check()));
    app.wait_until("both checks", cx, |_, _| probe.finished() == 2);
    app.settle(cx);
    assert!(!app.shown_row("b", cx).warning, "the check said ready");

    std::fs::remove_dir(&p[1]).unwrap();
    app.click_row("b", cx);
    app.wait_until("the cannot-open notice", cx, |a, cx| a.notices_with(CANNOT_OPEN_TITLE, cx) == 1);
    assert!(app.details(cx).iter().any(|d| d == CANNOT_OPEN_DETAIL), "{:?}", app.details(cx));
    app.wait_muted("b", true, cx);
    assert_eq!(app.shown_row("b", cx).time, NOT_FOUND);
    assert!(!app.is_gone(cx));
    assert_eq!(app.folder(cx), None);
}

// Break (bug): a check that never returns (a dead mount) holds the window: it must draw and answer a key
// while the check is still held, show normal rows (no spinner), and closing must not wait for the check.
#[gpui_kit::test]
fn a_check_that_never_returns_leaves_the_window_alive_and_the_rows_normal(cx: &mut TestAppContext) {
    let (guard, root) = dir();
    let state = guard.path().join("state");
    listed(&root, &state, &["a", "b", "c"]);
    let probe = Probe::holding(vec![]);
    let _release = ReleaseAtEnd(probe.clone());
    let app = open_1280(cx, with_check(&state, probe.check()));
    app.wait_until("the checks to start", cx, |_, _| probe.total() == 3);

    app.answers_a_key_while_held(&probe, cx);
    for row in app.projects(cx) {
        assert!(!row.warning && row.name_color != MUTED, "{row:?}");
        assert!(![NOT_FOUND, NOT_A_FOLDER, NO_PERMISSION].contains(&row.time.as_str()), "{row:?}");
    }
    let closing = Instant::now();
    cx.update_window(app.window.into(), |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();
    assert!(closing.elapsed() < Duration::from_secs(1), "closing waited for the check: {:?}", closing.elapsed());
}

// Break (bug): threads grow with each showing: a path still in flight gets a second check at the refocus; or the
// refocus never checks again once the first has ended.
#[gpui_kit::test]
fn a_refocus_starts_no_second_check_for_a_path_in_flight(cx: &mut TestAppContext) {
    let (guard, root) = dir();
    let state = guard.path().join("state");
    // The held row is the second: the first row is highlighted, and a highlighted row is not drawn muted.
    let p = listed(&root, &state, &["first", "only"]);
    let probe = Probe::holding(vec![p[1].clone()]);
    let _release = ReleaseAtEnd(probe.clone());
    let gone: Then = Arc::new(|path, _| Err(FolderError { path: path.to_path_buf(), kind: workbench::FolderErrorKind::NotFound }));
    let app = open_1280(cx, with_check(&state, probe.check_with(gone)));
    app.wait_until("both checks to start", cx, |_, _| probe.total() == 2);

    app.refocus(cx);
    app.refocus(cx);
    app.settle(cx);
    assert_eq!(probe.calls_for(&p[1]), 1, "one check in flight per path");

    probe.release();
    app.wait_muted("only", true, cx);
    app.refocus(cx);
    app.wait_until("a new check after the first ended", cx, |_, _| probe.calls_for(&p[1]) >= 2);
}

// Break (bug): idle polling: a check with no showing or refocus (a timer), or a check for a list that is not
// shown (a window that has a folder).
#[gpui_kit::test]
fn nothing_is_checked_while_the_list_is_not_shown_and_no_timer_runs(cx: &mut TestAppContext) {
    let (guard, root) = dir();
    let state = guard.path().join("state");
    listed(&root, &state, &["a", "b", "c"]);
    let probe = Probe::real();
    let app = open_1280(cx, with_check(&state, probe.check()));
    app.wait_until("the checks of the showing", cx, |_, _| probe.finished() == 3);
    app.settle(cx);
    cx.executor().advance_clock(Duration::from_secs(3600));
    app.settle(cx);
    assert_eq!(probe.total(), 3, "an hour of nothing starts no check");

    let (other, folder) = dir();
    let quiet = Probe::real();
    let mut projects = super::projects_support::setup(&other.path().join("state"), ::frame::test_support::Origin::ByUser);
    seed(&other.path().join("state"), &numbered(2));
    projects.check = quiet.check();
    let window = super::projects_support::open_in(cx, Some(&folder), projects);
    window.refocus(cx);
    cx.executor().advance_clock(Duration::from_secs(3600));
    window.settle(cx);
    assert_eq!(quiet.total(), 0, "a window with a folder shows no list, so it checks nothing");
}

/// A choice joins the check in flight. `vanish`: the folder is gone when the check ends.
fn joined_choice(cx: &mut TestAppContext, vanish: bool) {
    let (guard, root) = dir();
    let state = guard.path().join("state");
    let p = listed(&root, &state, &["a", "b"]);
    let probe = Probe::holding(vec![]);
    let _release = ReleaseAtEnd(probe.clone());
    let app = open_1280(cx, with_check(&state, probe.check()));
    app.wait_until("both checks to start", cx, |_, _| probe.total() == 2);

    app.click_row("b", cx);
    app.settle(cx);
    assert_eq!(probe.calls_for(&p[1]), 1, "the choice joined the check in flight");
    app.answers_a_key_while_held(&probe, cx);
    assert_eq!(app.folder(cx), None);

    if vanish {
        std::fs::remove_dir(&p[1]).unwrap();
    }
    probe.release();
    if vanish {
        app.wait_until("the cannot-open notice", cx, |a, cx| a.notices_with(CANNOT_OPEN_TITLE, cx) == 1);
        app.wait_muted("b", true, cx);
        assert_eq!(app.folder(cx), None);
    } else {
        app.wait_until("the row to open", cx, |a, cx| a.folder(cx).as_deref() == Some(p[1].as_path()));
    }
    assert_eq!(probe.calls_for(&p[1]), 1, "still one check for the path");
}

// Break (bug): a second check per path for a choice; the joined check's success does not open the row.
#[gpui_kit::test]
fn a_choice_joins_the_check_in_flight_and_opens_the_row_when_it_finds_the_folder(cx: &mut TestAppContext) {
    joined_choice(cx, false);
}

// Break (bug): the joined check's failure opens anyway or shows nothing: a notice and a muted row are due.
#[gpui_kit::test]
fn a_choice_joined_to_a_check_that_fails_shows_the_open_notice_and_mutes_the_row(cx: &mut TestAppContext) {
    joined_choice(cx, true);
}

// Break (bug): a window stuck behind a dead mount: a later choice of another row must open that row, and the first
// choice's late answer must not open its folder afterwards.
#[gpui_kit::test]
fn a_choice_of_another_row_replaces_a_choice_whose_check_never_returns(cx: &mut TestAppContext) {
    let (guard, root) = dir();
    let state = guard.path().join("state");
    let p = listed(&root, &state, &["a", "b"]);
    let probe = Probe::holding(vec![p[0].clone()]);
    let _release = ReleaseAtEnd(probe.clone());
    let app = open_1280(cx, with_check(&state, probe.check()));
    app.wait_until("the checks", cx, |_, _| probe.total() == 2);
    app.click_row("a", cx);
    app.settle(cx);
    assert_eq!(app.folder(cx), None);

    app.click_row("b", cx);
    app.wait_until("b to open", cx, |a, cx| a.folder(cx).as_deref() == Some(p[1].as_path()));
    probe.release();
    app.settle(cx);
    assert_eq!(app.folder(cx).as_deref(), Some(p[1].as_path()));
    assert!(app.launched.borrow().is_empty(), "the replaced choice opened nothing: {:?}", app.launched.borrow());
}

// Break (bug): a check that panics leaves its path stuck "checking": a later choice is swallowed.
#[gpui_kit::test]
fn a_check_that_panics_does_not_leave_its_path_in_flight(cx: &mut TestAppContext) {
    let (guard, root) = dir();
    let state = guard.path().join("state");
    let p = listed(&root, &state, &["a", "b"]);
    let probe = Probe::holding(vec![p[0].clone()]);
    let _release = ReleaseAtEnd(probe.clone());
    let panics: Then = Arc::new(|path, number| {
        assert!(number > 0, "this check panics, as a bug in a check would");
        workbench::check_folder(path)
    });
    let app = open_1280(cx, with_check(&state, probe.check_with(panics)));
    app.wait_until("the checks", cx, |_, _| probe.total() == 2);
    app.click_row("a", cx);
    probe.release();
    app.wait_until("both calls ended", cx, |_, _| probe.finished() == 2);
    app.settle(cx);
    assert_eq!(app.folder(cx), None, "a panicked check opens nothing");
    assert!(!app.is_gone(cx));

    app.click_row("a", cx);
    app.wait_until("a new check", cx, |_, _| probe.calls_for(&p[0]) == 2);
    app.wait_until("the row to open", cx, |a, cx| a.folder(cx).as_deref() == Some(p[0].as_path()));
}

// Break (bug): a path written twice in the list file shows two rows; the first (most recent)
// entry's time must stay.
#[gpui_kit::test]
fn a_path_repeated_in_the_list_file_shows_one_row_with_the_first_entry(cx: &mut TestAppContext) {
    let (guard, _root) = dir();
    let (dup, clean) = (guard.path().join("dup"), guard.path().join("clean"));
    let (a, b) = (PathBuf::from("/srv/dup/a"), PathBuf::from("/srv/dup/b"));
    seed(&clean, &[(b.clone(), 1_500), (a.clone(), 2_000)]);
    seed(&dup, &[(b, 1_500), (a, 2_000)]);
    let mut text = std::fs::read_to_string(dup.join("recent-projects")).unwrap();
    text.push_str("project = /srv/dup/a\nopened = 1000\n");
    std::fs::write(dup.join("recent-projects"), text).unwrap();

    // Held checks keep the rows unmuted, so the time words are what the list file says.
    let held = Probe::holding(vec![]);
    let _release = ReleaseAtEnd(held.clone());
    let want = open_1280(cx, with_check(&clean, held.check()));
    assert_eq!(want.project_names(cx), ["a", "b"]);
    let want_time = want.shown_row("a", cx).time;
    let app = open_1280(cx, with_check(&dup, held.check()));
    assert_eq!(app.project_names(cx), ["a", "b"], "one row per path");
    assert_eq!(app.shown_row("a", cx).time, want_time, "the first entry wins");
}
