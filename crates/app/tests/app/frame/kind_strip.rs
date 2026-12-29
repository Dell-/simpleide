//! The kind strip and the empty state: the icon, its badge, hide and show, the empty state.

use super::*;

#[gpui_kit::test]
fn the_strip_with_the_terminal_icon_is_there_with_a_folder_and_not_without(cx: &mut TestAppContext) {
    let app = open(cx, None);
    assert!(!app.shows("kind-terminal", cx), "no folder: no strip");
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    assert!(app.shows("kind-terminal", cx));
}

#[gpui_kit::test]
fn the_badge_counts_the_terminals_and_follows_closes(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    app.click("new-terminal", cx);
    app.click("new-terminal", cx);
    assert_eq!(app.badge(cx), 3);
    assert_eq!(app.badge_label(cx).as_deref(), Some("3"));
    app.close_tab("sh 2", cx);
    app.wait_until("the tab to close", cx, |this, cx| this.badge(cx) == 2);
    assert_eq!(app.badge(cx), 2);
    assert_eq!(app.badge_label(cx).as_deref(), Some("2"));
}

#[test]
fn the_badge_label_is_none_at_zero_and_99_plus_above_99() {
    use ::frame::test_support::badge_label;
    assert_eq!(badge_label(0), None);
    assert_eq!(badge_label(1).as_deref(), Some("1"));
    assert_eq!(badge_label(99).as_deref(), Some("99"));
    assert_eq!(badge_label(100).as_deref(), Some("99+"));
}

#[gpui_kit::test]
fn a_hidden_terminal_can_still_be_shown_while_the_open_folder_is_gone(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    for from_empty_state in [false, true] {
        let proj = folder.join(if from_empty_state { "b" } else { "a" });
        std::fs::create_dir(&proj).unwrap();
        let app = open(cx, Some(&proj));
        app.wait_for_files("listing", cx, |a, cx| a.has_tree(cx));
        app.run("echo kept", cx);
        app.wait_for_line("kept", cx);
        app.click("kind-terminal", cx);
        app.frame(cx);
        std::fs::remove_dir(&proj).unwrap();
        app.wait_for_files("gone", cx, |a, cx| a.is_gone(cx));
        assert_eq!(app.tooltip(cx), "Show Terminal - 1 running");
        app.click(if from_empty_state { "show-terminal-empty" } else { "kind-terminal" }, cx);
        app.frame(cx);
        assert!(app.terminal_shown(cx), "the running shell is reachable again (from_empty_state: {from_empty_state})");
        assert!(app.terminal_focused(cx));
        assert!(app.terminal_text(cx).contains("kept"));
    }
}

#[gpui_kit::test]
fn a_click_on_the_focused_icon_hides_the_panel_and_keeps_the_terminals_running(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    app.click("new-terminal", cx);
    app.click("kind-terminal", cx);
    app.frame(cx);
    assert_eq!(app.icon(cx), KindState::Hidden);
    assert!(!app.terminal_shown(cx));
    assert_eq!(app.tabs(cx), ["sh 1", "sh 2"], "hidden keeps every tab");
    assert_eq!(app.active_tab(cx).as_deref(), Some("sh 2"));
    assert_eq!(app.badge(cx), 2);
    assert!(app.shows("kind-badge", cx));
    assert_eq!(app.tooltip(cx), "Show Terminal - 2 running");
    assert!(!app.shows("new-terminal", cx), "the tab strip is not drawn while the panel is hidden");
    assert!(app.has_tree(cx), "the tree stays as it was");
}

#[gpui_kit::test]
fn a_hidden_terminals_program_runs_on_and_a_click_on_the_icon_shows_it_again_with_its_screen(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    app.run("echo before", cx);
    app.wait_for_line("before", cx);
    app.run("sleep 1; echo later", cx);
    app.click("kind-terminal", cx);
    app.wait_until("the hidden program's output", cx, |this, cx| this.terminal_text(cx).contains("later"));
    app.click("kind-terminal", cx);
    app.frame(cx);
    assert_eq!(app.icon(cx), KindState::Focused);
    assert!(app.terminal_shown(cx));
    assert!(app.terminal_focused(cx), "showing focuses the active terminal");
    assert!(app.terminal_text(cx).contains("before"));
    assert_eq!(app.tooltip(cx), "Hide Terminal");
}

#[gpui_kit::test]
fn a_shown_icon_without_the_focus_focuses_the_terminal_on_a_click_and_does_not_hide(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    app.blur(cx);
    assert_eq!(app.icon(cx), KindState::Shown);
    assert_eq!(app.tooltip(cx), "Focus Terminal");
    app.click("kind-terminal", cx);
    app.frame(cx);
    assert!(app.terminal_shown(cx));
    assert!(app.terminal_focused(cx));
    assert_eq!(app.icon(cx), KindState::Focused);
    assert_eq!(app.tooltip(cx), "Hide Terminal");
}

#[gpui_kit::test]
fn closing_every_terminal_leaves_an_absent_icon_that_opens_a_new_terminal(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    app.run("exit", cx);
    app.wait_until("the panel to leave", cx, |this, cx| this.shows_empty_state(cx));
    assert!(app.shows("kind-terminal", cx), "the icon never leaves the strip");
    assert_eq!(app.icon(cx), KindState::Absent);
    assert_eq!(app.badge(cx), 0);
    assert!(!app.shows("kind-badge", cx));
    assert_eq!(app.tooltip(cx), "New Terminal");
    app.click("kind-terminal", cx);
    app.frame(cx);
    assert_eq!(app.tabs(cx), ["sh 1"]);
    assert_eq!(app.icon(cx), KindState::Focused);
    assert!(app.terminal_focused(cx));
}

