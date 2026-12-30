//! The `Placement` the window gives a file opener: the panels of one kind in this window's work area.

use contract::{AddMode, ItemKey, NoRoom, PlacementHost, WorkItem};
use gpui_kit::*;
use layout::KindId;

use super::AppWindow;

pub(super) struct KindPlacement {
    pub(super) window: WeakEntity<AppWindow>,
    pub(super) kind: KindId,
    /// The work area when the file was asked for: opening another folder makes a new one. None for the tabs of a
    /// hand-over, which belong to the window whichever folder it shows and always have room.
    pub(super) work: Option<EntityId>,
}

impl KindPlacement {
    fn serves(&self, window: &AppWindow) -> bool {
        self.work.is_none_or(|work| window.work.entity_id() == work)
    }

    /// Runs `act` on that work area; `None` when the window is gone or shows another folder.
    fn with_work<R>(
        &self,
        cx: &mut App,
        act: impl FnOnce(&mut crate::work_area::WorkArea, &mut Context<crate::work_area::WorkArea>) -> R,
    ) -> Option<R> {
        let run = |window: &mut AppWindow, cx: &mut Context<AppWindow>| {
            self.serves(window).then(|| window.work.update(cx, act))
        };
        self.window.update(cx, run).ok().flatten()
    }
}

impl PlacementHost for KindPlacement {
    fn add(&self, item: Box<dyn WorkItem>, mode: AddMode, cx: &mut App) -> Result<ItemKey, NoRoom> {
        // With its folder left, the item is dropped: there is nobody to tell, and the key is of no tab.
        let any_room = self.work.is_none();
        self.with_work(cx, |work, cx| work.place(self.kind, item, mode, any_room, cx)).unwrap_or(Ok(ItemKey(0)))
    }

    fn show(&self, key: ItemKey, focus: bool, cx: &mut App) {
        self.with_work(cx, |work, cx| work.show_item(key, focus, cx));
    }

    fn keep(&self, key: ItemKey, cx: &mut App) {
        self.with_work(cx, |work, cx| work.keep_key(key, cx));
    }

    fn close(&self, key: ItemKey, cx: &mut App) {
        self.with_work(cx, |work, cx| work.close_key(key, cx));
    }

    fn exists(&self, key: ItemKey, cx: &App) -> bool {
        let has = |window: &AppWindow, cx: &App| self.serves(window) && window.work.read(cx).has_key(key);
        self.window.read_with(cx, has).unwrap_or(false)
    }
}
