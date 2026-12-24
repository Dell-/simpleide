use crate::{ItemId, KindId, PanelId};

/// What closing an item of a panel left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CloseResult {
    Unknown,
    /// The panel is empty now and must be removed.
    LastGone,
    /// The panel's active item after the close.
    Active(ItemId),
}

/// A tab group of one kind: ordered items and the active one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Panel {
    id: PanelId,
    kind: KindId,
    items: Vec<ItemId>,
    active: usize,
    preview: Option<ItemId>,
    pinned: usize,
}

impl Panel {
    pub(crate) fn new(id: PanelId, kind: KindId, first: ItemId) -> Self {
        Self { id, kind, items: vec![first], active: 0, preview: None, pinned: 0 }
    }

    pub fn id(&self) -> PanelId {
        self.id
    }

    pub fn kind(&self) -> KindId {
        self.kind
    }

    pub fn items(&self) -> &[ItemId] {
        &self.items
    }

    /// Whether this tab is in the panel's pinned prefix.
    pub fn is_pinned(&self, item: ItemId) -> bool {
        self.items[..self.pinned].contains(&item)
    }

    pub(crate) fn insert_pinned(&mut self, item: ItemId) {
        self.active = self.pinned;
        self.items.insert(self.pinned, item);
        self.pinned += 1;
    }

    pub(crate) fn pin_first(&mut self) {
        self.pinned = 1;
    }

    /// The first index `item` may take: after the pinned tabs, and after the preview tab unless it is that tab.
    pub fn first_place(&self, item: ItemId) -> usize {
        self.pinned + usize::from(self.preview.is_some_and(|preview| preview != item))
    }

    /// The preview tab (at most one), when the panel has one: the first after the pinned tabs.
    pub fn preview(&self) -> Option<ItemId> {
        self.preview
    }

    pub fn active_item(&self) -> ItemId {
        self.items[self.active]
    }

    /// Appends `item` and makes it active; false when the panel already holds it.
    pub(crate) fn add_item(&mut self, item: ItemId) -> bool {
        if self.items.contains(&item) {
            return false;
        }
        self.items.push(item);
        self.active = self.items.len() - 1;
        true
    }

    /// Puts `item` right of the active tab, never before the preview, and makes it active; false when the panel
    /// already holds it.
    pub(crate) fn insert_item(&mut self, item: ItemId) -> bool {
        if self.items.contains(&item) {
            return false;
        }
        self.insert_at(item, self.active + 1);
        true
    }

    pub(crate) fn insert_at(&mut self, item: ItemId, index: usize) {
        self.active = index.clamp(self.first_place(item), self.items.len());
        self.items.insert(self.active, item);
    }

    /// A preview tab moved to another place becomes an ordinary one.
    pub(crate) fn move_item(&mut self, item: ItemId, index: usize) {
        if index.min(self.items.len() - 1) > self.pinned {
            self.keep(item);
        }
        let from = self.items.iter().position(|tab| *tab == item).expect("the item belongs to this panel");
        self.items.remove(from);
        self.insert_at(item, index);
    }

    /// Makes `item` the preview tab, in place of the old one if any; returns the replaced item. `None` when the
    /// panel already holds `item`.
    pub(crate) fn replace_preview(&mut self, item: ItemId) -> Option<Option<ItemId>> {
        if self.items.contains(&item) {
            return None;
        }
        let old = self.preview.replace(item);
        self.items.retain(|tab| Some(*tab) != old);
        self.insert_at(item, self.pinned);
        Some(old)
    }

    /// Makes `item` the preview tab when the panel has none yet; false otherwise (the panel's preview is replaced
    /// through `replace_preview`).
    pub(crate) fn mark_preview(&mut self, item: ItemId) -> bool {
        if self.preview.is_some() || self.is_pinned(item) || !self.items.contains(&item) {
            return false;
        }
        let active = self.active_item();
        self.preview = Some(item);
        self.items.retain(|tab| *tab != item);
        self.items.insert(self.pinned, item);
        self.set_active(active);
        true
    }

    /// Makes the preview `item` an ordinary tab; false when it is not the preview.
    pub(crate) fn keep(&mut self, item: ItemId) -> bool {
        if self.preview != Some(item) {
            return false;
        }
        self.preview = None;
        true
    }

    pub(crate) fn set_active(&mut self, item: ItemId) -> bool {
        let Some(index) = self.items.iter().position(|i| *i == item) else {
            return false;
        };
        self.active = index;
        true
    }

    /// Closes `item`. Closing the active item activates the tab to its right, else to its left; closing
    /// another one keeps the active item.
    pub(crate) fn close_item(&mut self, item: ItemId) -> CloseResult {
        let Some(index) = self.items.iter().position(|i| *i == item) else {
            return CloseResult::Unknown;
        };
        self.items.remove(index);
        if self.preview == Some(item) {
            self.preview = None;
        }
        if self.items.is_empty() {
            return CloseResult::LastGone;
        }
        if index < self.active {
            self.active -= 1;
        }
        self.active = self.active.min(self.items.len() - 1);
        CloseResult::Active(self.active_item())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel_abc() -> Panel {
        let mut p = Panel::new(PanelId(1), KindId(1), ItemId(1));
        assert!(p.add_item(ItemId(2)));
        assert!(p.add_item(ItemId(3)));
        p
    }

    #[test]
    fn add_item_refuses_a_duplicate() {
        let mut p = panel_abc();
        assert!(!p.add_item(ItemId(2)));
        assert_eq!(p.items().len(), 3);
    }

    #[test]
    fn closing_another_item_keeps_the_active_one() {
        let mut p = panel_abc();
        assert_eq!(p.close_item(ItemId(1)), CloseResult::Active(ItemId(3)));
        assert_eq!(p.items(), &[ItemId(2), ItemId(3)]);
        assert_eq!(p.active_item(), ItemId(3));

        let mut p = panel_abc();
        assert!(p.set_active(ItemId(2)));
        assert_eq!(p.close_item(ItemId(1)), CloseResult::Active(ItemId(2)));
    }

    #[test]
    fn closing_an_unknown_item_changes_nothing() {
        let mut p = panel_abc();
        assert_eq!(p.close_item(ItemId(9)), CloseResult::Unknown);
        assert_eq!(p.items().len(), 3);
        assert!(!p.set_active(ItemId(9)));
    }
}
