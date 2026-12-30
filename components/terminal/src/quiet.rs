//! The tries of the terminals that were given up, for all of a window together: one at a time, in the order they came
//! to wait, so that a host that does not answer is not asked all the time and no session is left out.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, Instant};

use futures::channel::oneshot;
use gpui_kit::BackgroundExecutor;

/// After a quiet try that failed none begins for this long; also the time between two looks at the old window's host.
pub(crate) const ATTACH_AGAIN: Duration = Duration::from_secs(10);

#[derive(Default)]
pub(crate) struct QuietTries {
    taken: Cell<bool>,
    waiting: RefCell<VecDeque<oneshot::Sender<Turn>>>,
    /// On the executor's clock.
    not_before: Cell<Option<Instant>>,
}

/// Dropping it, also one that was never received, gives the turn to the next.
pub(crate) struct Turn(Rc<QuietTries>);

impl QuietTries {
    /// Returns when a quiet try may begin; no other one does until the turn is dropped.
    pub(crate) async fn turn(self: Rc<Self>, executor: BackgroundExecutor) -> Option<Turn> {
        let turn = if self.taken.replace(true) {
            let (pass, passed) = oneshot::channel();
            self.waiting.borrow_mut().push_back(pass);
            passed.await.ok()?
        } else {
            Turn(self.clone())
        };
        if let Some(at) = self.not_before.get() {
            executor.timer(at.saturating_duration_since(executor.now())).await;
        }
        Some(turn)
    }

    pub(crate) fn failed(&self, executor: &BackgroundExecutor) {
        self.not_before.set(Some(executor.now() + ATTACH_AGAIN));
    }

    pub(crate) fn succeeded(&self) {
        self.not_before.set(None);
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let next = self.0.waiting.borrow_mut().pop_front();
        match next {
            // A waiter that is gone hands the turn back, which passes it on as it drops.
            Some(next) => drop(next.send(Turn(self.0.clone()))),
            None => self.0.taken.set(false),
        }
    }
}
