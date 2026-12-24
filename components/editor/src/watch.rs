//! The folders of the files open in one window, under one watch that lives while a file is open.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};

use file_tree::{DiskChange, FolderWatch};
use gpui_kit::base::async_util::unbounded;
use gpui_kit::{App, EntityId};

/// What an item does when something in its folder changed: it looks at its file.
pub(crate) type Look = Rc<dyn Fn(&mut App)>;

#[derive(Default)]
pub struct Watches(RefCell<State>, #[cfg(feature = "test-support")] test::Counts);

#[derive(Default)]
struct State {
    /// None with no file open, and when the watch could not start: the next tab opened tries again.
    watch: Option<FolderWatch>,
    folders: BTreeMap<PathBuf, HashMap<EntityId, Look>>,
}

impl State {
    /// Takes `item` out of every folder but `keep`; a folder with no item left is no longer watched.
    fn leave(&mut self, item: EntityId, keep: Option<&Path>) {
        self.folders.retain(|path, items| {
            if Some(path.as_path()) != keep {
                items.remove(&item);
            }
            !items.is_empty()
        });
    }

    fn watch_folders(&mut self) {
        let dirs: Vec<PathBuf> = self.folders.keys().cloned().collect();
        if let Some(watch) = &mut self.watch {
            watch.watch_only(&dirs);
        }
    }
}

impl Watches {
    /// Has `look` called for every change in `folder`, and in no folder `item` asked for before. Asking again for the
    /// same folder renews a watch whose folder was removed and made again.
    pub(crate) fn watch(self: &Rc<Self>, item: EntityId, folder: &Path, look: Look, cx: &mut App) {
        let mut state = self.0.borrow_mut();
        let new_item = !state.folders.values().any(|items| items.contains_key(&item));
        state.leave(item, Some(folder));
        state.folders.entry(folder.to_path_buf()).or_default().insert(item, look);
        if state.watch.is_none() && new_item {
            state.watch = start(Rc::downgrade(self), folder, cx);
            #[cfg(feature = "test-support")]
            self.1.started(state.watch.is_some());
        }
        state.watch_folders();
    }

    pub(crate) fn unwatch(&self, item: EntityId) {
        let mut state = self.0.borrow_mut();
        state.leave(item, None);
        if state.folders.is_empty() {
            state.watch = None;
        }
        state.watch_folders();
    }

    /// The items the changes concern.
    fn looks(&self, changes: &[DiskChange]) -> Vec<Look> {
        let state = self.0.borrow();
        let folders: Vec<(&PathBuf, &HashMap<EntityId, Look>)> = if changes.contains(&DiskChange::Rescan) {
            state.folders.iter().collect()
        } else {
            let changed = changes.iter().filter_map(|change| match change {
                DiskChange::Dir(dir) => state.folders.get_key_value(dir),
                DiskChange::Rescan => None,
            });
            changed.collect()
        };
        let mut looks = Vec::new();
        for (_folder, items) in folders {
            #[cfg(feature = "test-support")]
            self.1.looked(_folder, items.len());
            looks.extend(items.values().cloned());
        }
        looks
    }

    /// The watched folders, for the behaviour tests.
    #[cfg(feature = "test-support")]
    pub fn dirs(&self) -> Vec<PathBuf> {
        self.0.borrow().folders.keys().cloned().collect()
    }
}

#[cfg(feature = "test-support")]
pub mod test {
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};

    use gpui_kit::{App, BorrowAppContext as _, Global};

    use super::Watches;

    #[derive(Default)]
    pub(super) struct Counts {
        starts: Cell<usize>,
        looks: RefCell<HashMap<PathBuf, usize>>,
    }

    impl Counts {
        pub(super) fn started(&self, ok: bool) {
            self.starts.set(self.starts.get() + usize::from(ok));
        }

        pub(super) fn looked(&self, folder: &Path, count: usize) {
            *self.looks.borrow_mut().entry(folder.to_path_buf()).or_default() += count;
        }
    }

    /// While set, a watch cannot start, as at the system's limit.
    #[derive(Default)]
    pub(super) struct Refused(pub(super) bool);

    impl Global for Refused {}

    impl Watches {
        /// How many watches were started.
        pub fn starts(&self) -> usize {
            self.1.starts.get()
        }

        pub fn is_watching(&self) -> bool {
            self.0.borrow().watch.is_some()
        }

        /// How many times a change made a file of `folder` be looked at.
        pub fn looks_of(&self, folder: &Path) -> usize {
            self.1.looks.borrow().get(folder).copied().unwrap_or_default()
        }

        pub fn refuse_start(refuse: bool, cx: &mut App) {
            cx.default_global::<Refused>();
            cx.update_global::<Refused, _>(|refused, _| refused.0 = refuse);
        }
    }
}

/// The watch and the task that hands its batches to the items of the folders changed; the task ends with the watch.
/// `folder` only names it in the log.
fn start(watches: Weak<Watches>, folder: &Path, cx: &mut App) -> Option<FolderWatch> {
    #[cfg(feature = "test-support")]
    if cx.try_global::<test::Refused>().is_some_and(|refused| refused.0) {
        log::warn!("{}: the watch was refused", folder.display());
        return None;
    }
    let (changes, incoming) = unbounded();
    let watch = FolderWatch::start_folders(move |batch| {
        let _ = changes.try_send(batch);
    })
    .inspect_err(|e| log::warn!("{}: {e}", folder.display()))
    .ok()?;
    cx.spawn(async move |cx| {
        while let Ok(batch) = incoming.recv().await {
            let Some(watches) = watches.upgrade() else { break };
            cx.update(|cx| watches.looks(&batch).iter().for_each(|look| look(cx)));
        }
    })
    .detach();
    Some(watch)
}
