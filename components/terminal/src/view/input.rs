//! What goes to the shell, and what waits for its first output: a key written straight to the session would
//! overtake what was typed before the shell was there.

use gpui_kit::*;
use terminal::{Key, Modifiers, Scroll, encode_key, mac_key};

use super::{TerminalView, to_key};
use crate::held::Input;

/// The scroll of our own that a key is, which no shell gets.
pub(super) fn scroll_of(keystroke: &Keystroke) -> Option<Scroll> {
    let m = keystroke.modifiers;
    if !m.shift || m.control || m.alt {
        return None;
    }
    match keystroke.key.as_str() {
        "pageup" => Some(Scroll::PageUp),
        "pagedown" => Some(Scroll::PageDown),
        _ => None,
    }
}

/// The key press as input for the shell; none for one that sends it nothing.
pub(crate) fn typed(keystroke: &Keystroke) -> Option<Input> {
    let m = keystroke.modifiers;
    if (m.platform && !terminal::MACOS) || scroll_of(keystroke).is_some() {
        return None;
    }
    let mods = Modifiers { shift: m.shift, ctrl: m.control, alt: m.alt };
    let key = to_key(keystroke)?;
    let (key, mods) = if terminal::MACOS { mac_key(key, mods, m.platform)? } else { (key, mods) };
    // Whether a key sends anything does not depend on the cursor mode.
    encode_key(&key, mods, false).is_some().then_some(Input::Key(key, mods))
}

impl TerminalView {
    /// Sends the key or holds it behind what is held; false when it sends nothing or there is no room.
    pub(super) fn send(&mut self, key: Key, mods: Modifiers) -> bool {
        if self.typeahead.holds() {
            return self.typeahead.push(Input::Key(key, mods));
        }
        self.session.send_key(&key, mods)
    }

    /// Another part pastes, as the user would; false when nothing more is taken.
    pub(crate) fn paste_text(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        if self.typeahead.holds() {
            return self.typeahead.push(Input::Paste(text.into()));
        }
        // A paste returns the view to the bottom, like a key.
        self.scroll_carry = 0.;
        self.session.paste(text);
        cx.notify();
        true
    }

    pub(crate) fn press_enter(&mut self, cx: &mut Context<Self>) -> bool {
        self.scroll_carry = 0.;
        cx.notify();
        self.send(Key::Enter, Modifiers::default())
    }

    pub(crate) fn give_up_command(&mut self) {
        self.typeahead.give_up_command();
    }

    /// Sends what was held: another part's command first, unless who asked for it took it back.
    pub(super) fn send_held(&mut self) {
        let held = std::mem::take(&mut self.typeahead);
        if let Some((line, grant)) = held.first
            && let Ok(attempt) = grant.try_consume()
        {
            let bytes = terminal::encode_typed(&line);
            if !bytes.is_empty() {
                self.session.write(bytes);
            }
            attempt.dispatched();
        }
        for input in held.entries {
            match input {
                Input::Key(key, mods) => {
                    self.session.send_key(&key, mods);
                }
                Input::Paste(text) => self.session.paste(&text),
            }
        }
    }
}
