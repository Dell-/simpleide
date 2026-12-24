//! The keyboard on the kind strip's icons and the tab strip's tabs and +: Tab stops, arrows,
//! Enter / Space, the focus outline.

use super::*;

impl Fixture {
    fn tab_has_focus(&self, title: &str, cx: &mut TestAppContext) -> bool {
        cx.update_window(self.window.into(), |_, window, cx| self.app.read(cx).tab_has_focus(title, window, cx))
            .unwrap()
    }

    fn plus_has_focus(&self, cx: &mut TestAppContext) -> bool {
        cx.update_window(self.window.into(), |_, window, cx| self.app.read(cx).plus_has_focus(window, cx)).unwrap()
    }

    /// From no focus, presses Tab until `reached` holds (at most 12 times): the stops before the strip (the tree)
    /// do not matter.
    pub(crate) fn tab_to(&self, cx: &mut TestAppContext, reached: impl Fn(&Self, &mut TestAppContext) -> bool) {
        self.blur(cx);
        for _ in 0..12 {
            if reached(self, cx) {
                return;
            }
            self.keys("tab", cx);
            self.frame(cx);
        }
        panic!("Tab did not reach the control in 12 presses");
    }

    fn tab_to_icon(&self, cx: &mut TestAppContext) {
        self.tab_to(cx, |app, cx| app.icon_has_focus(cx));
    }
}

fn two_tabs(cx: &mut TestAppContext) -> (tempfile::TempDir, Fixture) {
    let (guard, app) = opened(cx);
    app.click("new-terminal", cx);
    app.frame(cx);
    assert_eq!(app.tabs(cx), ["sh 1", "sh 2"]);
    (guard, app)
}

#[gpui_kit::test]
fn the_strip_icon_is_the_last_tab_stop(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    app.tab_to(cx, |app, cx| app.plus_has_focus(cx));
    app.keys("tab", cx);
    assert!(!app.icon_has_focus(cx), "Restart Terminal comes before the icons");
    app.keys("tab", cx);
    assert!(app.icon_has_focus(cx));
    app.keys("shift-tab", cx);
    assert!(!app.icon_has_focus(cx));
}

#[gpui_kit::test]
fn enter_and_space_on_the_icon_act_as_its_click(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    for key in ["enter", "space"] {
        app.tab_to_icon(cx);
        assert!(app.icon_has_focus(cx) && !app.terminal_focused(cx));
        app.press_key(key, cx);
        app.frame(cx);
        assert!(app.terminal_focused(cx), "{key}: a shown, unfocused panel takes the focus");
    }
}

#[gpui_kit::test]
fn left_and_right_on_the_lone_icon_keep_the_focus(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    app.tab_to_icon(cx);
    for key in ["left", "right"] {
        app.press_key(key, cx);
        app.frame(cx);
        assert!(app.icon_has_focus(cx), "{key}");
    }
}

#[test]
fn arrows_move_between_the_icons_and_stop_at_the_ends() {
    use ::frame::test_support::arrow_target;
    assert_eq!(arrow_target("right", 0, 3), Some(1));
    assert_eq!(arrow_target("right", 1, 3), Some(2));
    assert_eq!(arrow_target("right", 2, 3), None, "no wrap");
    assert_eq!(arrow_target("left", 2, 3), Some(1));
    assert_eq!(arrow_target("left", 0, 3), None, "no wrap");
    assert_eq!(arrow_target("right", 0, 1), None);
    assert_eq!(arrow_target("up", 1, 3), None, "only Left and Right");
}

#[gpui_kit::test]
fn each_tab_is_a_tab_stop_and_enter_or_space_selects_it(cx: &mut TestAppContext) {
    let (_guard, app) = two_tabs(cx);
    for key in ["enter", "space"] {
        app.select_tab("sh 2", cx);
        app.tab_to(cx, |app, cx| app.tab_has_focus("sh 1", cx));
        app.press_key(key, cx);
        app.frame(cx);
        assert_eq!(app.active_tab(cx).as_deref(), Some("sh 1"), "{key}");
    }
    app.tab_to(cx, |app, cx| app.tab_has_focus("sh 2", cx));
}

#[gpui_kit::test]
fn enter_or_space_on_plus_starts_a_terminal(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    for (key, count) in [("enter", 2), ("space", 3)] {
        app.tab_to(cx, |app, cx| app.plus_has_focus(cx));
        app.press_key(key, cx);
        app.frame(cx);
        assert_eq!(app.tabs(cx).len(), count, "{key}");
    }
}

#[gpui_kit::test]
fn the_focused_tab_plus_and_icon_draw_the_focus_outline_alone(cx: &mut TestAppContext) {
    let (_guard, app) = two_tabs(cx);
    let outlines = |app: &Fixture, cx: &mut TestAppContext| {
        let tabs = [app.numbered("focus-tab", "sh 1", cx), app.numbered("focus-tab", "sh 2", cx)];
        let others = ["focus-new-terminal", "focus-restart-terminal", "focus-kind-terminal"].map(str::to_string);
        tabs.into_iter()
            .chain(others)
            .filter(|id| app.shows(id.clone(), cx))
            .collect::<Vec<_>>()
    };
    assert!(outlines(&app, cx).is_empty(), "the terminal has the focus");
    app.tab_to(cx, |app, cx| app.tab_has_focus("sh 1", cx));
    assert_eq!(outlines(&app, cx), [app.numbered("focus-tab", "sh 1", cx)]);
    app.keys("tab", cx);
    app.frame(cx);
    assert_eq!(outlines(&app, cx), [app.numbered("focus-tab", "sh 2", cx)], "the tabs come in order");
    app.keys("tab", cx);
    app.frame(cx);
    assert_eq!(outlines(&app, cx), ["focus-new-terminal"], "+ follows the last tab");
    app.keys("tab", cx);
    app.frame(cx);
    assert_eq!(outlines(&app, cx), ["focus-restart-terminal"], "Restart Terminal follows +");
    app.tab_to_icon(cx);
    assert_eq!(outlines(&app, cx), ["focus-kind-terminal"]);
}

#[gpui_kit::test]
fn a_mouse_press_on_a_tab_or_plus_does_not_draw_the_outline(cx: &mut TestAppContext) {
    let (_guard, app) = two_tabs(cx);
    let pairs = [
        (app.numbered("tab", "sh 1", cx), app.numbered("focus-tab", "sh 1", cx)),
        ("new-terminal".to_string(), "focus-new-terminal".to_string()),
    ];
    for (id, outline) in pairs {
        let (x, y, w, h) = app.rect(id.clone(), cx);
        let position = gpui_kit::point(gpui_kit::px(x + w / 2.), gpui_kit::px(y + h / 2.));
        let mut window = VisualTestContext::from_window(app.window.into(), cx);
        window.simulate_event(gpui_kit::MouseDownEvent {
            button: MouseButton::Left,
            position,
            modifiers: Default::default(),
            click_count: 1,
            first_mouse: false,
        });
        window.run_until_parked();
        app.frame(cx);
        assert!(!app.shows(outline.clone(), cx), "{id}: pressed, not released");
        app.click(app.numbered("tab", "sh 2", cx), cx);
    }
}
