//! The window's ports and the types they carry: files, the clock, the read half of the
//! contributions.

use std::any::Any;
use std::collections::HashSet;
use std::fmt;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{App, Entity};

use crate::{FolderGone, LaunchFacts, OpenFile, Point, PointId, PostNotice, WorkItem};

/// The weekday of a civil time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weekday {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

/// A moment in the user's local civil time: `month` is 1..=12, `day` 1..=31, `hour` 0..=23.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CivilTime {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub weekday: Weekday,
    pub hour: u8,
    pub minute: u8,
}

/// The window's clock: Unix seconds in, plain civil values out. The frame makes it; no part has its own.
#[derive(Clone)]
pub struct Clock {
    now: Rc<dyn Fn() -> i64>,
    civil: Rc<dyn Fn(i64) -> CivilTime>,
}

impl Clock {
    pub fn new(now: impl Fn() -> i64 + 'static, civil: impl Fn(i64) -> CivilTime + 'static) -> Self {
        Self { now: Rc::new(now), civil: Rc::new(civil) }
    }

    /// Unix seconds, UTC.
    pub fn now(&self) -> i64 {
        (self.now)()
    }

    /// The civil time of that instant in the user's local zone.
    pub fn civil(&self, unix_seconds: i64) -> CivilTime {
        (self.civil)(unix_seconds)
    }
}

/// What the frame gives a window's contributions of one point back: read-only and cheap to clone; the
/// registry keeps its contributions as one of these.
#[derive(Clone)]
pub struct Contributions(Rc<Vec<(PointId, Box<dyn Any>)>>);

impl Contributions {
    /// From what `Start::into_contributions` gave.
    pub fn new(given: Vec<(PointId, Box<dyn Any>)>) -> Self {
        Self(Rc::new(given))
    }

    /// The contributions given to `P`, in component-id order; empty when nothing was given.
    pub fn of<P: Point>(&self) -> &[P::Contribution] {
        let Some((_, list)) = self.0.iter().find(|(id, _)| *id == P::ID) else { return &[] };
        list.downcast_ref::<Vec<P::Contribution>>().expect("a point's list holds its own contribution type")
    }

    /// Whether both values read the same storage (one allocation, no copy).
    pub fn shares_storage_with(&self, other: &Contributions) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// The frame's per-window ports, handed to every maker, to `FileOpener::open` and to `TitleBarElement`: a later
/// port is a new field, not a new signature. Only the frame makes one.
#[derive(Clone)]
pub struct Ports {
    pub terminals: crate::Terminals,
    pub open_file: OpenFile,
    pub notices: PostNotice,
    pub folder_gone: FolderGone,
    pub contributions: Contributions,
    pub clock: Clock,
    /// The files that have a tab in this window, as their tabs spell them. Only the frame writes it, and notifies when
    /// the set differs: a part observes it.
    pub open_files: Entity<HashSet<PathBuf>>,
    pub launch: Arc<dyn LaunchFacts>,
}

/// What the frame does for a `Placement`: one implementation per window and kind, made by the frame.
pub trait PlacementHost {
    fn add(&self, item: Box<dyn WorkItem>, mode: AddMode, cx: &mut App) -> Result<ItemKey, NoRoom>;
    fn show(&self, key: ItemKey, focus: bool, cx: &mut App);
    fn keep(&self, key: ItemKey, cx: &mut App);
    fn close(&self, key: ItemKey, cx: &mut App);
    fn exists(&self, key: ItemKey, cx: &App) -> bool;
}

/// What a file opener gets to put its item into the work area: the window's panels of one kind.
#[derive(Clone)]
pub struct Placement(Rc<dyn PlacementHost>);

impl fmt::Debug for Placement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Placement")
    }
}

impl Placement {
    /// Only the frame makes one.
    pub fn new(host: Rc<dyn PlacementHost>) -> Self {
        Self(host)
    }

    /// Puts `item` into a panel of this Placement's kind: `mode.preview` makes it the panel's
    /// preview tab (replacing the old one, which closes, unless it holds unsaved text or its file was deleted: then it
    /// stays as an ordinary tab), `mode.focus` moves the focus to it. `NoRoom` changes nothing. A `Placement` whose
    /// folder the window has left drops the item and answers a key of no tab.
    pub fn add(&self, item: Box<dyn WorkItem>, mode: AddMode, cx: &mut App) -> Result<ItemKey, NoRoom> {
        self.0.add(item, mode, cx)
    }

    /// Makes the item's tab active (its panel shown); `focus` moves the focus into it. A key that is gone: nothing.
    pub fn show(&self, key: ItemKey, focus: bool, cx: &mut App) {
        self.0.show(key, focus, cx);
    }

    /// Makes a preview tab an ordinary tab. A key that is gone: nothing.
    pub fn keep(&self, key: ItemKey, cx: &mut App) {
        self.0.keep(key, cx);
    }

    /// The part takes its own tab back: closed without a question. The focus moves only when the tab's view holds it, to
    /// where it was before; the tab shown before comes back. A key that is gone: nothing.
    pub fn close(&self, key: ItemKey, cx: &mut App) {
        self.0.close(key, cx);
    }

    /// Whether the item's tab is still there.
    pub fn exists(&self, key: ItemKey, cx: &App) -> bool {
        self.0.exists(key, cx)
    }
}

/// How an item is added through a `Placement`. With neither `preview` nor `focus` its tab comes behind the one on
/// screen, if the panel is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AddMode {
    pub pinned: bool,
    pub preview: bool,
    pub focus: bool,
}

/// An item added through a `Placement`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemKey(pub u64);

/// A `Placement` found no room for a new panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoRoom;
