//! The terminal's context menu: Copy and Paste for the mouse, what Ctrl+Shift+C and V are for the keyboard.

use gpui_kit::*;
use theme::menu::{Menu, MenuEvent, MenuRow, Opening, Outside};

use super::TerminalView;

pub(super) struct OpenMenu {
    pub(super) menu: Entity<Menu>,
    _events: Subscription,
}

impl TerminalView {
    /// Opens the menu at `at`, instead of the one open. The terminal has the focus: the press gave it.
    pub(super) fn open_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.session.clone();
        // Paste does not say whether the clipboard has text: asking may wait for the program that owns it.
        let rows = move |_: &App| {
            let copy = MenuRow::new("Copy");
            vec![if session.selection_text().is_some() { copy } else { copy.disabled("nothing selected") }, MenuRow::new("Paste")]
        };
        let menu = cx.new(|cx| {
            Menu::new(rows, at, Opening::Pointer, |_, _, _| Outside::Close, window, cx).id("terminal-menu")
        });
        let events = cx.subscribe_in(&menu, window, |this, _, event: &MenuEvent, window, cx| {
            this.menu = None;
            if let MenuEvent::Used(path) = event {
                window.focus(&this.focus, cx);
                match path[..] {
                    [0] => this.copy(cx),
                    _ => this.paste(cx),
                }
            }
            cx.notify();
        });
        self.menu = Some(OpenMenu { menu, _events: events });
        cx.notify();
    }
}
