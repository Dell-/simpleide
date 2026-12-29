//! The focus between the work area's layout and the window.

use std::cmp::Reverse;

use contract::{ItemKey, TerminalTarget};
use gpui_kit::component::WindowExt as _;
use gpui_kit::*;
use layout::{ItemId, KindId, PanelId};

use super::{NewAt, WorkArea};
use crate::shortcuts::Shortcuts;

impl WorkArea {
    /// The layout's focused panel, else the first shown one.
    pub(super) fn panel_in_use(&self) -> Option<PanelId> {
        let focused = self.layout.focus().map(|(panel, _)| panel);
        focused.or_else(|| self.panels().into_iter().find(|panel| !self.layout.is_hidden(*panel)))
    }

    /// `ask_close` for the active tab of the panel in use; a tab of a hidden panel is never closed so. False when
    /// there is no tab at all, hidden ones included.
    pub(crate) fn ask_close_active(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // Read first: the close may take the last panel at once.
        let has_tabs = !self.panels().is_empty();
        if let Some(item) = self.active_in_use() {
            self.ask_close(item, window, cx);
        }
        has_tabs
    }

    /// A click on the tab after the active one of the panel in use, or before it: the tabs are a ring.
    pub(crate) fn select_neighbour(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(panel) = self.panel_in_use().and_then(|panel| self.layout.panel(panel)) else { return };
        let items = panel.items();
        let Some(at) = items.iter().position(|item| *item == panel.active_item()) else { return };
        if items.len() > 1 {
            let step = if forward { 1 } else { items.len() - 1 };
            self.select(items[(at + step) % items.len()], cx);
        }
    }

    fn active_in_use(&self) -> Option<ItemId> {
        Some(self.layout.panel(self.panel_in_use()?)?.active_item())
    }

    pub(crate) fn asks_about_active(&self) -> bool {
        self.active_in_use().is_some_and(|item| self.asks_close(item))
    }

    /// Where a new item of the kind goes when no control says where: a tab of the panel in use or of the first one.
    /// A hidden panel is shown, so that the item is seen; none where there is no room, as for the kind's icon.
    pub(crate) fn new_tab_target(&mut self, kind: KindId) -> Option<NewAt> {
        let Some(panel) = self.current_panel(kind) else { return self.fits_open(kind).then_some(NewAt::Open) };
        if self.layout.is_hidden(panel) {
            if !self.fits_show(panel) {
                return None;
            }
            self.layout.show(panel);
        }
        Some(NewAt::Tab(panel))
    }

    /// Cancels an open question and closes the panel list, then moves the focus where that leaves it, so that the
    /// act sees the window as it is after. False while a question waits for its save, which nothing closes.
    pub(crate) fn clear_way(&mut self, pressed: Option<KindId>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.tab_saving() {
            return false;
        }
        // Without a question, a close that still checks or saves goes on.
        if self.close_question.is_some() {
            self.cancel_close_question(cx);
        }
        self.cancel_confirm(cx);
        // The pressed kind's own list is closed by the press itself.
        if self.list_of().is_some_and(|kind| Some(kind) != pressed) {
            self.close_list(cx);
        }
        self.sync_focus(window, cx);
        true
    }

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
                self.taking.focus_moves_to(item, Shortcuts::real_focus(window.focused(cx), cx));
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
        let in_focus = active
            .into_iter()
            .find(|(_, item)| self.focus_of(*item, cx).is_some_and(|f| f.contains_focused(window, cx)));
        if let Some((panel, item)) = in_focus.filter(|found| self.layout.focus() != Some(*found)) {
            self.layout.focus_item(panel, item);
        }
    }
}
