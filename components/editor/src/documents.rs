//! The files open in one window: a file is one tab whatever path names it, and tabs of one name are told apart.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use contract::{ItemKey, Placement, TextPosition};
use editor::file::Limits;
use editor::labels;
use editor::large::{Setup, Source};
#[cfg(feature = "test-support")]
use gpui_kit::Global;
use gpui_kit::{App, WeakEntity};

use crate::change_item::ChangeView;
use crate::text_item::TextView;
use crate::text_item::keeping::{self, Home};
use crate::text_item::view_bar::BrowserPlaces;

/// How large files are told apart and read: the product's way, or what a behaviour test sets.
#[derive(Clone)]
pub struct LargeSetup {
    pub limits: Limits,
    pub thread: Setup,
    /// Makes what the thread reads from the file it opened.
    pub wrap: Arc<dyn Fn(File) -> Box<dyn Source + Send> + Send + Sync>,
}

impl Default for LargeSetup {
    fn default() -> Self {
        Self {
            limits: Limits::PRODUCT,
            thread: Setup::PRODUCT,
            wrap: Arc::new(|file| Box::new(file)),
        }
    }
}

#[cfg(feature = "test-support")]
impl Global for LargeSetup {}

pub(crate) fn large_setup(_cx: &App) -> LargeSetup {
    #[cfg(feature = "test-support")]
    if let Some(set) = _cx.try_global::<LargeSetup>() {
        return set.clone();
    }
    LargeSetup::default()
}

/// A text tab made before its file was read.
pub(crate) type LoadingTab = (ItemKey, WeakEntity<TextView>);
use crate::showing::Showing;
use crate::watch::Watches;

pub(crate) fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
}

/// Where the last rename of the tree moved `path`, if it did.
pub(crate) fn renamed(path: &Path, cx: &App) -> Option<PathBuf> {
    let (from, to) = cx.global::<contract::renames::Renames>().log.last()?;
    contract::renames::moved(path, from, to)
}

#[cfg(feature = "test-support")]
thread_local! {
    static LIVE: Cell<usize> = const { Cell::new(0) };
}

/// How many open files of this thread's windows have an item that lives, for the behaviour tests.
#[cfg(feature = "test-support")]
pub fn live_documents() -> usize {
    LIVE.get()
}

/// The path a tab shows, which its view moves along a rename.
pub(crate) type SharedPath = Rc<RefCell<PathBuf>>;

#[derive(Default)]
pub(crate) struct Documents {
    open: RefCell<Vec<Open>>,
    /// By the identity of the file being read.
    reading: RefCell<HashMap<PathBuf, Wanted>>,
    requests: Cell<u64>,
    watches: Rc<Watches>,
    showing: Rc<Showing>,
    home: Rc<Home>,
    browsers: BrowserPlaces,
    /// The tabs that ask about a change, the oldest first.
    changes: RefCell<Vec<ChangeTab>>,
}

pub(crate) struct ChangeTab {
    pub(crate) key: ItemKey,
    pub(crate) placement: Placement,
    pub(crate) view: WeakEntity<ChangeView>,
}

struct Open {
    path: SharedPath,
    /// `disk::identity` of the path when the file was read.
    identity: PathBuf,
    /// None until the tab is made.
    key: Option<ItemKey>,
    /// Set for a text file's tab.
    text: Option<WeakEntity<TextView>>,
}

/// What the requests for a file being read want of it.
pub(crate) struct Wanted {
    /// An ordinary tab with the focus, not the preview.
    pub(crate) keep: bool,
    /// Where the latest request that named a place wants the cursor.
    pub(crate) at: Option<TextPosition>,
    /// The number of the latest request.
    pub(crate) request: u64,
    pub(crate) placement: Placement,
    /// The tab that waits for this read; `None` when the tab is made once the file is read.
    pub(crate) tab: Option<LoadingTab>,
}

/// An item's place among the open files, for as long as the item lives.
pub(crate) struct Document {
    documents: Rc<Documents>,
    pub(crate) path: SharedPath,
}

impl Document {
    pub(crate) fn showing(&self) -> Rc<Showing> {
        self.documents.showing()
    }

    pub(crate) fn home(&self) -> Rc<Home> {
        self.documents.home()
    }

    pub(crate) fn browsers(&self) -> BrowserPlaces {
        self.documents.browsers()
    }

    /// The folders that tell the tab apart from others of the same file name.
    pub(crate) fn description(&self) -> Option<String> {
        let name = self.path.borrow().file_name()?.to_owned();
        let mut own = 0;
        let mut twins = Vec::new();
        for open in self.documents.open.borrow().iter() {
            let path = open.path.borrow();
            if path.file_name() == Some(&name) {
                if Rc::ptr_eq(&open.path, &self.path) {
                    own = twins.len();
                }
                twins.push(path.clone());
            }
        }
        labels::describe_one(&twins, own)
    }
}

impl Drop for Document {
    fn drop(&mut self) {
        self.documents.open.borrow_mut().retain(|open| !Rc::ptr_eq(&open.path, &self.path));
        #[cfg(feature = "test-support")]
        LIVE.set(LIVE.get() - 1);
    }
}

impl Documents {
    /// The watches of the folders of the open files: where an item of any kind asks to hear of changes.
    pub(crate) fn watches(&self) -> Rc<Watches> {
        self.watches.clone()
    }

