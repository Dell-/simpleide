//! The Editor's app-wide key bindings: its `AppSetup` contribution.

use gpui_kit::component::input::{Escape, Search};
use gpui_kit::{App, KeyBinding};

use crate::large_item::keys::{
    CONTEXT as LARGE, Copy, First, Last, LineDown, LineUp, PageDown, PageUp, SelectAll, SelectDown, SelectEnd,
    SelectFirst, SelectHome, SelectLast, SelectPageDown, SelectPageUp, SelectUp,
};
use crate::text_item::{CONTEXT, Save};

/// Run once per process.
pub(crate) fn setup(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-s", Save, Some(CONTEXT)),
        KeyBinding::new("cmd-s", Save, Some(CONTEXT)),
        // The system's text keys, which the kit gives a text tab itself.
        KeyBinding::new("up", LineUp, Some(LARGE)),
        KeyBinding::new("down", LineDown, Some(LARGE)),
        KeyBinding::new("pageup", PageUp, Some(LARGE)),
        KeyBinding::new("pagedown", PageDown, Some(LARGE)),
        KeyBinding::new("ctrl-home", First, Some(LARGE)),
        KeyBinding::new("ctrl-end", Last, Some(LARGE)),
        KeyBinding::new("cmd-up", First, Some(LARGE)),
        KeyBinding::new("cmd-down", Last, Some(LARGE)),
        KeyBinding::new("ctrl-a", SelectAll, Some(LARGE)),
        KeyBinding::new("cmd-a", SelectAll, Some(LARGE)),
        KeyBinding::new("ctrl-c", Copy, Some(LARGE)),
        KeyBinding::new("ctrl-insert", Copy, Some(LARGE)),
        KeyBinding::new("cmd-c", Copy, Some(LARGE)),
        KeyBinding::new("shift-up", SelectUp, Some(LARGE)),
        KeyBinding::new("shift-down", SelectDown, Some(LARGE)),
        KeyBinding::new("shift-pageup", SelectPageUp, Some(LARGE)),
        KeyBinding::new("shift-pagedown", SelectPageDown, Some(LARGE)),
        KeyBinding::new("shift-home", SelectHome, Some(LARGE)),
        KeyBinding::new("shift-end", SelectEnd, Some(LARGE)),
        KeyBinding::new("ctrl-shift-home", SelectFirst, Some(LARGE)),
        KeyBinding::new("ctrl-shift-end", SelectLast, Some(LARGE)),
        KeyBinding::new("cmd-shift-up", SelectFirst, Some(LARGE)),
        KeyBinding::new("cmd-shift-down", SelectLast, Some(LARGE)),
        // The find's keys, which the kit binds in its own text's context only.
        KeyBinding::new("ctrl-f", Search, Some(LARGE)),
        KeyBinding::new("cmd-f", Search, Some(LARGE)),
        KeyBinding::new("escape", Escape, Some(LARGE)),
    ]);
}
