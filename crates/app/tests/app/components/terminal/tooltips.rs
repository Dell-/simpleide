//! A tooltip that only repeats a control's visible label is not shown; a disabled control's reason
//! stays.

use super::*;

impl Fixture {
    fn empty_tooltip(&self, cx: &mut TestAppContext) -> Option<String> {
        cx.update(|cx| self.app.read(cx).empty_tooltip(cx))
    }
}

#[gpui_kit::test]
fn the_empty_states_enabled_button_has_no_tooltip_repeating_its_label(cx: &mut TestAppContext) {
    let (_guard, app) = three_panels(cx);
    app.click("kind-terminal", cx);
    app.click("panel-list-all", cx);
    app.frame(cx);
    assert!(app.empty_state_enabled(cx));
    assert_eq!(app.empty_tooltip(cx), None, "Show Terminal");
    let (_guard, app) = opened(cx);
    app.run("exit", cx);
    app.wait_until("the panel to leave", cx, |this, cx| this.shows_empty_state(cx));
    assert_eq!(app.empty_tooltip(cx), None, "New Terminal");
}

#[gpui_kit::test]
fn the_empty_states_disabled_button_tooltip_gives_the_reason(cx: &mut TestAppContext) {
    let (_guard, app) = three_panels(cx);
    app.resize(800.0, 800.0, cx);
    app.click("kind-terminal", cx);
    app.click("panel-list-all", cx);
    app.frame(cx);
    assert!(!app.empty_state_enabled(cx));
    assert_eq!(app.empty_tooltip(cx).as_deref(), Some("Show Terminal: not enough room"));
}

#[gpui_kit::test]
fn the_empty_states_new_terminal_button_says_why_when_the_folder_is_gone(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let proj = folder.join("proj");
    std::fs::create_dir(&proj).unwrap();
    let app = open(cx, Some(&proj));
    app.wait_for_files("listing", cx, |a, cx| a.has_tree(cx));
    app.run("exit", cx);
    app.wait_until("the panel to leave", cx, |this, cx| this.shows_empty_state(cx));
    std::fs::remove_dir(&proj).unwrap();
    app.wait_for_files("gone", cx, |a, cx| a.is_gone(cx));
    assert_eq!(app.empty_tooltip(cx).as_deref(), Some("New Terminal: the folder no longer exists"));
}
