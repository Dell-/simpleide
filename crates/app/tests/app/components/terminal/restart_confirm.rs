//! Restart Terminal asks first.

use super::*;

const CONFIRM_TITLE: &str = "Restart terminal?";

impl Fixture {
    pub(crate) fn restart_confirm(&self, cx: &mut TestAppContext) -> Option<Vec<String>> {
        cx.update(|cx| self.app.read(cx).restart_confirm(cx))
    }

    /// The label of the popover's button that has the keyboard focus.
    pub(crate) fn confirm_focus(&self, cx: &mut TestAppContext) -> Option<String> {
        cx.update_window(self.window.into(), |_, window, cx| self.app.read(cx).restart_confirm_focus(window, cx))
            .unwrap()
    }

    /// Restart Terminal, then the popover's Restart.
    pub(crate) fn restart(&self, cx: &mut TestAppContext) {
        self.click("restart-terminal", cx);
        self.click("restart-confirm-restart", cx);
    }

    /// An open folder and a shell with `marker` on its screen.
    pub(crate) fn marked(cx: &mut TestAppContext) -> (tempfile::TempDir, Fixture) {
        let (guard, app) = opened(cx);
        app.run("echo marker", cx);
        app.wait_for_line("marker", cx);
        (guard, app)
    }

    /// The popover is closed and the same shell is still there: its screen is not cleared and it still answers. `way` is
    /// how it was closed; the word echoed differs per way, so an earlier answer in the same window does not pass for it.
    pub(crate) fn assert_cancelled(&self, way: &str, cx: &mut TestAppContext) {
        self.frame(cx);
        assert_eq!(self.restart_confirm(cx), None, "{way}: the popover is closed");
        assert!(self.terminal_focused(cx), "{way}: the focus is back in the terminal");
        assert!(self.terminal_text(cx).contains("marker"), "{way}: the screen is not cleared");
        self.run(&format!("echo alive-{way}"), cx);
        self.wait_for_line(&format!("alive-{way}"), cx);
        assert!(self.terminal_text(cx).contains("marker"), "{way}: still the old session");
    }
}

#[gpui_kit::test]
fn restart_terminal_opens_a_popover_naming_the_tab_with_cancel_focused_and_restarts_nothing(cx: &mut TestAppContext) {
    let (_guard, app) = Fixture::marked(cx);
    assert_eq!(app.restart_confirm(cx), None);
    app.click("restart-terminal", cx);
    app.frame(cx);
    let detail = "The programs running in sh 1 will be ended and its screen cleared.";
    assert_eq!(app.restart_confirm(cx), Some(vec![CONFIRM_TITLE.to_string(), detail.to_string()]));
    assert_eq!(app.confirm_focus(cx).as_deref(), Some("Cancel"));
    assert!(app.terminal_text(cx).contains("marker"), "nothing restarted");
    assert_eq!(app.tabs(cx), ["sh 1"]);
}

#[gpui_kit::test]
fn the_popover_sits_below_the_button_with_its_right_edge_on_the_buttons(cx: &mut TestAppContext) {
    let (_guard, app) = Fixture::marked(cx);
    app.click("restart-terminal", cx);
    app.frame(cx);
    let button = app.rect("restart-terminal", cx);
    let popover = app.rect("restart-confirm", cx);
    assert!((popover.2 - 300.0).abs() < 0.5, "300 px wide: {popover:?}");
    assert!((popover.0 - 972.0).abs() < 1.5 && (popover.1 - 66.0).abs() < 1.5, "at 972, 66: {popover:?}");
    assert!((popover.0 + popover.2 - (button.0 + button.2)).abs() < 1.5, "right edges meet: {popover:?} {button:?}");
    assert!((popover.1 - (button.1 + button.3) - 4.0).abs() < 1.5, "a 4 px gap below the button");
}

#[gpui_kit::test]
fn the_popovers_buttons_lie_at_least_60_px_below_the_click_point(cx: &mut TestAppContext) {
    let (_guard, app) = Fixture::marked(cx);
    app.click("restart-terminal", cx);
    app.frame(cx);
    let button = app.rect("restart-terminal", cx);
    let click_y = button.1 + button.3 / 2.0;
    for id in ["restart-confirm-restart", "restart-confirm-cancel"] {
        let top = app.rect(id, cx).1;
        assert!(top - click_y >= 60.0, "{id} top {top} is less than 60 px below the click at {click_y}");
    }
}

type CloseWay = fn(&Fixture, &mut TestAppContext);

