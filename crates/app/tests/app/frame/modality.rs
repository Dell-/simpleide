//! A press inside an open menu or popover is a press: the focus outline hides, and a key brings it back.

use super::*;
use ::frame::test_support::keyboard_input;

impl Fixture {
    fn tab_holds_focus(&self, title: &str, cx: &mut TestAppContext) -> bool {
        cx.update_window(self.window.into(), |_, window, cx| self.app.read(cx).tab_has_focus(title, window, cx))
            .unwrap()
    }
}

#[gpui_kit::test]
fn a_click_outside_the_split_menu_hides_the_tabs_outline_and_a_key_shows_it_again(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    app.blur(cx);
    for _ in 0..3 {
        app.keys("tab", cx);
    }
    assert!(app.tab_holds_focus("sh 1", cx) && app.shows(app.numbered("focus-tab", "sh 1", cx), cx), "Tab reached the tab");
    app.keys("shift-f10", cx);
    app.frame(cx);
    assert!(app.split_menu(cx).is_some());
    app.click(app.numbered("tab", "sh 1", cx), cx);
    app.frame(cx);
    assert_eq!(app.split_menu(cx), None);
    assert!(app.tab_holds_focus("sh 1", cx), "the focus went back to the tab");
    assert!(!app.shows(app.numbered("focus-tab", "sh 1", cx), cx), "the last input was a press");
    app.keys("tab", cx);
    app.keys("shift-tab", cx);
    app.frame(cx);
    assert!(app.shows(app.numbered("focus-tab", "sh 1", cx), cx), "a key shows it again");
}

#[gpui_kit::test]
fn a_click_inside_the_restart_popover_is_a_press_and_a_key_is_a_key(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    app.blur(cx);
    for _ in 0..5 {
        app.keys("tab", cx);
    }
    app.press_enter(cx);
    app.frame(cx);
    assert!(app.restart_confirm(cx).is_some());
    assert!(cx.update(|cx| keyboard_input(cx)), "keys opened it");
    cx.update_window(app.window.into(), |_, window, cx| window.click_at("restart-confirm", point(px(2.), px(2.)), cx))
        .unwrap();
    app.frame(cx);
    assert!(app.restart_confirm(cx).is_some(), "a click on the popover's own padding keeps it open");
    assert!(!cx.update(|cx| keyboard_input(cx)), "a press inside the popover hides the outline");
    app.keys("tab", cx);
    assert!(cx.update(|cx| keyboard_input(cx)), "a key shows it again");
}
