//! What the window's keys of macOS do; the keys themselves are bound there only.

use workbench::shortcuts::System;

use super::process_init::{init_on_once, window_only};
use super::*;

static TERMINAL: &[contract::Component] = &[terminal_component::COMPONENT];

impl Fixture {
    pub(super) fn window_action(&self, name: &str, cx: &mut TestAppContext) {
        let action = cx.update(|cx| cx.build_action(name, None)).unwrap();
        cx.update_window(self.window.into(), |_, window, cx| window.dispatch_action(action, cx)).unwrap();
        cx.run_until_parked();
    }
}

// Breaks (bug, data loss): Cmd+W closes another tab, or a busy one without its question; Cmd+Q ends a running program
// without the window's question, or does nothing.
#[gpui_kit::test]
fn close_tab_and_quit_ask_as_the_buttons_do(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let _home = init_on_once(cx, TERMINAL, System::Macos);
    let app = window_only(cx, Some(&folder));
    app.click("new-terminal", cx);
    app.keys("cmd-w", cx);
    app.wait_until("the active tab to close", cx, |this, cx| this.tabs(cx) == ["sh 1"]);
    app.run("sleep 100", cx);
    app.wait_until("the tab's question", cx, |this, cx| {
        if this.tab_lines(cx).is_none() {
            this.keys("cmd-w", cx);
        }
        this.tab_lines(cx).is_some()
    });
    assert_eq!(app.tabs(cx), ["sh 1"]);
    app.keys("cmd-q", cx);
    app.wait_until("the window's question", cx, |this, cx| this.window_lines(cx).is_some());
    app.keys("cmd-w", cx);
    assert!(app.window_lines(cx).is_some() && app.tab_lines(cx).is_none(), "the tab behind the question stays");
}

// Breaks (bug): with no tab left Cmd+W does nothing.
#[gpui_kit::test]
fn close_tab_without_a_tab_closes_the_window(cx: &mut TestAppContext) {
    let _home = init_on_once(cx, TERMINAL, System::Macos);
    let app = window_only(cx, None);
    app.keys("cmd-w", cx);
    // The fixture's own waits need the window.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !cx.windows().is_empty() {
        assert!(std::time::Instant::now() < deadline, "the window stays");
        std::thread::sleep(std::time::Duration::from_millis(10));
        cx.run_until_parked();
    }
}

// Breaks (bug): off macOS, where the window is not the app's to close by a tab's act, it goes with the last tab.
#[gpui_kit::test]
fn close_tab_without_a_tab_leaves_the_window_off_macos(cx: &mut TestAppContext) {
    let _home = init_on_once(cx, TERMINAL, System::Linux);
    let app = window_only(cx, None);
    app.window_action("window::CloseTab", cx);
    assert_eq!(cx.windows().len(), 1);
}