#[gpui_kit::test]
fn every_way_of_closing_the_popover_restarts_nothing(cx: &mut TestAppContext) {
    let (_guard, app) = Fixture::marked(cx);
    let ways: [(&str, CloseWay); 5] = [
        ("cancel", |app, cx| app.click("restart-confirm-cancel", cx)),
        ("escape", |app, cx| {
            app.frame(cx);
            app.keys("escape", cx);
        }),
        ("button", |app, cx| app.click("restart-terminal", cx)),
        ("enter", |app, cx| {
            app.frame(cx);
            app.press_enter(cx);
        }),
        // Last: the window stays resized.
        ("resize", |app, cx| {
            app.frame(cx);
            app.resize(1000., 700., cx);
        }),
    ];
    for (way, close) in ways {
        app.click("restart-terminal", cx);
        close(&app, cx);
        app.assert_cancelled(way, cx);
    }
}

#[gpui_kit::test]
fn a_click_outside_closes_the_popover_and_does_nothing_else(cx: &mut TestAppContext) {
    let (_guard, app) = Fixture::marked(cx);
    app.click("new-terminal", cx);
    assert_eq!(app.active_tab(cx).as_deref(), Some("sh 2"));
    app.click("restart-terminal", cx);
    app.click(app.numbered("tab", "sh 1", cx), cx);
    app.frame(cx);
    assert_eq!(app.restart_confirm(cx), None);
    assert_eq!(app.active_tab(cx).as_deref(), Some("sh 2"), "the click did not select the tab");
    app.click(app.numbered("tab", "sh 1", cx), cx);
    assert_eq!(app.active_tab(cx).as_deref(), Some("sh 1"), "the next click does");
    assert!(app.terminal_text(cx).contains("marker"), "nothing restarted");
}

#[gpui_kit::test]
fn the_popovers_restart_button_restarts_and_the_focus_goes_to_the_terminal(cx: &mut TestAppContext) {
    let (_guard, app) = Fixture::marked(cx);
    app.click("restart-terminal", cx);
    app.click("restart-confirm-restart", cx);
    app.frame(cx);
    assert_eq!(app.restart_confirm(cx), None);
    assert_eq!(app.tabs(cx), ["sh 1"]);
    app.wait_until("the cleared screen", cx, |this, cx| {
        let text = this.terminal_text(cx);
        !text.trim().is_empty() && !text.contains("marker")
    });
    assert!(app.terminal_focused(cx));
}

#[gpui_kit::test]
fn tab_moves_between_the_buttons_inside_the_popover_and_enter_uses_the_focused_one(cx: &mut TestAppContext) {
    let (_guard, app) = Fixture::marked(cx);
    app.click("restart-terminal", cx);
    app.frame(cx);
    app.keys("tab", cx);
    assert_eq!(app.confirm_focus(cx).as_deref(), Some("Restart"));
    app.keys("tab", cx);
    assert_eq!(app.confirm_focus(cx).as_deref(), Some("Cancel"), "the focus stays inside");
    app.keys("shift-tab", cx);
    assert_eq!(app.confirm_focus(cx).as_deref(), Some("Restart"));
    app.press_enter(cx);
    app.frame(cx);
    assert_eq!(app.restart_confirm(cx), None);
    app.wait_until("the cleared screen", cx, |this, cx| {
        let text = this.terminal_text(cx);
        !text.trim().is_empty() && !text.contains("marker")
    });
}

#[gpui_kit::test]
fn keys_typed_while_the_popover_is_open_do_not_reach_the_shell(cx: &mut TestAppContext) {
    let (_guard, app) = Fixture::marked(cx);
    app.click("restart-terminal", cx);
    app.frame(cx);
    app.keys("z q", cx);
    app.keys("escape", cx);
    app.assert_cancelled("typed", cx);
    assert!(!app.terminal_text(cx).contains("zq"), "{:?}", app.terminal_text(cx));
}

#[gpui_kit::test]
fn output_arriving_while_the_popover_is_open_is_drawn(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    app.run("(sleep 1; echo late) &", cx);
    app.click("restart-terminal", cx);
    app.wait_for_line("late", cx);
    assert!(app.restart_confirm(cx).is_some(), "still open");
}

#[gpui_kit::test]
fn the_popover_closes_when_its_terminal_ends(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    app.click("new-terminal", cx);
    app.run("(sleep 1; kill -9 $$) &", cx);
    app.click("restart-terminal", cx);
    assert!(app.restart_confirm(cx).is_some());
    app.wait_until("the tab to close", cx, |this, cx| this.tabs(cx) == ["sh 1"]);
    assert_eq!(app.restart_confirm(cx), None);
}

