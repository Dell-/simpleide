//! A change of a key while the app runs.

use ::frame::test_support::{change_shortcuts, set_keyboard_layout, set_shortcut_levels, watch_shortcuts};
use gpui_kit::TestAppContext;
use workbench::shortcuts::{Edit, Key, Level, Levels, System};

use super::*;

pub(crate) fn given(row: &str, key: &str) -> Vec<Edit> {
    let key = Key::parse(key).expect("a key");
    vec![Edit { row: row.to_string(), keys: Some(vec![key]), moved: Vec::new() }]
}

pub(crate) fn change(at: Level, edits: Vec<Edit>, cx: &mut TestAppContext) -> Vec<Edit> {
    cx.update(|cx| change_shortcuts(cx, at, edits))
}

// Break (bug): a changed key waits for a restart, the old one stays bound, a project's key does not win over the
// user's, or the undo does not restore what was there.
#[gpui_kit::test]
fn a_changed_key_acts_at_the_next_press_and_the_undo_takes_it_back(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::write(folder.join("a.txt"), "one").unwrap();
    let _home = init_on_once(cx, WITH_PROBE, System::Linux);
    let app = window_only(cx, Some(&folder));
    app.click(("row", 0_usize), cx);
    done();

    let global = change(Level::Global, given("probe-window", "f9"), cx);
    assert_eq!(press(&app, "f9", cx), ["window"]);
    assert!(press(&app, "f7", cx).is_empty(), "the old key is still bound");

    let project = change(Level::Project, given("probe-window", "f10"), cx);
    assert_eq!(press(&app, "f10", cx), ["window"]);
    assert!(press(&app, "f9", cx).is_empty(), "the project's key does not win");

    change(Level::Project, project, cx);
    assert_eq!(press(&app, "f9", cx), ["window"]);
    assert!(press(&app, "f10", cx).is_empty());

    change(Level::Global, global, cx);
    assert_eq!(press(&app, "f7", cx), ["window"]);
    assert!(press(&app, "f9", cx).is_empty());
}

// Break (bug): binding again loses the keys of the kit and of the other rows, or brings back a key of the kit that the
// changed row had replaced.
#[gpui_kit::test]
fn a_change_keeps_the_other_keys_of_a_text(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let file = folder.join("a.txt");
    std::fs::write(&file, "one").unwrap();
    let _home = init_on_once(cx, TEXTS, System::Linux);
    let app = window_only(cx, Some(&file));
    app.wait_for_editor_text("one", cx);
    let copied = |cx: &mut TestAppContext| cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();

    change(Level::Global, given("close-tab", "f9"), cx);
    app.keys("ctrl-a ctrl-insert", cx);
    assert_eq!(copied(cx), "one");
    app.keys("end ctrl-v shift-insert", cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("oneoneone"));

    change(Level::Global, given("copy", "f8"), cx);
    app.keys("ctrl-a ctrl-c", cx);
    assert_eq!(copied(cx), "one", "the replaced key still copies");
    app.keys("f8", cx);
    assert_eq!(copied(cx), "oneoneone");
}

// Break (bug): a change is not told to whoever writes it, levels that were read are told as a change and written back,
// or the same levels read again bind and redraw once more.
#[gpui_kit::test]
fn a_change_is_told_and_levels_that_are_set_are_not(cx: &mut TestAppContext) {
    let _home = init_on_once(cx, WITH_PROBE, System::Linux);
    let seen = cx.update(watch_shortcuts);

    let mut levels = Levels::default();
    levels.global.apply(&given("probe-window", "f9"));
    cx.update(|cx| set_shortcut_levels(cx, levels.clone()));
    assert_eq!((seen.borrow().notified, seen.borrow().changed.len()), (1, 0));
    assert_eq!(bound(&[InWindow.name()], cx)[0].1, "f9");

    cx.update(|cx| set_shortcut_levels(cx, levels));
    assert_eq!(seen.borrow().notified, 1);

    let edits = given("probe-window", "f10");
    let undo = change(Level::Project, edits.clone(), cx);
    assert_eq!(seen.borrow().changed, [(Level::Project, edits)]);
    assert_eq!(undo, [Edit { row: "probe-window".to_string(), keys: None, moved: Vec::new() }]);
}

// Break (bug): binding again for a changed key forgets the layout, so under a Ukrainian one a sign or the new key is
// dead until the layout changes once more.
#[gpui_kit::test]
fn a_change_under_a_ukrainian_layout_keeps_the_keys_it_reports(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::write(folder.join("a.txt"), "one").unwrap();
    let _home = init_on_once(cx, WITH_SIGNS, System::Linux);
    let app = window_only(cx, Some(&folder));
    app.click(("row", 0_usize), cx);
    done();

    cx.update(|cx| set_keyboard_layout("Ukrainian", cx));
    change(Level::Global, given("tick", "ctrl-$"), cx);
    assert_eq!(press(&app, "ctrl-;", cx), ["tick"], "the changed key, as the layout reports it");
    assert_eq!(press(&app, "ctrl-^", cx), ["tilde"], "another row's sign, as the layout reports it");
}