#[gpui_kit::test]
fn a_shell_that_ends_while_the_panel_is_hidden_removes_the_panel_and_the_icon_turns_absent(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    app.run("sleep 1; exit", cx);
    app.click("kind-terminal", cx);
    app.wait_until("the shell to end", cx, |this, cx| this.icon(cx) == KindState::Absent);
    assert_eq!(app.badge(cx), 0);
    assert_eq!(app.empty_lines(cx)[0], "Nothing is open.");
}

#[gpui_kit::test]
fn the_absent_icon_does_nothing_while_the_open_folder_is_gone_and_says_why(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let proj = folder.join("proj");
    std::fs::create_dir(&proj).unwrap();
    let app = open(cx, Some(&proj));
    app.wait_for_files("listing", cx, |a, cx| a.has_tree(cx));
    app.run("exit", cx);
    app.wait_until("the panel to leave", cx, |this, cx| this.shows_empty_state(cx));
    std::fs::remove_dir(&proj).unwrap();
    app.wait_for_files("gone", cx, |a, cx| a.is_gone(cx));
    assert_eq!(app.tooltip(cx), "New Terminal: the folder no longer exists");
    app.click("kind-terminal", cx);
    app.click("new-terminal-empty", cx);
    assert!(app.tabs(cx).is_empty());
}

#[gpui_kit::test]
fn the_empty_state_of_a_hidden_panel_offers_show_terminal_with_the_running_count(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    app.click("new-terminal", cx);
    app.click("kind-terminal", cx);
    app.frame(cx);
    assert!(app.shows_empty_state(cx));
    let field = app.bounds_of("field", cx);
    let rounded = cx
        .update_window(app.window.into(), |_, window, _| {
            let scale = window.scale_factor();
            let radius = px(10.).scale(scale);
            window.painted_quads().iter().any(|quad| {
                quad.bounds == field.scale(scale)
                    && quad.background == gpui_kit::rgb(theme::BG_MAIN).into()
                    && quad.corner_radii.top_left == radius
                    && quad.corner_radii.top_right == radius
            })
        })
        .unwrap();
    assert!(rounded, "the empty field has the same rounded top as an open panel");
    assert_eq!(
        app.empty_lines(cx),
        ["All panels are hidden.", "Show Terminal", "2 running", "Or use the icons in the strip below."]
    );
    app.click("show-terminal-empty", cx);
    app.frame(cx);
    assert!(app.terminal_shown(cx));
    assert!(!app.shows_empty_state(cx));
    assert_eq!(app.tabs(cx), ["sh 1", "sh 2"]);
}

#[gpui_kit::test]
fn after_hiding_the_focus_is_on_the_empty_states_button_and_enter_brings_the_panel_back(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    app.click("kind-terminal", cx);
    app.frame(cx);
    assert!(!app.terminal_shown(cx));
    app.press_enter(cx);
    app.frame(cx);
    assert!(app.terminal_shown(cx));
    assert_eq!(app.tabs(cx), ["sh 1"], "the same terminal, not a new one");
    assert!(app.terminal_focused(cx));
}

#[gpui_kit::test]
fn the_focus_leaves_the_empty_states_button_when_the_window_shrinks_under_it(cx: &mut TestAppContext) {
    let (_guard, app) = three_panels(cx);
    app.click("kind-terminal", cx);
    app.click("panel-list-all", cx);
    app.frame(cx);
    assert!(app.empty_state_enabled(cx));
    assert!(app.empty_button_has_focus(cx), "an enabled button takes the focus");
    app.resize(800.0, 800.0, cx);
    app.frame(cx);
    assert!(!app.empty_state_enabled(cx));
    assert!(app.icon_has_focus(cx));
    assert!(!app.empty_button_has_focus(cx));
}

#[test]
fn only_a_resting_enabled_icon_shows_hover_and_pressed() {
    use ::frame::test_support::reacts;
    assert!(reacts(false, false));
    assert!(!reacts(true, false), "the focused entry is drawn as it is");
    assert!(!reacts(false, true), "a disabled icon does not answer the pointer");
}

#[gpui_kit::test]
fn the_terminal_icon_sits_at_the_strips_left_edge_with_its_size(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    assert_eq!(app.rect("kind-terminal", cx), (290., 767., 40., 29.));
}

#[test]
fn one_panel_or_none_acts_directly() {
    use layout::KindState::*;
    use ::frame::test_support::{IconClick::*, icon_click};
    assert_eq!(icon_click(Absent, 0, false), New);
    assert_eq!(icon_click(Absent, 0, true), Nothing);
    assert_eq!(icon_click(Hidden, 1, false), Show);
    assert_eq!(icon_click(Hidden, 1, true), Nothing);
    assert_eq!(icon_click(Shown, 1, false), Focus);
    assert_eq!(icon_click(Focused, 1, false), Hide);
}

#[test]
fn two_or_more_panels_open_the_list_in_every_state() {
    use ::frame::test_support::{IconClick, icon_click};
    for state in [KindState::Hidden, KindState::Shown, KindState::Focused] {
        assert_eq!(icon_click(state, 2, false), IconClick::OpenList);
        assert_eq!(icon_click(state, 5, false), IconClick::OpenList);
    }
}
