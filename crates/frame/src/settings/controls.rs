//! What the window and its pages draw and hear alike.

use gpui_kit::component::Disableable as _;
use gpui_kit::component::button::Button;
use gpui_kit::*;

pub(super) struct Control {
    pub(super) label: String,
    /// Why it is off.
    pub(super) off: Option<&'static str>,
}

pub(super) fn unless(reason: Option<&'static str>, button: Button) -> Button {
    match reason {
        Some(reason) => button.disabled(true).tooltip(reason),
        None => button,
    }
}

/// A control as a test query writes it.
#[cfg(feature = "test-support")]
pub(super) fn written(control: Control, on: bool) -> String {
    match control.off.or(on.then_some("on")) {
        Some(state) => format!("{} | {state}", control.label),
        None => control.label,
    }
}

/// A key taken here reaches no observer of keystrokes, so it is noted here: the outline shows again after a press.
pub(super) fn consume_key(window: &mut Window, cx: &mut App) {
    cx.stop_propagation();
    theme::note_input(true, window, cx);
}

/// For an element whose buttons get the focus from a key: that key, still held, would act on the focused one.
pub(super) fn drop_held_press(event: &KeyDownEvent, _: &mut Window, cx: &mut App) {
    if event.is_held && matches!(event.keystroke.key.as_str(), "enter" | "space") {
        cx.stop_propagation();
    }
}

pub(super) fn unmodified(event: &KeyDownEvent) -> Option<&str> {
    (!event.keystroke.modifiers.modified()).then_some(event.keystroke.key.as_str())
}