    /// Which of the open files the window shows.
    pub(crate) fn showing(&self) -> Rc<Showing> {
        self.showing.clone()
    }

    /// Where the window keeps edits that are not saved.
    pub(crate) fn home(&self) -> Rc<Home> {
        self.home.clone()
    }

    /// Where the window looks for the system's browsers.
    pub(crate) fn browsers(&self) -> BrowserPlaces {
        self.browsers.clone()
    }

    /// The window goes: every text's edits are kept as they are now, within `limit`.
    pub(crate) fn keep_all(&self, limit: Duration, cx: &mut App) {
        let views: Vec<_> = self.open.borrow().iter().filter_map(|open| open.text.as_ref()?.upgrade()).collect();
        let writes = views.iter().filter_map(|view| view.update(cx, |view, cx| view.keep_at_the_end(cx)));
        keeping::keep_all(writes.collect(), limit);
    }

    pub(crate) fn next_request(&self) -> u64 {
        self.requests.set(self.requests.get() + 1);
        self.requests.get()
    }

    /// A preview asked for before another request is not wanted any more.
    pub(crate) fn is_latest(&self, request: u64) -> bool {
        self.requests.get() == request
    }

    pub(crate) fn open_paths(&self) -> Vec<SharedPath> {
        self.open.borrow().iter().map(|open| open.path.clone()).collect()
    }

    /// The tab of the file `identity` names. `current` holds identities worked out for this request, which follow
    /// renames and links changed since; a tab made after that has the one of its own read. `exists` tells whether the
    /// tab is in the work area asked for.
    pub(crate) fn find(
        &self,
        identity: &Path,
        current: &[(SharedPath, PathBuf)],
        exists: impl Fn(ItemKey) -> bool,
    ) -> Option<ItemKey> {
        let open = self.open.borrow();
        let same = open.iter().filter(|open| {
            let now = current.iter().find(|(path, _)| Rc::ptr_eq(path, &open.path));
            now.map_or(&open.identity, |(_, identity)| identity) == identity
        });
        same.filter_map(|open| open.key).find(|key| exists(*key))
    }

    /// Notes what is wanted of the file; true when the caller has to read it, false when a read is in flight.
    pub(crate) fn want(&self, identity: PathBuf, mut wanted: Wanted) -> bool {
        match self.reading.borrow_mut().entry(identity) {
            Entry::Occupied(mut reading) => {
                wanted.keep |= reading.get().keep;
                wanted.at = wanted.at.or(reading.get().at);
                reading.insert(wanted);
                false
            }
            Entry::Vacant(reading) => {
                reading.insert(wanted);
                true
            }
        }
    }

    /// The read ended: what is wanted of it now.
    pub(crate) fn read_ended(&self, identity: &Path) -> Option<Wanted> {
        self.reading.borrow_mut().remove(identity)
    }

    pub(crate) fn register(self: &Rc<Self>, path: PathBuf, identity: PathBuf) -> Document {
        let path = Rc::new(RefCell::new(path));
        self.open.borrow_mut().push(Open { path: path.clone(), identity, key: None, text: None });
        #[cfg(feature = "test-support")]
        LIVE.set(LIVE.get() + 1);
        Document { documents: self.clone(), path }
    }

    pub(crate) fn opened(&self, path: &SharedPath, key: ItemKey, text: Option<WeakEntity<TextView>>) {
        if let Some(open) = self.open.borrow_mut().iter_mut().find(|open| Rc::ptr_eq(&open.path, path)) {
            open.key = Some(key);
            open.text = text;
        }
    }

    /// The text view of the tab `key`, if it shows a text file.
    pub(crate) fn text_view(&self, key: ItemKey) -> Option<WeakEntity<TextView>> {
        self.open.borrow().iter().find(|open| open.key == Some(key))?.text.clone()
    }

    /// Whether a tab of the file holds text that is not on the disk.
    pub(crate) fn is_unsaved(&self, path: &Path, identity: &Path, cx: &App) -> bool {
        let open = self.open.borrow();
        let same = open.iter().filter(|open| open.identity == identity || *open.path.borrow() == path);
        same.filter_map(|open| open.text.as_ref()?.upgrade()).any(|view| view.read(cx).is_unsaved())
    }

    pub(crate) fn add_change(&self, tab: ChangeTab, cx: &mut App) {
        self.changes.borrow_mut().push(tab);
        self.show_next_change(cx);
    }

    /// Brings the oldest change to the screen, without the focus: not in the place of another one, which the user may
    /// be about to answer, nor of a text that has the keys.
    pub(crate) fn show_next_change(&self, cx: &mut App) {
        let next = {
            let mut changes = self.changes.borrow_mut();
            changes.retain(|tab| tab.view.upgrade().is_some() && tab.placement.exists(tab.key, cx));
            let on_screen =
                changes.iter().any(|tab| tab.view.read_with(cx, |view, _| view.is_on_screen()).unwrap_or(false));
            if on_screen || self.showing.has_keys() {
                return;
            }
            let mut asking = changes.iter().filter(|tab| tab.view.read_with(cx, |view, _| view.asks()).unwrap_or(false));
            asking.next().map(|tab| (tab.placement.clone(), tab.key))
        };
        if let Some((placement, key)) = next {
            placement.show(key, false, cx);
        }
    }
}
