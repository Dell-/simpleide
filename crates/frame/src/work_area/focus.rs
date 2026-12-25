//! The focus between the work area's layout and the window.

use std::cmp::Reverse;

use contract::{ItemKey, TerminalTarget};
use gpui_kit::component::WindowExt as _;
use gpui_kit::*;
use layout::{ItemId, KindId, PanelId};

use super::WorkArea;

impl WorkArea {
    /// The panel and tab a click on the kind's shown icon focuses: the one that had the focus, else the first.
    pub(super) fn focus_target(&self, kind: KindId) -> (PanelId, ItemId) {
        let panel = self.current_panel(kind).expect("a shown kind has a panel");
        (panel, self.layout.panel(panel).expect("a listed panel exists").active_item())
    }

    /// The keyboard focus of the item's view.
    pub(super) fn focus_of(&self, item: ItemId, cx: &App) -> Option<FocusHandle> {
        self.tabs.get(&item).map(|tab| tab.item.focus_handle(cx))
    }

    pub(super) fn has_focus_in(&self, kind: KindId, window: &Window, cx: &App) -> bool {
        let focused =
            self.layout.focus().filter(|(panel, _)| self.layout.panel(*panel).is_some_and(|p| p.kind() == kind));
        focused.and_then(|(_, item)| self.focus_of(item, cx)).is_some_and(|focus| focus.contains_focused(window, cx))
    }

    /// Has `focused` follow the layout's focus.
    pub(super) fn note_focus(&mut self) {
        if let Some((_, item)) = self.layout.focus().filter(|(_, item)| self.focused.first() != Some(item)) {
            self.focused.retain(|focused| *focused != item);
            self.focused.insert(0, item);
        }
    }

    /// `contract::Terminals::by_use`.
    pub(crate) fn terminals_by_use(&self) -> Vec<TerminalTarget> {
        let mut found = Vec::new();
        for id in self.layout.all_panels() {
            let Some(panel) = self.layout.panel(id) else { continue };
            for item in panel.items() {
                let Some(target) = self.tabs.get(item).and_then(|tab| tab.item.terminal()) else { continue };
                let on_screen = !self.layout.is_hidden(id) && panel.active_item() == *item;
                let had_focus = self.focused.iter().position(|focused| focused == item).unwrap_or(usize::MAX);
                found.push((Reverse(on_screen), had_focus, target));
            }
        }
        found.sort_by_key(|(on_screen, had_focus, _)| (*on_screen, *had_focus));
        found.into_iter().map(|(_, _, target)| target).collect()
    }

    pub(crate) fn terminal_of(&self, item: ItemId) -> Option<TerminalTarget> {
        self.tabs.get(&item)?.item.terminal()
    }

    /// Brings the terminal's tab to the screen and leaves the focus; false when no tab has it.
    pub(crate) fn show_terminal(&mut self, target: &TerminalTarget, cx: &mut Context<Self>) -> bool {
        let has_it = |tab: &super::Tab| tab.item.terminal().as_ref() == Some(target);
        let Some(item) = self.tabs.iter().find(|(_, tab)| has_it(tab)).map(|(item, _)| *item) else { return false };
        self.show_item(ItemKey(item.0.into()), false, cx);
        true
    }

    /// The shown item, else the empty state's button, takes the focus; a click into an item moves the layout's focus
    /// to its panel (the icon's state follows the layout).
    pub(super) fn sync_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A modal question holds the keyboard; a focus asked for meanwhile moves once it closes.
        if window.has_active_dialog(cx) || self.hand_focus_back(window, cx) {
            return;
        }
        if let Some(handle) = self.restore.take() {
            window.focus(&handle, cx);
            return;
        }
        if self.refocus {
            let item = self.layout.focus().map(|(_, item)| item);
            let target = match item.and_then(|item| self.focus_of(item, cx)) {
                Some(focus) => focus,
                None => self.empty_target(),
            };
            if let Some(item) = item {
                self.taking.focus_moves_to(item, window.focused(cx));
            }
            window.focus(&target, cx);
            self.refocus = false;
            return;
        }
        if self.disabled_button_has_focus(window) {
            window.focus(&self.empty_target(), cx);
            return;
        }
        let shown = self.panels().into_iter().filter(|panel| !self.layout.is_hidden(*panel));
        let active = shown.map(|panel| (panel, self.layout.panel(panel).expect("a shown panel exists").active_item()));
        let in_focus =
            active.into_iter().find(|(_, item)| self.focus_of(*item, cx).is_some_and(|f| f.is_focused(window)));
        if let Some((panel, item)) = in_focus.filter(|found| self.layout.focus() != Some(*found)) {
            self.layout.focus_item(panel, item);
        }
    }
}
