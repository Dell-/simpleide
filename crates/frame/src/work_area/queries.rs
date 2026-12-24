//! What the behaviour tests ask of the work area; a normal build has none of it.

use gpui_kit::*;
use layout::{ItemId, Panel, PanelId};

use super::WorkArea;

/// A rectangle in window pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawnRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// A text of a tab as the last draw handed it to paint. `cut` is true when the text is wider than `rect` (an ellipsis).
#[derive(Debug, Clone, PartialEq)]
pub struct DrawnText {
    pub text: String,
    pub rect: DrawnRect,
    pub cut: bool,
}

/// What the tab's close slot (20 x 20) holds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DrawnSlot {
    Empty,
    /// The unsaved dot (8 x 8).
    Dot(DrawnRect),
    /// The x.
    Close(DrawnRect),
}

/// One tab of a strip as the last draw handed it to paint: the values the strip read from the item's
/// `tab(cx)` and the panel's flags, never a second computation of them.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawnTab {
    /// The `ItemId`'s number; the tab's element ids are `tab-{item}`, `focus-tab-{item}`, `close-{item}`.
    pub item: u32,
    pub rect: DrawnRect,
    pub label: DrawnText,
    pub description: Option<DrawnText>,
    /// The lock of a read-only item (12 x 12).
    pub lock: Option<DrawnRect>,
    pub slot: DrawnSlot,
    pub slot_rect: DrawnRect,
    /// The label's style: from the panel's preview flag, never from the item.
    pub italic: bool,
    /// The label's style: the item's mark is `Deleted`.
    pub strike: bool,
    pub lead: Option<contract::TabLead>,
    /// The two tooltip lines over the label.
    pub tooltip: (String, Option<String>),
    /// The muted line the frame adds under the two, on the temporary tab only.
    pub tooltip_hint: Option<String>,
    /// The tooltip over the close slot.
    pub close_tooltip: String,
}

/// A panel action's button as the last draw handed it to paint.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawnAction {
    pub id: &'static str,
    pub rect: DrawnRect,
    pub icon: gpui_kit::assets::IconName,
    /// The button was drawn with the kit's disabled look.
    pub disabled: bool,
    pub tooltip: String,
}

/// A panel's strip as the last draw handed it to paint; `panel` is a `PanelSummary::id`.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawnStrip {
    pub panel_rect: DrawnRect,
    pub tabs: Vec<DrawnTab>,
    pub actions: Vec<DrawnAction>,
}

/// A panel as the tests read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelSummary {
    pub id: u32,
    pub tabs: Vec<String>,
    pub active: String,
    pub shown: bool,
}

impl WorkArea {
    /// The strip of the panel as the last draw handed it to paint; `None` before the panel was painted.
    pub fn drawn_strip(&self, panel: u32) -> Option<DrawnStrip> {
        let id = self.panels().into_iter().find(|p| p.0 == panel)?;
        let panel = self.layout.panel(id)?;
        let actions: Vec<_> = self.kinds.get(panel.kind()).panel_actions.iter().map(|action| action.id).collect();
        self.drawn.strip(id, panel.items(), &actions)
    }

    /// Makes the item the panel's preview tab (what `Placement` does for a preview add), by the layout's own
    /// calls: it leaves the panel and comes back as the preview, first, active. The panel needs another item. False
    /// when it did not become the preview.
    pub fn make_preview(&mut self, item: u32, cx: &mut Context<Self>) -> bool {
        let item = ItemId(item);
        let Some(panel) = self.panel_of(item) else { return false };
        if self.layout.close_item(item).is_none() {
            return false;
        }
        self.layout.replace_preview(panel, item);
        cx.notify();
        self.layout.panel(panel).is_some_and(|p| p.preview() == Some(item))
    }

    /// Pins the item by the layout's own calls (the app has no command for it yet): it leaves the panel and comes back
    /// in the pinned prefix. The panel needs another item.
    pub fn make_pinned(&mut self, item: u32, cx: &mut Context<Self>) -> bool {
        let item = ItemId(item);
        let Some(panel) = self.panel_of(item) else { return false };
        if self.layout.close_item(item).is_none() {
            return false;
        }
        cx.notify();
        self.layout.insert_pinned(panel, item)
    }

