//! The work area's model without GPUI: panels of opaque kinds tiled in one proportional split tree, hidden panels
//! keeping their place, and the geometry rules in logical pixels.

pub mod geometry;
mod panel;
mod saved;
mod tree;

use std::collections::HashMap;

use panel::CloseResult;
pub use panel::Panel;
use tree::Node;
pub use saved::{SavedNode, SavedPanel};
pub use tree::{Axis, Divider, Shown, ShownChild, SplitPath};

macro_rules! id {
    ($(#[$doc:meta] $name:ident),*) => {$(
        #[$doc]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(pub u32);
    )*};
}
id!(
    /// A kind of item, assigned by the app when it registers the kind; `layout` never looks inside it.
    KindId,
    /// An item (to the user, a window of a kind), assigned by the app.
    ItemId
);

/// A panel, assigned by the layout: the app can read the number but cannot make an id up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub struct PanelId(pub u32);

/// What a kind's icon shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KindState {
    Absent,
    Hidden,
    Shown,
    Focused,
}

/// What closing an item did: whether its panel went with it, and where the focus is now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CloseOutcome {
    pub panel_removed: bool,
    pub focus: Option<(PanelId, ItemId)>,
}

/// Where a kind's new panel goes: `Below` is a third of the height under the others, `Above` the top two
/// thirds over them. Use the checked geometry entry point for `Beside`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Home {
    Below,
    Above,
    Beside,
}

/// Where an item of a kind goes: an existing shown panel, a hidden one to show where it was, or a new
/// panel at the home the caller names (`layout` knows no kind's home).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Panel(PanelId),
    Hidden(PanelId),
    New { home: Home },
}

/// The tree of panels, the hidden set and the focus.
#[derive(Debug, Default, Clone)]
pub struct Layout {
    root: Option<Node>,
    panels: HashMap<PanelId, Panel>,
    hidden: Vec<PanelId>,
    focus: Option<PanelId>,
    /// Panels in the order they were last focused by the user, the latest last (Show All's target).
    focused_before: Vec<PanelId>,
    next_panel: u32,
}

/// The least a neighbour of a divider keeps, so a share never reaches zero.
const MIN_SHARE: f32 = 1e-4;

impl Layout {
    pub fn new() -> Self {
        Self::default()
    }

    /// A new panel of `kind` holding `item`, focused: the whole field when nothing is in the tree, else below the
    /// others with a third of the height (`Home::Below`) or above them with two thirds (`Home::Above`).
    pub fn open_at(&mut self, kind: KindId, item: ItemId, home: Home) -> PanelId {
        assert_ne!(home, Home::Beside, "Beside requires checked geometry");
        self.open_at_with_pin(kind, item, home, false)
    }

    /// Opens a panel with a pinned first item.
    pub fn open_pinned(&mut self, kind: KindId, item: ItemId, home: Home) -> PanelId {
        assert_ne!(home, Home::Beside, "Beside requires checked geometry");
        self.open_at_with_pin(kind, item, home, true)
    }

    fn open_at_with_pin(&mut self, kind: KindId, item: ItemId, home: Home, pinned: bool) -> PanelId {
        self.open_with(kind, item, pinned, |root, id| match home {
            Home::Below => root.add_below(id),
            Home::Above => root.add_above(id),
            Home::Beside => unreachable!("Beside requires checked geometry"),
        })
    }

    fn open_with(
        &mut self,
        kind: KindId,
        item: ItemId,
        pinned: bool,
        join: impl FnOnce(Node, PanelId) -> Node,
    ) -> PanelId {
        let id = PanelId(self.next_panel);
        self.next_panel += 1;
        let mut panel = Panel::new(id, kind, item);
        if pinned {
            panel.pin_first();
        }
        self.panels.insert(id, panel);
        self.root = Some(self.root.take().map_or_else(|| Node::Leaf(id), |root| join(root, id)));
        self.focus_on(id);
        id
    }

    /// Appends a pinned item to the end of the panel's pinned prefix.
    pub fn insert_pinned(&mut self, panel: PanelId, item: ItemId) -> bool {
        if self.has_item(item) {
            return false;
        }
        let Some(target) = self.panels.get_mut(&panel) else {
            return false;
        };
        target.insert_pinned(item);
        self.focus_if_shown(panel);
        true
    }

