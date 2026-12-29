//! The menu of a panel's tab strip: on a tab the items that close tabs, Rename… if it can be named and the item's own row if it
//! has one, then Split Right and Split Down,
//! each enabled on its own, and the panel's moves.
//! A secondary click anywhere on the strip opens it at the pointer, Shift+F10 on a focused tab or + at that control's
//! bottom-left corner. Nothing else in the work area takes a click while it is open.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::*;
use layout::{Axis, ItemId, PanelId};
use theme::menu::{Menu, MenuEvent, MenuRow, Opening, Outside};

use super::{Closing, GONE_REASON, NO_ROOM, NewAt, WorkArea, WorkAreaEvent};
use crate::shortcuts::Shortcuts;
#[cfg(feature = "test-support")]
use super::ListRow;

const ITEMS: [(&str, Lucide, Axis); 2] =
    [("Split Right", Lucide::Columns2, Axis::Row), ("Split Down", Lucide::Rows2, Axis::Column)];
/// Moves the panel to an edge of the work area: (text, icon, axis, first).
const MOVES: [(&str, Lucide, Axis, bool); 4] = [
    ("Move Left", Lucide::PanelLeft, Axis::Row, true),
    ("Move Right", Lucide::PanelRight, Axis::Row, false),
    ("Move Up", Lucide::PanelTop, Axis::Column, true),
    ("Move Down", Lucide::PanelBottom, Axis::Column, false),
];

/// Which tabs a closing item means, seen from the menu's tab.
#[derive(Clone, Copy)]
enum Closes {
    This,
    Others,
    Right,
    Left,
    All,
}

const CLOSES: [(&str, Closes); 5] = [
    ("Close", Closes::This),
    ("Close Others", Closes::Others),
    ("Close to the Right", Closes::Right),
    ("Close to the Left", Closes::Left),
    ("Close All", Closes::All),
];

const RENAME: &str = "Rename…";

pub(super) struct SplitMenu {
    panel: PanelId,
    /// The tab the menu was opened on, when it gets the closing items: a pinned one does not.
    tab: Option<ItemId>,
    menu: Entity<Menu>,
    _events: Subscription,
}

impl WorkArea {
    #[cfg(feature = "test-support")]
    pub fn split_menu(&self, cx: &App) -> Option<Vec<ListRow>> {
        let rows = self.menu.as_ref()?.menu.read(cx).shown(cx).swap_remove(0);
        Some(
            rows.into_iter()
                .map(|row| ListRow {
                    text: row.label,
                    detail: row.reason.unwrap_or_default(),
                    checked: false,
                    selected: row.highlighted,
                    enabled: row.enabled,
                })
                .collect(),
        )
    }

    /// The tabs `closes` means, in tab order; a pinned one is never among them.
    fn closing_set(&self, panel: PanelId, tab: ItemId, closes: Closes) -> Vec<ItemId> {
        let Some(panel) = self.layout.panel(panel) else { return Vec::new() };
        let Some(at) = panel.items().iter().position(|item| *item == tab) else { return Vec::new() };
        let meant = |n: usize| match closes {
            Closes::This => n == at,
            Closes::Others => n != at,
            Closes::Right => n > at,
            Closes::Left => n < at,
            Closes::All => true,
        };
        let items = panel.items().iter().copied().enumerate();
        items.filter(|(n, item)| meant(*n) && !panel.is_pinned(*item)).map(|(_, item)| item).collect()
    }

    /// The menu's rows: a disabled one gives its reason.
    fn menu_rows(&self, panel: PanelId, tab: Option<ItemId>, cx: &App) -> Vec<MenuRow> {
        let closing = tab.into_iter().flat_map(|tab| {
            CLOSES.iter().map(move |(text, closes)| {
                let row = MenuRow::new(*text);
                if self.closing_set(panel, tab, *closes).is_empty() { row.disabled("nothing to close") } else { row }
            })
        });
        let rename = tab.filter(|tab| self.can_rename(*tab)).map(|_| MenuRow::new(RENAME).starting_group());
        let act = tab.and_then(|tab| self.tab_act(tab, cx)).map(|(act, icon)| {
            let row = MenuRow::new(act).with_icon(icon);
            if rename.is_none() { row.starting_group() } else { row }
        });
        let splits = ITEMS
            .iter()
            .enumerate()
            .map(|(k, (text, icon, axis))| {
                let row = MenuRow::new(*text).with_icon(*icon);
                let row = if k == 0 && tab.is_some() { row.starting_group() } else { row };
                match self.split_refusal(panel, *axis) {
                    Some(reason) => row.disabled(reason),
                    None => row,
                }
            })
            .chain(MOVES.iter().enumerate().map(|(k, (text, icon, ..))| {
                let row = MenuRow::new(*text).with_icon(*icon);
                let row = if k == 0 { row.starting_group() } else { row };
                if self.layout.all_panels().len() < 2 { row.disabled("Only one panel is open.") } else { row }
            }));
        closing.chain(rename).chain(act).chain(splits).collect()
    }