    /// Adds an item the test made as a tab of the kind's current panel, else in a panel of its own (what a `Placement`
    /// does); returns its number. For a kind with no `open` (`NewItem::Hint`) this is the only way in.
    pub fn add_made(&mut self, kind: layout::KindId, item: Box<dyn contract::WorkItem>, cx: &mut Context<Self>) -> u32 {
        let id = self.new_item();
        let target = self.current_panel(kind).map_or(super::NewAt::Open, super::NewAt::Tab);
        self.add(target, kind, id, item, cx);
        id.0
    }

    /// The numbers of the items of the panel, in tab order.
    pub fn item_numbers(&self, panel: u32) -> Vec<u32> {
        let found = self.panels().into_iter().find(|p| p.0 == panel).and_then(|p| self.layout.panel(p));
        found.map(|panel| panel.items().iter().map(|item| item.0).collect()).unwrap_or_default()
    }

    /// The focused panel, else the first.
    fn panel(&self) -> Option<&Panel> {
        let focused = self.layout.focus().map(|(panel, _)| panel);
        self.layout.panel(focused.or_else(|| self.panels().first().copied())?)
    }

    pub fn active(&self) -> Option<ItemId> {
        self.panel().map(Panel::active_item)
    }

    /// The view of the active item, as the item's component made it.
    pub fn active_view(&self) -> Option<AnyView> {
        Some(self.tabs.get(&self.active()?)?.item.view())
    }

    /// The view of the active item of the panel with this number (see `summaries`).
    pub fn active_view_of(&self, panel: u32) -> Option<AnyView> {
        let panel = self.panels().into_iter().find(|p| p.0 == panel)?;
        Some(self.tabs.get(&self.layout.panel(panel)?.active_item())?.item.view())
    }

    pub fn names(&self, cx: &App) -> Vec<String> {
        let Some(panel) = self.panel() else { return Vec::new() };
        self.titles(panel, cx)
    }

    pub fn active_name(&self, cx: &App) -> Option<String> {
        self.tabs.get(&self.active()?).map(|tab| tab.item.tab(cx).label)
    }

    /// At least one panel is in the field: not hidden, not absent.
    pub fn is_shown(&self) -> bool {
        self.layout.shown_tree().is_some()
    }

    /// The panels, shown ones in reading order, then the hidden ones.
    pub fn summaries(&self, cx: &App) -> Vec<PanelSummary> {
        let summary = |id: PanelId| {
            let panel = self.layout.panel(id).expect("a listed panel exists");
            PanelSummary {
                id: id.0,
                tabs: self.titles(panel, cx),
                active: self.tabs[&panel.active_item()].item.tab(cx).label,
                shown: !self.layout.is_hidden(id),
            }
        };
        self.panels().into_iter().map(summary).collect()
    }

    pub fn focused_panel(&self) -> Option<u32> {
        self.layout.focus().map(|(panel, _)| panel.0)
    }

    /// The titles of the preview tabs of every panel, in panel order.
    pub fn preview_titles(&self, cx: &App) -> Vec<String> {
        let previews = self.panels().into_iter().filter_map(|panel| self.layout.panel(panel)?.preview());
        previews.map(|item| self.tabs[&item].item.tab(cx).label.clone()).collect()
    }

    pub fn lit_divider(&self) -> Option<usize> {
        self.lit_divider
    }

    /// An item holds the keyboard focus.
    pub fn has_focus(&self, window: &Window, cx: &App) -> bool {
        self.kinds.all().iter().any(|kind| self.has_focus_in(kind.id, window, cx))
    }

    pub fn icon_has_focus(&self, window: &Window) -> bool {
        self.icon_focus.iter().any(|focus| focus.is_focused(window))
    }

    pub fn empty_button_has_focus(&self, window: &Window) -> bool {
        self.empty_focus.iter().any(|focus| focus.is_focused(window))
    }

    /// The tab with this title holds the keyboard focus.
    pub fn tab_has_focus(&self, title: &str, window: &Window, cx: &App) -> bool {
        self.tabs.values().any(|tab| tab.item.tab(cx).label == title && tab.focus.is_focused(window))
    }

    /// The + of one of the strips holds the keyboard focus.
    pub fn plus_has_focus(&self, window: &Window) -> bool {
        self.plus_focus.values().any(|focus| focus.is_focused(window))
    }
}
