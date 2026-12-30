//! What a part's `Placement` asks of the work area: the target panel of a file, its preview tab, and the
//! keys that outlive a call. The decision of the target is `layout::Layout::target`; the room is `layout::geometry`.

use contract::{AddMode, ItemKey, NoRoom, TabMark, WorkItem};
use gpui_kit::*;
use layout::geometry::{self, Placement, Size};
use layout::{ItemId, KindId, Panel, PanelId, Target};

use super::{LINE, WorkArea};
use crate::shortcuts::Shortcuts;

fn item_of(key: ItemKey) -> ItemId {
    ItemId(u32::try_from(key.0).unwrap_or(u32::MAX))
}

/// What a part's own close of a tab needs, to leave the focus and the active tab as they were before the tab came.
#[derive(Default)]
pub(super) struct Taking {
    /// The item placed last.
    placed: Option<Placed>,
    /// The hidden panel shown last by a placement.
    shown: Option<Shown>,
    /// The item taken back: its view's handle, and where the focus goes if the view holds it.
    back: Option<(FocusHandle, Option<FocusHandle>)>,
    /// The tabs the last closing item of a tab's menu meant: one that closes with the keyboard (Shift+F10) leaves it
    /// with no element.
    pub(super) menu_closes: Vec<(ItemId, FocusHandle)>,
}

struct Placed {
    item: ItemId,
    was_active: Option<ItemId>,
    focus_from: Option<FocusHandle>,
}

struct Shown {
    panel: PanelId,
    was_active: Option<ItemId>,
    /// What was placed into it since, without the loading items given up or replaced: with none left it hides again.
    items: Vec<ItemId>,
}

impl Taking {
    pub(super) fn focus_moves_to(&mut self, item: ItemId, from: Option<FocusHandle>) {
        if let Some(placed) = self.placed.as_mut().filter(|placed| placed.item == item && placed.focus_from.is_none()) {
            placed.focus_from = from;
        }
    }

    /// The user has hidden `panel` or works in it: from now on it is theirs, whatever becomes of the files it was shown
    /// for.
    pub(super) fn used(&mut self, panel: PanelId) {
        self.shown.take_if(|shown| shown.panel == panel);
    }

    /// A loading item goes; the showing ends with the last item that went into its panel, and is then returned.
    fn give_up(&mut self, item: ItemId) -> Option<Shown> {
        let shown = self.shown.as_mut()?;
        let at = shown.items.iter().position(|placed| *placed == item)?;
        shown.items.swap_remove(at);
        self.shown.take_if(|shown| shown.items.is_empty())
    }
}

impl WorkArea {
    pub(super) fn field_size(&self) -> Size {
        Size { w: f32::from(self.field.size.width), h: f32::from(self.field.size.height) }
    }

    pub(super) fn placement(&self) -> Placement {
        geometry::place(&self.layout, self.field_size(), LINE, &|kind| self.kinds.min_size(kind))
    }

    pub(super) fn fits_show(&self, panel: PanelId) -> bool {
        geometry::fits_show(&self.layout, panel, self.field_size(), LINE, &|kind| self.kinds.min_size(kind))
    }

    pub(super) fn fits_show_all(&self, kind: KindId) -> bool {
        geometry::fits_show_all(&self.layout, kind, self.field_size(), LINE, &|kind| self.kinds.min_size(kind))
    }

    pub(super) fn fits_open(&self, kind: KindId) -> bool {
        let home = self.kinds.get(kind).home;
        geometry::fits_open_at(&self.layout, kind, home, self.field_size(), LINE, &|kind| self.kinds.min_size(kind))
            .is_ok()
    }

    /// Puts `item` where `layout::Layout::target` says; nothing changes when a new or a hidden panel has no room,
    /// unless `any_room` says to place it all the same.
    pub fn place(
        &mut self,
        kind: KindId,
        item: Box<dyn WorkItem>,
        mode: AddMode,
        any_room: bool,
        cx: &mut Context<Self>,
    ) -> Result<ItemKey, NoRoom> {
        let home = self.kinds.get(kind).home;
        let target = self.layout.target(kind, home);
        let room = any_room || self.restoring || match target {
            Target::Panel(_) => true,
            Target::Hidden(panel) => self.fits_show(panel),
            Target::New { .. } => self.fits_open(kind),
        };
        if !room {
            return Err(NoRoom);
        }
        let id = self.new_item();
        self.close_menu(false, cx);
        let was_active = match target {
            Target::Panel(panel) | Target::Hidden(panel) => self.layout.panel(panel).map(Panel::active_item),
            Target::New { .. } => None,
        };
        match target {
            Target::Hidden(panel) => self.taking.shown = Some(Shown { panel, was_active, items: vec![id] }),
            Target::Panel(panel) => {
                if let Some(shown) = self.taking.shown.as_mut().filter(|shown| shown.panel == panel) {
                    shown.items.push(id);
                }
            }
            Target::New { .. } => {}
        }
        self.taking.placed = Some(Placed { item: id, was_active, focus_from: None });
        let had_focus = self.layout.focus();
        let replaced = match target {
            Target::Panel(panel) => self.put_in(panel, id, mode.preview, cx),
            Target::Hidden(panel) => {
                self.layout.show(panel);
                self.put_in(panel, id, mode.preview, cx)
            }
            Target::New { home } => {
                self.layout.open_at(kind, id, home);
                if mode.preview {
                    self.layout.mark_preview(id);
                }
                None
            }
        };
        // Asked for by nobody at the keyboard: the tab on screen stays.
        if !mode.focus && !mode.preview {
            if let (Target::Panel(panel), Some(shown)) = (target, was_active) {
                self.layout.set_active(panel, shown);
            }
            if let Some((panel, focused)) = had_focus {
                self.layout.focus_item(panel, focused);
            }
        }
        self.register(id, item, cx);
        if let Some(old) = replaced {
            if self.tabs[&old].item.loading(cx) {
                self.taking.give_up(old);
            }
            self.end_tab(old, cx);
        }
        self.refocus |= mode.focus;
        cx.notify();
        Ok(ItemKey(u64::from(id.0)))
    }