#[gpui_kit::test]
fn restart_in_the_second_panel_asks_about_and_restarts_that_panels_tab(cx: &mut TestAppContext) {
    let (_guard, app) = Fixture::marked(cx);
    let first = app.panels(cx)[0].id;
    let second = app.split(first, cx);
    app.run("echo second", cx);
    app.wait_for_line("second", cx);
    app.click_in(second, "restart-terminal", cx);
    app.frame(cx);
    let detail = "The programs running in sh 2 will be ended and its screen cleared.";
    assert_eq!(app.restart_confirm(cx), Some(vec![CONFIRM_TITLE.to_string(), detail.to_string()]));
    app.click("restart-confirm-restart", cx);
    app.wait_until("the cleared screen", cx, |this, cx| {
        let text = this.terminal_text(cx);
        !text.trim().is_empty() && !text.contains("second")
    });
    assert_eq!(app.panels(cx)[1].tabs, ["sh 2"]);
    app.click_in(first, "restart-terminal", cx);
    app.click("restart-confirm-cancel", cx);
    app.select_tab("sh 1", cx);
    assert!(app.terminal_text(cx).contains("marker"), "the first panel's shell was not restarted");
}

#[gpui_kit::test]
fn the_popover_closes_when_the_window_loses_the_focus_and_nothing_restarts(cx: &mut TestAppContext) {
    let (_guard, app) = Fixture::marked(cx);
    // The headless window starts without being the platform's active one.
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    cx.run_until_parked();
    app.click("restart-terminal", cx);
    app.frame(cx);
    VisualTestContext::from_window(app.window.into(), cx).deactivate_window();
    app.frame(cx);
    assert_eq!(app.restart_confirm(cx), None);
    assert!(app.terminal_text(cx).contains("marker"), "nothing restarted");
}

#[gpui_kit::test]
fn the_popover_closes_when_the_open_folder_goes_and_nothing_restarts(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let proj = folder.join("proj");
    std::fs::create_dir(&proj).unwrap();
    let app = open(cx, Some(&proj));
    app.wait_for_files("listing", cx, |a, cx| a.has_tree(cx));
    app.run("echo marker", cx);
    app.wait_for_line("marker", cx);
    app.click("restart-terminal", cx);
    assert!(app.restart_confirm(cx).is_some());
    std::fs::remove_dir(&proj).unwrap();
    app.wait_for_files("gone", cx, |a, cx| a.is_gone(cx));
    assert_eq!(app.restart_confirm(cx), None);
    assert!(app.terminal_text(cx).contains("marker"), "nothing restarted");
}

#[gpui_kit::test]
fn space_uses_the_focused_button_of_the_popover(cx: &mut TestAppContext) {
    let (_guard, app) = Fixture::marked(cx);
    app.click("restart-terminal", cx);
    app.frame(cx);
    app.press_key("space", cx);
    app.assert_cancelled("space", cx);
    app.click("restart-terminal", cx);
    app.frame(cx);
    app.keys("tab", cx);
    app.press_key("space", cx);
    app.frame(cx);
    assert_eq!(app.restart_confirm(cx), None);
    app.wait_until("the cleared screen", cx, |this, cx| {
        let text = this.terminal_text(cx);
        !text.trim().is_empty() && !text.contains("marker")
    });
}

#[gpui_kit::test]
fn the_primary_button_is_the_accent_with_white_text(cx: &mut TestAppContext) {
    let _app = opened(cx);
    cx.update(|cx| {
        let theme = gpui_kit::component::ActiveTheme::theme(cx);
        // The Button paints from the tokens (the text from the colour): the edit of the colours must have reached them.
        let background = |hex: u32| gpui_kit::Background::from(gpui_kit::Hsla::from(gpui_kit::rgb(hex)));
        assert_eq!(theme.tokens.button_primary.background, background(0x0078d4));
        assert_eq!(theme.tokens.button_primary_hover.background, background(0x026ec1));
        assert_eq!(theme.tokens.button_primary_active.background, background(0x0078d4));
        let colors = &theme.colors;
        let rgb = |hex: u32| gpui_kit::Hsla::from(gpui_kit::rgb(hex));
        assert_eq!(colors.button_primary_foreground, rgb(0xffffff));
    });
}
