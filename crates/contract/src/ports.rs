//! The window's ports and the types they carry: files, the clock, the read half of the
//! contributions.

use std::any::Any;
use std::collections::HashSet;
use std::fmt;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{App, Entity};

use crate::settings::SettingsLevel;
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
    pub side_files: SideFiles,
    pub settings: OpenSettings,
}

type OpenAt = dyn Fn(&'static str, SettingsLevel, &mut App);

/// Opens the window's Settings at a page, for a part that led the user out of it and brings them back.
#[derive(Clone)]
pub struct OpenSettings(Rc<OpenAt>);

impl OpenSettings {
    /// Only the frame makes one.
    pub fn new(open: impl Fn(&'static str, SettingsLevel, &mut App) + 'static) -> Self {
        Self(Rc::new(open))
    }

    /// Deferred. `page` is the `SettingsPageKind::id`; `Project` holds while a project is open. Settings that is open
    /// already, or a page that is not there: nothing.
    pub fn open(&self, page: &'static str, level: SettingsLevel, cx: &mut App) {
        (self.0)(page, level, cx);
    }
}

/// What the user chose for a part's file of `.side` that was changed outside while the project was open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SideChoice {
    /// Write what the part holds over the file, now.
    Restore,
    /// The file shows at the next opening: write nothing until then.
    Leave,
    /// The file was answered about, here or in another window: a part that can apply it while the folder is open reads it
    /// now and calls `SideFiles::keeps` again; for any other `Leave`, or nothing before it, still holds.
    Read,
}

pub type SideChosen = Rc<dyn Fn(SideChoice, &mut App)>;

pub trait SideFilesHost {
    fn keeps(&self, concern: &'static str, chosen: SideChosen, cx: &mut App);
    fn arrived(&self, cx: &mut App);
    fn restored(&self, concern: &'static str, cx: &mut App);
    fn settled(&self, cx: &mut App);
}

/// A part's files in the open folder's `.side`, as the frame has to know of them: it asks the user and tells him.
#[derive(Clone)]
pub struct SideFiles(Rc<dyn SideFilesHost>);

impl SideFiles {
    /// Only the frame makes one.
    pub fn new(host: Rc<dyn SideFilesHost>) -> Self {
        Self(host)
    }

    /// The part holds the file `concern` of the open folder. `chosen` runs after an answer about that file; "Stay on
    /// Defaults" runs nothing, for the part's next change is written. `chosen` gets `Leave` at once when the
    /// project's settings are not in use: the part then applies nothing of the file and writes nothing.
    pub fn keeps(&self, concern: &'static str, chosen: impl Fn(SideChoice, &mut App) + 'static, cx: &mut App) {
        self.0.keeps(concern, Rc::new(chosen), cx);
    }

    /// A write or a read of the part answered that the file is not known: the frame asks.
    pub fn arrived(&self, cx: &mut App) {
        self.0.arrived(cx);
    }

    /// A write of the part made a deleted file again: the frame tells.
    pub fn restored(&self, concern: &'static str, cx: &mut App) {
        self.0.restored(concern, cx);
    }

    /// The part read or wrote its file while the folder is open: a page of Settings that tells of refused files looks
    /// again.
    pub fn settled(&self, cx: &mut App) {
        self.0.settled(cx);
    }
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