    /// The item goes into the panel: as its preview tab (the old one is returned to close) or right of the active tab.
    fn put_in(&mut self, panel: PanelId, id: ItemId, preview: bool, cx: &App) -> Option<ItemId> {
        if preview {
            self.keep_working_preview(panel, cx);
            return self.layout.replace_preview(panel, id);
        }
        self.layout.insert_item(panel, id);
        None
    }

    /// A preview that holds unsaved text or whose file was deleted is not given up for the next one.
    fn keep_working_preview(&mut self, panel: PanelId, cx: &App) {
        let Some(old) = self.layout.panel(panel).and_then(Panel::preview) else { return };
        let item = &self.tabs[&old].item;
        if item.unsaved(cx).is_some() || item.tab(cx).mark == Some(TabMark::Deleted) {
            self.layout.keep(old);
        }
    }

    /// The item's tab becomes active, its panel shown when there is room; `focus` moves the focus into it.
    pub fn show_item(&mut self, key: ItemKey, focus: bool, cx: &mut Context<Self>) {
        let item = item_of(key);
        let Some(panel) = self.panel_of(item) else { return };
        // Not for a loading file asked for once more, as by a double click.
        self.taking.shown.take_if(|shown| shown.panel == panel && !shown.items.contains(&item));
        if self.layout.is_hidden(panel) {
            if !self.fits_show(panel) {
                return;
            }
            self.layout.show(panel);
        }
        if focus {
            self.layout.focus_item(panel, item);
            self.refocus = true;
        } else {
            self.layout.set_active(panel, item);
        }
        self.reveal_active(panel);
        cx.notify();
    }

    /// A preview tab becomes an ordinary one.
    pub(super) fn keep_item(&mut self, item: ItemId, cx: &mut Context<Self>) {
        if self.layout.keep(item) {
            cx.notify();
        }
    }

    pub fn keep_key(&mut self, key: ItemKey, cx: &mut Context<Self>) {
        self.keep_item(item_of(key), cx);
    }

    /// The part takes its tab back: unlike the user's x this moves no focus that the tab's view does not hold.
    pub fn close_key(&mut self, key: ItemKey, cx: &mut Context<Self>) {
        let item = item_of(key);
        let Some(view) = self.focus_of(item, cx) else { return };
        let given_up = self.tabs[&item].item.loading(cx);
        let placed = self.taking.placed.take_if(|placed| placed.item == item);
        // A focus asked for this tab and not yet moved goes with it.
        let pending = self.refocus && self.layout.focus().is_none_or(|(_, active)| active != item);
        let was_shown =
            self.panel_of(item).and_then(|id| self.layout.panel(id)).is_some_and(|panel| panel.active_item() == item);
        self.close(item, cx);
        self.refocus = pending;
        let (was_active, focus_from) = placed.map_or((None, None), |placed| (placed.was_active, placed.focus_from));
        if let Some(previous) = was_active.filter(|_| was_shown)
            && let Some(panel) = self.panel_of(previous)
        {
            self.layout.set_active(panel, previous);
            self.reveal_active(panel);
        }
        let emptied = if given_up { self.taking.give_up(item) } else { None };
        // Not when the user went on to another of its tabs.
        if let Some(shown) = emptied.filter(|_| was_shown) {
            if let Some(previous) = shown.was_active.filter(|previous| self.panel_of(*previous) == Some(shown.panel)) {
                self.layout.set_active(shown.panel, previous);
                self.reveal_active(shown.panel);
            }
            self.layout.hide(shown.panel);
        }
        self.taking.back = Some((view, focus_from));
    }

    /// Moves the focus back from a view the part took back; true when it did.
    pub(super) fn hand_focus_back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let gone = |(item, focus): &(ItemId, FocusHandle)| !self.tabs.contains_key(item) && focus.is_focused(window);
        self.refocus |= self.taking.menu_closes.iter().any(gone);
        let Some((view, to)) = self.taking.back.take() else { return false };
        if !view.contains_focused(window, cx) {
            return false;
        }
        let Some(to) = to else {
            self.refocus = true;
            return false;
        };
        window.focus(&to, cx);
        // Its tab or its view may have gone meanwhile, which only the finished frame tells.
        cx.defer_in(window, move |this, window, cx| {
            let held = Shortcuts::real_focus(window.focused(cx), cx);
            if !to.is_rendered(window) && held.is_none_or(|held| held == to) {
                this.refocus = true;
                cx.notify();
            }
        });
        true
    }

    pub fn has_key(&self, key: ItemKey) -> bool {
        self.tabs.contains_key(&item_of(key))
    }
}
