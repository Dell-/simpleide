//! Where a behaviour test holds a background step, so that it can act while the step is in flight. Without
//! `test-support` nothing is held.

use std::future::Future;

use gpui_kit::App;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The resolve of the paths a request compares.
    Identity,
    /// The read that opens a file.
    Open,
    /// A look at the disk for an open file.
    Look,
    /// The write of a save.
    Write,
    /// The compare of a long text with the saved one.
    Compare,
    /// The read of the disk's version for the compare view.
    DiskRead,
    /// The patch between that version and the text of the tab.
    Patch,
    /// The search of the find bar, in the text tab.
    Find,
    /// The new text of a Replace All.
    Replace,
}

#[cfg(not(feature = "test-support"))]
pub(crate) fn gate(_: Step, _: &App) -> impl Future<Output = ()> + Send + 'static {
    std::future::ready(())
}

#[cfg(feature = "test-support")]
pub(crate) fn gate(step: Step, cx: &App) -> impl Future<Output = ()> + Send + 'static {
    let held = cx.try_global::<test::Held>().and_then(|held| held.of(step));
    let executor = cx.background_executor().clone();
    async move {
        if let Some((seen, release)) = held {
            seen.arrive(executor.is_main_thread());
            // An error: the test dropped its `Hold`, which lets every step through.
            let _ = release.recv().await;
        }
    }
}

#[cfg(feature = "test-support")]
pub mod test {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use gpui_kit::base::async_util::{Receiver, Sender, unbounded};
    use gpui_kit::{App, BorrowAppContext as _, Global};

    use super::Step;

    #[derive(Default)]
    pub(super) struct Held(Vec<(Step, Arc<Seen>, Receiver<()>)>);

    #[derive(Default)]
    pub(super) struct Seen {
        arrived: AtomicUsize,
        on_ui_thread: AtomicBool,
    }

    impl Seen {
        pub(super) fn arrive(&self, on_ui_thread: bool) {
            self.arrived.fetch_add(1, Ordering::SeqCst);
            self.on_ui_thread.fetch_or(on_ui_thread, Ordering::SeqCst);
        }
    }

    impl Global for Held {}

    impl Held {
        pub(super) fn of(&self, step: Step) -> Option<(Arc<Seen>, Receiver<()>)> {
            let found = self.0.iter().rev().find(|(held, ..)| *held == step)?;
            Some((found.1.clone(), found.2.clone()))
        }
    }

    /// Holds every step of one kind from now on, until released one by one or dropped.
    pub struct Hold {
        seen: Arc<Seen>,
        release: Sender<()>,
    }

    impl Hold {
        pub fn new(step: Step, cx: &mut App) -> Self {
            let (release, held) = unbounded();
            let seen = Arc::new(Seen::default());
            cx.default_global::<Held>();
            cx.update_global::<Held, _>(|all, _| all.0.push((step, seen.clone(), held)));
            Self { seen, release }
        }

        /// How many steps have come to the hold.
        pub fn arrived(&self) -> usize {
            self.seen.arrived.load(Ordering::SeqCst)
        }

        /// Whether a step that came to the hold ran on the UI thread.
        pub fn ran_on_ui_thread(&self) -> bool {
            self.seen.on_ui_thread.load(Ordering::SeqCst)
        }

        pub fn release_one(&self) {
            let _ = self.release.try_send(());
        }
    }
}
