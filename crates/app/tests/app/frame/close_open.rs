//! Opening a project in a window whose folder is gone asks first when a terminal is busy.
//! Only a gone folder reaches `open_here` with items alive; the Open Folder button of the gone screen is the way in.

use contract::points::Running;

use super::close_support::*;
use super::*;

/// A window on `proj` (a folder inside a temporary one) with a scripted item, then the folder renamed away.
fn gone_window(cx: &mut TestAppContext) -> (Vec<tempfile::TempDir>, Fixture, PathBuf) {
    cx.executor().allow_parking();
    let ((g1, one), (g2, two)) = (dir(), dir());
    let proj = one.join("proj");
    std::fs::create_dir(&proj).unwrap();
    let target = two.join("target");
    std::fs::create_dir(&target).unwrap();
    let app = open_scripts_at(cx, size(px(1280.), px(800.)), SCRIPT_AND_TREE, &proj);
    app.wait_for_files("listing", cx, |a, cx| a.has_tree(cx));
    std::fs::rename(&proj, one.join("moved")).unwrap();
    app.wait_for_files("gone", cx, |a, cx| a.is_gone(cx));
    (vec![g1, g2], app, target)
}

const OPEN_LINES: fn(&str, &str) -> Vec<String> = |row, name| {
    [&format!("Open {name} in this window?"), row, "Opening it ends it.", "Open Project", "Cancel"]
        .map(|line| line.to_string())
        .to_vec()
};

// Breaks: a project opened over a busy terminal ends the build silently (`open_here` ends the items with no
// question); Cancel that still opens or ends; confirm that does not open. A bug.
#[gpui_kit::test]
fn opening_here_over_a_busy_terminal_asks_cancel_keeps_it_and_confirm_ends_it_and_opens(cx: &mut TestAppContext) {
    let (_guards, app, target) = gone_window(cx);
    script(1).answer(busy("cargo"));
    app.click("open-folder-gone", cx);
    app.choose(&target, cx);
    let lines = app.wait_window_question(cx);
    assert_eq!(lines, OPEN_LINES("cargo is running in script 1.", "target"));
    assert!(app.is_gone(cx), "nothing opened yet");
    assert!(!script(1).was_closed());
    assert_eq!(app.window_focus(cx).as_deref(), Some("Cancel"));

    app.click("close-dialog-cancel", cx);
    assert!(app.window_lines(cx).is_none());
    assert!(app.is_gone(cx), "Cancel keeps the gone folder's state");
    assert!(!script(1).was_closed(), "and the terminal");
    assert_eq!(app.tabs(cx), ["script 1"]);

    app.click("open-folder-gone", cx);
    app.choose(&target, cx);
    app.wait_window_question(cx);
    app.click("close-dialog-accept", cx);
    app.wait_until("the project to open", cx, |a, cx| a.folder(cx) == Some(target.clone()));
    assert!(script(1).was_closed(), "the old terminal ended");
    assert!(app.window_lines(cx).is_none());
    assert!(!app.is_gone(cx));
}

// Breaks: an idle window asked before opening (the open always goes through the Dialog). A bug: with only
// idle terminals nothing is asked.
#[gpui_kit::test]
fn opening_here_with_only_idle_terminals_opens_at_once(cx: &mut TestAppContext) {
    let (_guards, app, target) = gone_window(cx);
    app.click("open-folder-gone", cx);
    app.choose(&target, cx);
    app.wait_until("the project to open", cx, |a, cx| a.folder(cx) == Some(target.clone()));
    assert!(app.window_lines(cx).is_none());
}

// Breaks: an unknown terminal opened over silently (unknown must ask). A bug.
#[gpui_kit::test]
fn opening_here_over_a_terminal_that_cannot_be_read_asks(cx: &mut TestAppContext) {
    let (_guards, app, target) = gone_window(cx);
    script(1).answer(Running::Unknown);
    app.click("open-folder-gone", cx);
    app.choose(&target, cx);
    let lines = app.wait_window_question(cx);
    assert_eq!(lines[1], "Cannot tell whether a program is running in script 1.");
    assert!(app.is_gone(cx));
}

// Breaks: a live folder's choice asks as well, though it starts a new instance and ends nothing here. A bug.
#[gpui_kit::test]
fn a_live_folder_still_opens_a_new_instance_with_no_question(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_scripts_at(cx, size(px(1280.), px(800.)), SCRIPT_AND_TREE, &folder);
    script(1).answer(busy("cargo"));
    let (_other_guard, other) = dir();
    app.click("open-project", cx);
    app.click("open-folder", cx);
    app.choose(&other, cx);
    app.wait_until("the instance to start", cx, |a, _| a.launched.borrow().as_slice() == [other.clone()]);
    assert!(app.window_lines(cx).is_none());
    assert!(!script(1).was_closed());
}
