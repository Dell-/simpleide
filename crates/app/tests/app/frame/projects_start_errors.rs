//! A failed command-line folder names the list when it holds a row to choose.

use super::projects_checks_support::*;
use super::projects_support::*;
use super::*;
use ::frame::test_support::Origin;

const OLD: &str = "Choose a folder with Open Folder…";
const NEW: &str = "Choose a recent project, or a folder with Open Folder…";

// Break (bug): the toast is made before the list is read, so a list with a ready row says the text without the list.
#[gpui_kit::test]
fn a_failed_command_line_folder_with_a_ready_row_offers_the_list(cx: &mut TestAppContext) {
    let (guard, root) = dir();
    let state = guard.path().join("state");
    listed(&root, &state, &["ok"]);
    let window = open_in(cx, Some(&root.join("missing")), setup(&state, Origin::ByUser));
    window.wait_until("the toast", cx, |a, cx| a.notices(cx).len() == 1);
    assert_eq!(window.details(cx), [NEW]);
}

// Break (bug): a regression for the empty list: the new text offers a list that is not there.
#[gpui_kit::test]
fn a_failed_command_line_folder_with_an_empty_list_offers_no_list(cx: &mut TestAppContext) {
    let (guard, root) = dir();
    let state = guard.path().join("state");
    let window = open_in(cx, Some(&root.join("missing")), setup(&state, Origin::ByUser));
    window.wait_until("the toast", cx, |a, cx| a.notices(cx).len() == 1);
    window.settle(cx);
    assert_eq!(window.details(cx), [OLD]);
}

// Break (bug): a toast already shown is rewritten when a check ends later and the row turns missing.
#[gpui_kit::test]
fn a_row_that_turns_missing_later_does_not_rewrite_the_toast(cx: &mut TestAppContext) {
    let (guard, root) = dir();
    let state = guard.path().join("state");
    // The top row is highlighted, and a highlighted row is not drawn muted.
    let paths = listed(&root, &state, &["top", "ok"]);
    let window = open_in(cx, Some(&root.join("missing")), setup(&state, Origin::ByUser));
    window.wait_until("the toast", cx, |a, cx| a.notices(cx).len() == 1);
    std::fs::remove_dir(&paths[1]).unwrap();
    window.refocus(cx);
    window.wait_muted("ok", true, cx);
    assert_eq!(window.details(cx), [NEW]);
}

// Break (bug): the dialog's failure toast ignores the list: a window with a ready row says the text without the list, and
// a working window whose only row is its own project says the one that offers it.
#[gpui_kit::test]
fn a_failed_dialog_offers_the_list_only_when_a_row_can_be_chosen(cx: &mut TestAppContext) {
    let (guard, root) = dir();
    let state = guard.path().join("state");
    listed(&root, &state, &["ok"]);
    let window = open_in(cx, None, setup_with_read(&state));
    let fail = |window: &Fixture, cx: &mut TestAppContext| {
        cx.update(|cx| window.app.update(cx, |app, cx| app.dialog_failed("no xdg-desktop-portal is running", cx)));
        window.details(cx)
    };
    assert_eq!(
        fail(&window, cx),
        ["Start your desktop's portal service, run simple-ide <folder>, or choose a recent project."]
    );

    let (guard, root) = dir();
    let state = guard.path().join("state");
    let own = listed(&root, &state, &["own"]).remove(0);
    let window = open_in(cx, Some(&own), setup(&state, Origin::ByUser));
    window.wait_for_list(&state, &[&own], cx);
    window.wait_until("the list is the window's", cx, |a, cx| a.rows(cx) == 1);
    assert_eq!(fail(&window, cx), ["Start your desktop's portal service, or run simple-ide <folder>."]);
}
