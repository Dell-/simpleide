//! Terminal's keys are bound once per process, whichever window opens first.

use super::*;
use crate::frame::process_init::{init_once, window_only};

/// Windows has Ctrl+C and Ctrl+V besides; macOS has its Cmd keys and the two Tabs.
const KEYS: usize = if cfg!(windows) {
    8
} else if cfg!(target_os = "macos") {
    4
} else {
    6
};
const PASTE: &str = if cfg!(target_os = "macos") { "cmd-v" } else { "ctrl-shift-v" };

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
// two bindings for a key). Each key has exactly one binding after two windows, and a key works in the
// second window.
#[gpui_kit::test]
fn terminal_keys_work_in_a_second_window(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let _home = init_once(cx, COMPONENTS, &Choices::all_on());
    let _first = window_only(cx, Some(&folder));
    let second = window_only(cx, Some(&folder));
    let bound = terminal_bindings(cx);
    let mut keys: Vec<&String> = bound.iter().map(|(keys, _)| keys).collect();
    keys.sort();
    keys.dedup();
    assert_eq!((keys.len(), bound.len()), (KEYS, KEYS), "every key has one binding");
    cx.write_to_clipboard(ClipboardItem::new_string("echo second".into()));
    second.keys(PASTE, cx);
    second.wait_for_text("echo second", cx);
    if !cfg!(target_os = "macos") {
        cx.write_to_clipboard(ClipboardItem::new_string(" fourth".into()));
        second.keys("shift-insert", cx);
        second.wait_for_text(" fourth", cx);
    }
}

// Break (bug): the frame binds the keys of every component, off or not. With Terminal off nothing is bound; the same
// process, then initialised with Terminal on, does bind its keys with no window open (so keys never bound fail too).
#[gpui_kit::test]
fn terminal_off_binds_nothing(cx: &mut TestAppContext) {
    let _off = init_once(cx, COMPONENTS, &Choices::off(&["terminal"]));
    assert_eq!(terminal_bindings(cx), [], "Terminal is off");
    let _on = init_once(cx, COMPONENTS, &Choices::all_on());
    assert_eq!(terminal_bindings(cx).len(), KEYS, "Terminal on binds its keys at init, before any window");
}
