//! The take that comes after a restart's hand-over ended: the frame asked to be told of it.

use std::cell::{Cell, RefCell};

use contract::{Over, TakenLate};
use terminal::HostLink;

#[derive(Default)]
pub(crate) struct LateTake {
    /// The process of the host that the saved state named; a link the window makes later has another one.
    host: Cell<u32>,
    /// Some until the take was told.
    tell: RefCell<Option<TakenLate>>,
}

impl LateTake {
    pub(crate) fn saved(&self, host_pid: u32) {
        self.host.set(host_pid);
        self.tell.take();
    }

    pub(crate) fn over(&self, why: Over) {
        if let Over::Waits(tell) = why {
            self.tell.replace(Some(tell));
        }
    }

    /// What to tell, once, when `link`, one a terminal of the window is on, is the named one and was taken.
    pub(crate) fn heard(&self, link: &HostLink) -> Option<TakenLate> {
        if link.host_pid() != self.host.get() || !link.is_taken() {
            return None;
        }
        self.tell.take()
    }
}