    /// Moves an ordinary item to a post-removal index, within its kind.
    pub fn move_item(&mut self, item: ItemId, to: PanelId, index: usize) -> bool {
        let Some(source) = self.panels.values().find(|panel| panel.items().contains(&item)) else {
            return false;
        };
        if source.is_pinned(item) || self.panels.get(&to).is_none_or(|target| source.kind() != target.kind()) {
            return false;
        }
        if source.id() == to {
            self.panels.get_mut(&to).expect("destination exists").move_item(item, index);
        } else {
            self.close_item(item);
            self.panels.get_mut(&to).expect("destination exists").insert_at(item, index);
        }
        self.focus_if_shown(to);
        true
    }

    /// Puts `item` right of the active tab of `panel`, never before its preview, and activates it (focus as
    /// `add_item`); false when the panel is unknown or the item exists.
    pub fn insert_item(&mut self, panel: PanelId, item: ItemId) -> bool {
        if self.has_item(item) {
            return false;
        }
        let Some(target) = self.panels.get_mut(&panel) else {
            return false;
        };
        target.insert_item(item);
        self.focus_if_shown(panel);
        true
    }

    /// Puts `item` as the preview tab of `panel`, first after the pinned tabs, replacing the old one; activated.
    /// Returns the replaced item; `None` when there was none, the panel is unknown or the item exists (nothing
    /// changes in those two cases).
    pub fn replace_preview(&mut self, panel: PanelId, item: ItemId) -> Option<ItemId> {
        if self.has_item(item) {
            return None;
        }
        let replaced = self.panels.get_mut(&panel)?.replace_preview(item)?;
        self.focus_if_shown(panel);
        replaced
    }

    /// Makes `item` its panel's preview tab, for a panel opened with a preview; false when the panel has one.
    pub fn mark_preview(&mut self, item: ItemId) -> bool {
        self.panels.values_mut().any(|p| p.mark_preview(item))
    }

    /// Makes the preview `item` an ordinary tab; false when it is not a preview.
    pub fn keep(&mut self, item: ItemId) -> bool {
        self.panels.values_mut().any(|p| p.keep(item))
    }

    /// The panel of `kind` that was focused last, hidden or shown, while it exists.
    pub fn last_active(&self, kind: KindId) -> Option<PanelId> {
        self.focused_before.iter().rev().find(|p| self.panels[p].kind() == kind).copied()
    }

    /// Where an item of `kind` goes; `home` is what a `New` panel carries. Never answers no room.
    pub fn target(&self, kind: KindId, home: Home) -> Target {
        if let Some((panel, _)) = self.focus().filter(|(p, _)| self.panels[p].kind() == kind) {
            return Target::Panel(panel);
        }
        // Of the panels that came back with the layout, none may have had the focus yet.
        let there = || {
            let shown = self.shown_panels().into_iter().find(|p| self.panels[p].kind() == kind);
            shown.or_else(|| self.hidden.iter().find(|p| self.panels[*p].kind() == kind).copied())
        };
        match self.last_active(kind).or_else(there) {
            Some(panel) if self.hidden.contains(&panel) => Target::Hidden(panel),
            Some(panel) => Target::Panel(panel),
            None => match home {
                Home::Below | Home::Above | Home::Beside => Target::New { home },
            },
        }
    }

    /// Adds `item` as the last tab of `panel`, focused when the panel is shown; false when the panel is unknown or
    /// the item exists.
    pub fn add_item(&mut self, panel: PanelId, item: ItemId) -> bool {
        if self.has_item(item) {
            return false;
        }
        let Some(target) = self.panels.get_mut(&panel) else {
            return false;
        };
        target.add_item(item);
        self.focus_if_shown(panel);
        true
    }

    /// Closes an ordinary item and removes its panel when empty. Unknown and pinned items cannot be closed.
    pub fn close_item(&mut self, item: ItemId) -> Option<CloseOutcome> {
        let owner = self.panels.values_mut().find(|p| p.items().contains(&item))?;
        if owner.is_pinned(item) {
            return None;
        }
        let panel = owner.id();
        let result = owner.close_item(item);
        if result != CloseResult::LastGone {
            return Some(CloseOutcome { panel_removed: false, focus: self.focus() });
        }
        let successor = self.successor(panel);
        self.panels.remove(&panel);
        self.hidden.retain(|p| *p != panel);
        self.focused_before.retain(|p| *p != panel);
        self.root = self.root.take().and_then(|root| root.remove(panel));
        if self.focus == Some(panel) {
            self.focus_successor(successor);
        }
        Some(CloseOutcome { panel_removed: true, focus: self.focus() })
    }

    /// Makes `item` the active tab of `panel` without moving the focus.
    pub fn set_active(&mut self, panel: PanelId, item: ItemId) -> bool {
        self.panels.get_mut(&panel).is_some_and(|p| p.set_active(item))
    }

