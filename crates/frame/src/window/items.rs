//! The window's items: the new-item path, the tab close and the panel actions.

use contract::points::RestoreItem;

use super::*;

impl AppWindow {
    /// The folder new items start in: none while there is no open folder or it is gone.
    pub(super) fn usable_folder(&self) -> Option<PathBuf> {
        self.folder.path().filter(|_| !self.folder.is_gone()).map(Path::to_path_buf)
    }

    pub(super) fn new_item(&mut self, kind: KindId, target: NewAt, cx: &mut Context<Self>) {
        if !self.work.read(cx).waits
            && let Some(folder) = self.usable_folder()
        {
            self.add_item(kind, folder, target, None, cx);
        }
    }

    /// `kept` is the tab of a kept layout the item comes back in.
    pub(super) fn add_item(
        &mut self,
        kind: KindId,
        folder: PathBuf,
        target: NewAt,
        kept: Option<&RestoreItem>,
        cx: &mut Context<Self>,
    ) -> Option<ItemId> {
        let id = self.work.update(cx, |work, _| work.new_item());
        // The item closes its tab when it ends by itself.
        let this = cx.weak_entity();
        let ended = ItemEnded::new(move |cx| {
            let _ = this.update(cx, |this, cx| this.close_tab(id, cx));
        });
        let made = match self.kinds.get(kind).open(&folder, kept, &self.parts, self.ports.clone(), ended, cx) {
            Some(Ok(item)) => {
                self.work.update(cx, |work, cx| work.add(target, kind, id, item, cx));
                Some(id)
            }
            Some(Err(notice)) => {
                self.notices.push(frame_notice(notice));
                None
            }
            None => None,
        };
        cx.notify();
        made
    }

    /// Ends the item at once and without a question.
    pub(super) fn close_tab(&mut self, item: ItemId, cx: &mut Context<Self>) {
        self.work.update(cx, |work, cx| work.close(item, cx));
        cx.notify();
    }

    /// One of the kind's panel actions (such as Restart Terminal); an item that cannot do it closes with the notice.
    pub(super) fn act_on(&mut self, item: ItemId, action: &'static str, cx: &mut Context<Self>) {
        let Some(folder) = self.usable_folder() else { return };
        if let Err(notice) = self.work.update(cx, |work, cx| work.act(item, action, &folder, cx)) {
            self.close_tab(item, cx);
            self.notices.push(frame_notice(notice));
        }
        cx.notify();
    }
}

/// A part's notice as the frame's own model; the frame assigns its id.
pub(super) fn frame_notice(notice: contract::Notice) -> Notice {
    Notice { id: 0, title: notice.title, detail: notice.detail, path: notice.path, detail_path: notice.detail_path }
}

