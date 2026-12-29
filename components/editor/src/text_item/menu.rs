//! The menu of the text: the clipboard, Select All and the entries of other parts (`TextMenu`).

use editor_points::{Selection, TextMenuEntry, TextPlace};
use gpui_kit::component::input::InputHitArea;
use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::*;

use super::TextView;
use crate::text_menu;

/// A part's entry, by its place among `Showing::entries`.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = editor_text, no_json)]
pub(super) struct UseEntry(pub(super) usize);

impl TextView {
    pub(super) fn menu(&self, menu: NativeMenu, cx: &App) -> NativeMenu {
        self.menu_at(menu, false, cx)
    }

    pub(super) fn menu_at(&self, menu: NativeMenu, blame_column: bool, cx: &App) -> NativeMenu {
        let Some(editor) = &self.editor else { return menu };
        let mut menu = text_menu::clipboard(menu, editor, cx);
        for (place, TextMenuEntry { label, icon, disabled, .. }) in self.showing.entries().iter().enumerate() {
            if place == 0 {
                menu = menu.separator();
            }
            // The kit's menu has no place for a reason of its own.
            let reason = disabled();
            let label = reason.map_or(label.to_string(), |reason| format!("{label} ({reason})"));
            let (off, used) = (reason.is_some(), Box::new(UseEntry(place)));
            menu = match icon {
                Some(icon) => menu.menu_with_icon_disabled(label, *icon, off, used),
                None => menu.menu_with_disabled(label, off, used),
            };
        }
        let Some(history) = self.history() else { return menu };
        let gutter = blame_column
            || editor.read(cx).context_menu_hit().is_some_and(|hit| matches!(hit.area, InputHitArea::Gutter { .. }));
        #[cfg(feature = "test-support")]
        self.blame.menu_offer.set(gutter.then(|| self.blame.is_enabled()));
        if gutter {
            menu.separator().menu_with_check(
                history.blame_label,
                self.blame.is_enabled(),
                Box::new(super::blame::ToggleBlame),
            )
        } else {
            menu
        }
    }

    pub(super) fn use_entry(&mut self, entry: &UseEntry, _: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.showing.entries().get(entry.0).cloned() else { return };
        if (entry.disabled)().is_none() {
            let place = TextPlace { path: self.path.clone(), lines: self.selection(cx).as_ref().map(lines) };
            (entry.used)(&place, cx);
        }
    }
}

/// A selection that ends before the first character of a line has nothing of that line.
fn lines(selection: &Selection) -> (u32, u32) {
    let (start, end) = (selection.start.line, selection.end);
    (start, if end.character == 0 && end.line > start { end.line - 1 } else { end.line })
}