    /// Focuses `item` in `panel` (makes it active); false unless the panel is shown and holds the item.
    pub fn focus_item(&mut self, panel: PanelId, item: ItemId) -> bool {
        if self.hidden.contains(&panel) || !self.set_active(panel, item) {
            return false;
        }
        self.focus_on(panel);
        true
    }

    /// A new panel of the same kind holding `item`, next to `source` along `axis` (after it), taking half of its
    /// share, focused. `None` when `source` is unknown or the item exists.
    pub fn split(&mut self, source: PanelId, item: ItemId, axis: Axis) -> Option<PanelId> {
        if self.has_item(item) {
            return None;
        }
        let kind = self.panels.get(&source)?.kind();
        let id = PanelId(self.next_panel);
        if !self.root.as_mut()?.split_leaf(source, id, axis) {
            return None;
        }
        self.next_panel += 1;
        self.panels.insert(id, Panel::new(id, kind, item));
        self.focus_on(id);
        Some(id)
    }

    /// Moves `panel` to one edge of the field (`first`: left for `Row`, top for `Column`), taking half of it; the
    /// other panels keep their places in the other half. False when it is the only panel or unknown.
    pub fn move_to_edge(&mut self, panel: PanelId, axis: Axis, first: bool) -> bool {
        if !self.panels.contains_key(&panel) {
            return false;
        }
        let Some(root) = self.root.take() else { return false };
        let Some(rest) = root.clone().remove(panel) else {
            self.root = Some(root);
            return false;
        };
        let (moved, others) = ((Node::Leaf(panel), 0.5), (rest, 0.5));
        let children = if first { vec![moved, others] } else { vec![others, moved] };
        self.root = Some(Node::Split { axis, children });
        self.focus_on(panel);
        true
    }

    /// Hides a shown panel (its place and share stay); the focus moves on when it was in it.
    pub fn hide(&mut self, panel: PanelId) -> bool {
        let before = self.focus;
        if !self.hide_panel(panel) {
            return false;
        }
        if let Some(focus) = self.focus.filter(|f| Some(*f) != before) {
            self.focus_on(focus);
        }
        true
    }

    /// `hide` without recording the new focus: `hide_all` may hide that panel next.
    fn hide_panel(&mut self, panel: PanelId) -> bool {
        if !self.panels.contains_key(&panel) || self.hidden.contains(&panel) {
            return false;
        }
        if self.focus == Some(panel) {
            self.focus = self.successor(panel);
        }
        self.hidden.push(panel);
        true
    }

    /// Shows a hidden panel in its old place and focuses it.
    pub fn show(&mut self, panel: PanelId) -> bool {
        if !self.hidden.contains(&panel) {
            return false;
        }
        self.hidden.retain(|p| *p != panel);
        self.focus_on(panel);
        true
    }

    pub fn hide_all(&mut self, kind: KindId) {
        for panel in self.panels_of(kind) {
            self.hide_panel(panel);
        }
    }

    /// Shows every hidden panel of `kind` where it was; the focus goes to the kind's last focused panel.
    pub fn show_all(&mut self, kind: KindId) {
        let before = self.hidden.len();
        self.hidden.retain(|p| self.panels[p].kind() != kind);
        if self.hidden.len() == before {
            return;
        }
        let panels = self.panels_of(kind);
        let last = self.focused_before.iter().rev().find(|p| panels.contains(p));
        self.focus = last.or(panels.first()).copied();
    }

    /// Moves `delta` (a fraction of the split's shown extent, either sign) from one neighbour of `divider` to the
    /// other, keeping both positive.
    pub fn resize(&mut self, divider: &Divider, delta: f32) {
        let Some(children) = self.root.as_mut().and_then(|r| r.children_at_mut(&divider.path.0)) else {
            return;
        };
        let (before, after) = (divider.before, divider.after);
        if before >= children.len() || after >= children.len() {
            return;
        }
        let shown: f32 = children.iter().filter(|(n, _)| n.is_shown(&self.hidden)).map(|(_, s)| s).sum();
        let (least, most) = (MIN_SHARE - children[before].1, children[after].1 - MIN_SHARE);
        if least > most {
            return;
        }
        let moved = (delta * shown).max(least).min(most);
        children[before].1 += moved;
        children[after].1 -= moved;
    }

