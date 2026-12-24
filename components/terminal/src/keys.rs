//! Terminal's app-wide key bindings: the component's `AppSetup` contribution.

use gpui_kit::{App, KeyBinding};

use crate::view::{CopySelection, PasteClipboard, SendBackTab, SendTab};

/// The terminal's own keys; everything else typed goes to the program. Tab and Shift+Tab are bound
/// here only to take them from the kit's focus navigation. Run once per process.
pub(crate) fn setup(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("tab", SendTab, Some("Terminal")),
        KeyBinding::new("shift-tab", SendBackTab, Some("Terminal")),
        KeyBinding::new("ctrl-shift-c", CopySelection, Some("Terminal")),
        KeyBinding::new("ctrl-shift-v", PasteClipboard, Some("Terminal")),
    ]);
}