    /// Why the panel cannot be split along `axis`: the menu's entry and the key ask here.
    fn split_refusal(&self, panel: PanelId, axis: Axis) -> Option<&'static str> {
        let hint = self.layout.panel(panel).is_some_and(|p| self.kinds.get(p.kind()).is_hint());
        match () {
            () if hint => Some("Open a file from the tree."),
            () if self.gone => Some(GONE_REASON),
            () if !self.fits_split(panel, axis) => Some(NO_ROOM),
            () => None,
        }
    }

    pub(crate) fn split_right(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = self.panel_in_use() else { return };
        if self.split_refusal(panel, Axis::Row).is_none() {
            self.emit_split(panel, Axis::Row, cx);
        }
    }

    fn emit_split(&self, panel: PanelId, axis: Axis, cx: &mut Context<Self>) {
        let Some(kind) = self.layout.panel(panel).map(|panel| panel.kind()) else { return };
        cx.emit(WorkAreaEvent::New(kind, NewAt::Split(panel, axis)));
    }

    fn tab_act(&self, tab: ItemId, cx: &App) -> Option<(&'static str, Lucide)> {
        self.tabs.get(&tab)?.item.tab_act(cx)
    }

    pub(super) fn fits_split(&self, panel: PanelId, axis: Axis) -> bool {
        layout::geometry::fits_split(&self.layout, panel, axis, self.field_size(), super::LINE, &|kind| self.kinds.min_size(kind))
    }

    /// The tab of the panel's strip painted under the window point; one scrolled out of the strip is not.
    pub(super) fn tab_at(&self, panel: PanelId, at: Point<Pixels>) -> Option<ItemId> {
        if !self.scrolls.get(&panel)?.bounds().contains(&at) {
            return None;
        }
        let controls = self.strip_controls.borrow();
        let under = |item: &ItemId| {
            let focus = &self.tabs[item].focus;
            controls.iter().any(|(of, bounds)| of == focus && bounds.contains(&at))
        };
        self.layout.panel(panel)?.items().iter().copied().find(under)
    }

    /// Opens the menu of the panel's strip at `at`, instead of the one open; `tab` is the one it was opened on.
    pub(super) fn open_menu(
        &mut self,
        panel: PanelId,
        tab: Option<ItemId>,
        at: Point<Pixels>,
        first: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(shown) = self.layout.panel(panel) else { return };
        let tab = tab.filter(|tab| !shown.is_pinned(*tab));
        // The old menu gives the focus back first, so that the new one remembers what had it before both.
        self.take_menu_down(window, cx);
        self.refocus = false;
        let (rows_of, outside_of) = (cx.weak_entity(), cx.weak_entity());
        let opening = if first { Opening::Keyboard } else { Opening::Pointer };
        let menu = cx.new(|cx| {
            Menu::new(
                move |cx| rows_of.read_with(cx, |work, cx| work.menu_rows(panel, tab, cx)).unwrap_or_default(),
                at,
                opening,
                // A secondary click on a strip is the backdrop's: it opens the menu there again.
                move |event, _, cx| {
                    let on_strip = event.button == MouseButton::Right
                        && outside_of.read_with(cx, |work, _| work.strip_at(event.position).is_some()).unwrap_or(false);
                    if on_strip { Outside::Stay } else { Outside::Close }
                },
                window,
                cx,
            )
            .id("split-menu")
        });
        let events = cx.subscribe_in(&menu, window, |this, _, event: &MenuEvent, window, cx| match event {
            MenuEvent::Used(path) => this.use_item(path[0], window, cx),
            MenuEvent::Closed => {
                this.menu = None;
                cx.notify();
            }
        });
        self.menu = Some(SplitMenu { panel, tab, menu, _events: events });
        cx.notify();
    }

    /// Shift+F10 on a focused tab or +: at that control's bottom-left corner (a pixel up, inside it).
    pub(super) fn open_menu_from_keyboard(&mut self, panel: PanelId, window: &mut Window, cx: &mut Context<Self>) {
        let focused = self.strip_controls.borrow().iter().find(|(focus, _)| focus.is_focused(window)).map(|(_, b)| *b);
        let Some(bounds) = focused else { return };
        let at = point(bounds.left(), (bounds.bottom() - px(1.)).max(bounds.top()));
        let tab = self.tabs.iter().find(|(_, tab)| tab.focus.is_focused(window)).map(|(item, _)| *item);
        self.open_menu(panel, tab, at, true, window, cx);
    }

    /// Removes the menu and gives the focus back at once: for when `window` is at hand and something opens next.
    fn take_menu_down(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.menu.take() else { return };
        match Shortcuts::real_focus(menu.menu.read(cx).restore(), cx) {
            Some(restore) => window.focus(&restore, cx),
            None => self.refocus = true,
        }
    }

    /// Closes the menu; the focus goes back where it was, or to the terminal when `restore` is false (an item used,
    /// a panel gone).
    pub(super) fn close_menu(&mut self, restore: bool, cx: &mut Context<Self>) {
        let Some(menu) = self.menu.take() else { return };
        match Shortcuts::real_focus(menu.menu.read(cx).restore(), cx).filter(|_| restore) {
            Some(handle) => self.restore = Some(handle),
            None => self.refocus = true,
        }
        cx.notify();
    }

    pub(super) fn menu_on(&self, item: ItemId) -> bool {
        self.menu.as_ref().is_some_and(|menu| menu.tab == Some(item))
    }

    pub(super) fn has_menu(&self) -> bool {
        self.menu.is_some()
    }

    /// The menu ends with its panel.
    pub(super) fn drop_stale_menu(&mut self, cx: &mut Context<Self>) {
        if self
            .menu
            .as_ref()
            .is_some_and(|menu| self.layout.panel(menu.panel).is_none() || self.layout.is_hidden(menu.panel))
        {
            self.close_menu(false, cx);
        }
    }

    fn use_item(&mut self, k: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((panel, tab)) = self.menu.as_ref().map(|menu| (menu.panel, menu.tab)) else { return };
        let closing = tab.map(|tab| (tab, CLOSES.len()));
        if let Some((tab, _)) = closing
            && let Some((_, closes)) = CLOSES.get(k)
        {
            // A cancelled question gives the focus back to where it was before the menu.
            self.take_menu_down(window, cx);
            cx.notify();
            let set = self.closing_set(panel, tab, *closes);
            self.taking.menu_closes = set.iter().map(|item| (*item, self.tabs[item].focus.clone())).collect();
            match set[..] {
                [] => {}
                [one] => self.ask_close(one, window, cx),
                ref items => cx.emit(WorkAreaEvent::CloseTabs(Closing { items: items.to_vec(), anchor: tab })),
            }
            return;
        }
        let mut k = k - closing.map_or(0, |(_, rows)| rows);
        if let Some(tab) = tab.filter(|tab| self.can_rename(*tab)) {
            if k == 0 {
                self.take_menu_down(window, cx);
                return self.start_rename(tab, window, cx);
            }
            k -= 1;
        }
        if let Some(tab) = tab.filter(|tab| self.tab_act(*tab, cx).is_some()) {
            if k == 0 {
                self.take_menu_down(window, cx);
                if let Some(tab) = self.tabs.get_mut(&tab) {
                    tab.item.use_tab_act(window, cx);
                }
                return cx.notify();
            }
            k -= 1;
        }
        self.close_menu(false, cx);
        if let Some((_, _, axis, first)) = k.checked_sub(ITEMS.len()).and_then(|m| MOVES.get(m)) {
            self.layout.move_to_edge(panel, *axis, *first);
            cx.notify();
            return;
        }
        self.emit_split(panel, ITEMS[k].2, cx);
    }

    /// The panel whose strip is under the window point.
    fn strip_at(&self, at: Point<Pixels>) -> Option<PanelId> {
        let inside = at - self.field.origin;
        self.placement()
            .panels
            .into_iter()
            .find(|(_, rect)| {
                (rect.x..rect.x + rect.w).contains(&f32::from(inside.x))
                    && (rect.y..rect.y + super::tab_strip::STRIP_HEIGHT).contains(&f32::from(inside.y))
            })
            .map(|(panel, _)| panel)
    }

    /// The menu in a backdrop that takes the clicks the work area would act on; a secondary click on a strip
    /// opens the menu there again.
    pub(super) fn menu_view(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let menu = self.menu.as_ref()?;
        Some(
            div()
                .absolute()
                .size_full()
                .occlude()
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, event: &MouseDownEvent, window, cx| {
                        if let Some(panel) = this.strip_at(event.position) {
                            let tab = this.tab_at(panel, event.position);
                            this.open_menu(panel, tab, event.position, false, window, cx);
                        }
                    }),
                )
                .child(menu.menu.clone()),
        )
    }
}
