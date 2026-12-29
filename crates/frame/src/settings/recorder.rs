//! The presses of a window while an open row waits for one, taken before any binding, listener or text field.

use gpui_kit::{Context, FocusHandle, Keystroke, OperatingSystem, Subscription, Window};
use workbench::shortcuts::Key;

use super::controls::consume_key;

pub(super) enum Press {
    Stop,
    /// `None`: not a key a shortcut can have.
    Key(Option<Key>),
}

/// Takes the presses of `window` while the focus is in `row`, so that one meant for anything else, a question over
/// the window included, passes. Modifiers alone are taken and not told.
pub(super) fn listen<T: 'static>(
    row: &FocusHandle,
    window: &Window,
    cx: &mut Context<T>,
    heard: fn(&mut T, Press, &mut Window, &mut Context<T>),
) -> Subscription {
    let own = window.window_handle();
    let row = row.clone();
    let page = cx.weak_entity();
    cx.intercept_keystrokes(move |event, window, cx| {
        if window.window_handle() != own || !row.contains_focused(window, cx) {
            return;
        }
        consume_key(window, cx);
        if let Some(press) = read(&event.keystroke) {
            page.update(cx, |page, cx| heard(page, press, window, cx)).ok();
        }
    })
}

fn read(keystroke: &Keystroke) -> Option<Press> {
    if matches!(keystroke.key.as_str(), "control" | "shift" | "alt" | "platform" | "function") {
        return None;
    }
    if keystroke.key == "escape" && !keystroke.modifiers.modified() {
        return Some(Press::Stop);
    }
    // Linux's spelling of the modifiers is one that `Key::parse` reads on every system.
    Some(Press::Key(Key::parse(&keystroke.unparse(OperatingSystem::Linux))))
}
