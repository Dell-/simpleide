//! Terminal's keys through `AppSetup`: bound once per process, whichever window opens first.

use super::*;
use crate::frame::app_setup::{init_once, window_only};

const COMPONENTS: &[contract::Component] = &[terminal_component::COMPONENT];

/// The (keystrokes, action) pairs the app holds for the Terminal's own actions (the actions are in the `terminal`
/// namespace).
fn terminal_bindings(cx: &mut TestAppContext) -> Vec<(String, String)> {
    cx.update(|cx| {
        cx.key_bindings()
            .borrow()
            .bindings()
            .filter(|binding| binding.action().name().starts_with("terminal::"))
            .map(|binding| (format!("{:?}", binding.keystrokes()), binding.action().name().to_string()))
            .collect()
    })
}

// Break (bug): the keys are bound only for the window that opened first (or bound again by every window:
// two bindings for a key). Each of the four keys has exactly one binding after two windows, and a key works in the
// second window.
#[gpui_kit::test]
fn terminal_keys_work_in_a_second_window(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let _home = init_once(cx, COMPONENTS, &Choices::all_on());
    let _first = window_only(cx, Some(&folder));
    let second = window_only(cx, Some(&folder));
    let mut actions: Vec<String> = terminal_bindings(cx).into_iter().map(|(_, action)| action).collect();
    actions.sort();
    assert_eq!(
        actions,
        ["terminal::CopySelection", "terminal::PasteClipboard", "terminal::SendBackTab", "terminal::SendTab"],
        "four actions, one binding each"
    );
    let mut keys: Vec<String> = terminal_bindings(cx).into_iter().map(|(keys, _)| keys).collect();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), 4, "four different keys");
    cx.write_to_clipboard(ClipboardItem::new_string("echo second".into()));
    second.keys("ctrl-shift-v", cx);
    second.wait_for_text("echo second", cx);
}

// Break (bug): the frame runs every component's setup, off or not. With Terminal off nothing is bound; the same
// process, then initialised with Terminal on, does bind its keys with no window open (so a setup never run fails too).
#[gpui_kit::test]
fn terminal_off_binds_nothing(cx: &mut TestAppContext) {
    let _off = init_once(cx, COMPONENTS, &Choices::off(&["terminal"]));
    assert_eq!(terminal_bindings(cx), [], "Terminal is off");
    let _on = init_once(cx, COMPONENTS, &Choices::all_on());
    assert_eq!(terminal_bindings(cx).len(), 4, "Terminal on binds its four keys at init, before any window");
}
