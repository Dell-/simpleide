//! The take that comes after a restart's hand-over ended: the frame asked to be told of it.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;

use contract::{Over, TakenLate};
use terminal::HostLink;

#[derive(Default)]
pub(crate) struct LateTake {
    /// The process of the host that the saved state named; a link the window makes later has another one.
    host: Cell<u32>,
    /// Some until the take was told.
    tell: RefCell<Option<TakenLate>>,
    /// Of every hand-over that ended with `Waits`: a later one forgets none, whose window may still take its host.
    given: RefCell<HashSet<u32>>,
}

impl LateTake {
    /// Until `saved`, a hand-over gives no host away.
    pub(crate) fn saving(&self) {
        self.host.set(0);
    }

    pub(crate) fn saved(&self, host_pid: u32) {
        self.host.set(host_pid);
        self.tell.take();
    }

    pub(crate) fn over(&self, why: Over) {
        if let Over::Waits(tell) = why {
            let host = self.host.get();
            if host != 0 {
                self.given.borrow_mut().insert(host);
            }
            self.tell.replace(Some(tell));
        }
    }

    /// Whether the close must not signal the host `host_pid`: it was given away, and another window has it or may
    /// still take it. A host whose link is not cut would have said `Taken`.
    pub(crate) fn spares(&self, host_pid: u32, cut: bool, handing_over: bool) -> bool {
        (handing_over && host_pid == self.host.get()) || (cut && self.given.borrow().contains(&host_pid))
    }

    /// What to tell, once, when `link`, one a terminal of the window is on, is the named one and was taken.
    pub(crate) fn heard(&self, link: &HostLink) -> Option<TakenLate> {
        if link.host_pid() != self.host.get() || !link.is_taken() {
            return None;
        }
        self.tell.take()
    }
}
