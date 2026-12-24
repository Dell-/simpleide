//! The port that says which files have a tab in this window. The tabs of the file kinds name them, as they do
//! for the kept layout.

use std::collections::HashSet;

use super::*;

impl AppWindow {
    pub(super) fn open_files_port(cx: &mut Context<Self>) -> Entity<HashSet<PathBuf>> {
        cx.observe_global::<contract::renames::Renames>(|_, cx| {
            // The items move their paths in their own observers of the rename, all of which run before this.
            let this = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = this.update(cx, |this, cx| this.offer_open_files(cx));
            });
        })
        .detach();
        cx.new(|_| HashSet::new())
    }

    /// The work area notifies for every tab that comes or goes.
    pub(super) fn follow_open_files(work: &Entity<WorkArea>, cx: &mut Context<Self>) {
        cx.observe(work, |this, _, cx| this.offer_open_files(cx)).detach();
    }

    fn offer_open_files(&mut self, cx: &mut Context<Self>) {
        let tabs = self.work.read(cx).file_items(cx);
        let open: HashSet<PathBuf> = tabs.into_iter().map(|(_, path)| path.into()).collect();
        self.ports.open_files.update(cx, |files, cx| {
            if *files != open {
                *files = open;
                cx.notify();
            }
        });
    }
}