    /// Gives the shown children of the split at `path` equal shares.
    pub fn equalize(&mut self, path: &SplitPath) {
        let Some(children) = self.root.as_mut().and_then(|r| r.children_at_mut(&path.0)) else {
            return;
        };
        let mut shown: Vec<&mut f32> =
            children.iter_mut().filter(|(n, _)| n.is_shown(&self.hidden)).map(|(_, s)| s).collect();
        let each = shown.iter().map(|s| **s).sum::<f32>() / shown.len() as f32;
        shown.iter_mut().for_each(|s| **s = each);
    }

    pub fn panel(&self, panel: PanelId) -> Option<&Panel> {
        self.panels.get(&panel)
    }

    pub fn is_hidden(&self, panel: PanelId) -> bool {
        self.hidden.contains(&panel)
    }

    pub fn kind_state(&self, kind: KindId) -> KindState {
        let panels = self.panels_of(kind);
        if panels.is_empty() {
            return KindState::Absent;
        }
        if self.focus.is_some_and(|p| panels.contains(&p)) {
            return KindState::Focused;
        }
        if panels.iter().any(|p| !self.hidden.contains(p)) {
            return KindState::Shown;
        }
        KindState::Hidden
    }

    /// The items of all panels of `kind` (the badge).
    pub fn item_count(&self, kind: KindId) -> usize {
        self.panels.values().filter(|p| p.kind() == kind).map(|p| p.items().len()).sum()
    }

    /// Shown panels of `kind` in reading order (the tree's depth-first order), then hidden ones in hide order.
    pub fn panels_of(&self, kind: KindId) -> Vec<PanelId> {
        let of_kind = |p: &PanelId| self.panels[p].kind() == kind;
        let mut panels: Vec<PanelId> = self.shown_panels().into_iter().filter(of_kind).collect();
        panels.extend(self.hidden.iter().copied().filter(of_kind));
        panels
    }

    /// Every panel whatever its kind: the shown ones in reading order, then the hidden ones in hide order.
    pub fn all_panels(&self) -> Vec<PanelId> {
        let mut panels = self.shown_panels();
        panels.extend(self.hidden.iter().copied());
        panels
    }

    /// The tree with hidden leaves left out; `None` when nothing is shown.
    pub fn shown_tree(&self) -> Option<Shown> {
        self.root.as_ref()?.shown(&self.hidden, &mut Vec::new())
    }

    pub fn focus(&self) -> Option<(PanelId, ItemId)> {
        let panel = self.focus?;
        Some((panel, self.panels[&panel].active_item()))
    }

    fn has_item(&self, item: ItemId) -> bool {
        self.panels.values().any(|p| p.items().contains(&item))
    }

    fn shown_panels(&self) -> Vec<PanelId> {
        let mut leaves = Vec::new();
        if let Some(root) = &self.root {
            root.leaves(&mut leaves);
        }
        leaves.retain(|p| !self.hidden.contains(p));
        leaves
    }

    /// The shown panel that takes the space of `panel` when it goes: its nearest shown sibling in the same split
    /// (the next, else the previous), at the leaf next to it.
    fn successor(&self, panel: PanelId) -> Option<PanelId> {
        fn find(node: &Shown, panel: PanelId) -> Option<Option<PanelId>> {
            let Shown::Split { children, .. } = node else {
                return (*node == Shown::Panel(panel)).then_some(None);
            };
            let (at, found) = children.iter().enumerate().find_map(|(k, c)| Some((k, find(&c.node, panel)?)))?;
            if found.is_some() {
                return Some(found);
            }
            let next = children.get(at + 1).map(|c| (c, true));
            let (sibling, from_start) = next.or_else(|| Some((&children[at.checked_sub(1)?], false)))?;
            Some(Some(edge_leaf(&sibling.node, from_start)))
        }
        fn edge_leaf(node: &Shown, first: bool) -> PanelId {
            match node {
                Shown::Panel(p) => *p,
                Shown::Split { children, .. } => {
                    let child = if first { children.first() } else { children.last() };
                    edge_leaf(&child.expect("a split has children").node, first)
                }
            }
        }
        find(&self.shown_tree()?, panel)?
    }

    /// The focus moves to `successor` like any focus change, so it counts as the last active panel of its kind.
    fn focus_successor(&mut self, successor: Option<PanelId>) {
        match successor {
            Some(panel) => self.focus_on(panel),
            None => self.focus = None,
        }
    }

    fn focus_if_shown(&mut self, panel: PanelId) {
        if !self.hidden.contains(&panel) {
            self.focus_on(panel);
        }
    }

    fn focus_on(&mut self, panel: PanelId) {
        self.focused_before.retain(|p| *p != panel);
        self.focused_before.push(panel);
        self.focus = Some(panel);
    }
}
