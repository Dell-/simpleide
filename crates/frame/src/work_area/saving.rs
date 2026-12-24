//! The saves nobody is asked about, and how long a close waits for them.

use std::future::Future as _;
use std::task::Poll;
use std::time::Duration;

use gpui_kit::*;
use layout::ItemId;

use super::WorkArea;

/// How long a close waits for an item that saves itself; a disk that hangs then gets the question.
pub(super) const SAVING_LIMIT: Duration = Duration::from_secs(2);

impl WorkArea {
    pub(super) fn saves_itself(&self, item: ItemId, cx: &App) -> bool {
        self.tabs.get(&item).is_some_and(|tab| tab.item.saves_itself(cx))
    }

    /// Saves those of `items` that need no question for it, and waits no longer than `SAVING_LIMIT`.
    pub(crate) fn save_themselves(&mut self, mut items: Vec<ItemId>, cx: &mut App) -> Task<()> {
        items.retain(|item| self.saves_itself(*item, cx));
        let save = within(SAVING_LIMIT, self.save(items, cx), cx);
        cx.spawn(async move |_| {
            let _ = save.await;
        })
    }

    /// The item holds the text of a file that is gone.
    pub(super) fn is_deleted(&self, item: ItemId, cx: &App) -> bool {
        self.unsaved_among(&[item], cx).iter().any(|file| file.deleted)
    }
}

/// The answer of `task`, or `None` once `limit` has passed. What the task waits for goes on without it.
pub(super) fn within<T: 'static>(limit: Duration, task: Task<T>, cx: &App) -> Task<Option<T>> {
    let limit = cx.background_executor().timer(limit);
    cx.spawn(async move |_| {
        let (mut task, mut limit) = (std::pin::pin!(task), std::pin::pin!(limit));
        std::future::poll_fn(|cx| match task.as_mut().poll(cx) {
            Poll::Ready(answer) => Poll::Ready(Some(answer)),
            Poll::Pending => limit.as_mut().poll(cx).map(|()| None),
        })
        .await
    })
}
