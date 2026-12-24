//! The contract a component implements and the frame hosts.
#![allow(clippy::result_large_err, reason = "a `Notice` is the error of a rare failure path")]

pub mod probe;

mod launch;
mod notice;
pub mod renames;
mod ports;
mod terminals;
mod work_item;

pub use launch::{CannotRun, LaunchCheck, LaunchFacts, RuntimeFault, RuntimeProblem, Start};
pub use notice::{Notice, NoticeAction, NoticeKey, NoticeRun, PostNotice, Tone};
pub use ports::{
    AddMode, CivilTime, Clock, Contributions, ItemKey, NoRoom, Placement, PlacementHost, Ports, Weekday,
};

pub use terminals::*;
pub use work_item::WorkItem;

use std::any::Any;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::component::IconName;
pub use gpui_kit::App;
pub use gpui_kit::assets::IconName as Lucide;
use gpui_kit::Task;

/// The contract's version; raised only by a change an existing component must react to.
pub const VERSION: u32 = 6;

/// Where a point lives: the host (`"frame"` or a component's id) and a kebab-case name, unique per host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PointId {
    pub host: &'static str,
    pub name: &'static str,
}

/// An extension point: the typed value a contributor gives.
pub trait Point: 'static {
    const ID: PointId;
    type Contribution: 'static;
}

/// A contribution a component declares in its descriptor; `what` is the list's words.
#[derive(Clone, Copy, Debug)]
pub struct Contributes {
    pub point: PointId,
    pub what: &'static str,
}

/// The descriptor of a component, a `const` its crate publishes (`COMPONENT`).
#[derive(Clone)]
pub struct Component {
    pub id: &'static str,
    pub name: &'static str,
    pub icon: IconName,
    /// The `VERSION` the component was written for.
    pub written_for: u32,
    pub can_run: Option<LaunchCheck>,
    /// The version of what the component keeps alive across an update; `None` = nothing.
    pub keeps: Option<u32>,
    pub requires: &'static [&'static str],
    pub replaces: Option<&'static str>,
    pub contributes: &'static [Contributes],
    pub start: fn(&mut Start),
}

/// What is wrong with a composition list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Two components have this id.
    DuplicateId(&'static str),
    /// `component` requires `required`, which no component of the list has.
    UnknownRequired { component: &'static str, required: &'static str },
}

/// The composition check: a duplicate id or an unknown required id is a fault. A `const fn`, so the product's list is
/// asserted at build time.
pub const fn check_composition(components: &[Component]) -> Result<(), Fault> {
    let mut at = 0;
    while at < components.len() {
        let id = components[at].id;
        let mut other = at + 1;
        while other < components.len() {
            if same(id, components[other].id) {
                return Err(Fault::DuplicateId(id));
            }
            other += 1;
        }
        let required = components[at].requires;
        let mut r = 0;
        while r < required.len() {
            if !has_id(components, required[r]) {
                return Err(Fault::UnknownRequired { component: id, required: required[r] });
            }
            r += 1;
        }
        at += 1;
    }
    Ok(())
}

const fn has_id(components: &[Component], id: &str) -> bool {
    let mut at = 0;
    while at < components.len() {
        if same(components[at].id, id) {
            return true;
        }
        at += 1;
    }
    false
}

/// `==` on strings is not `const`.
const fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut at = 0;
    while at < a.len() {
        if a[at] != b[at] {
            return false;
        }
        at += 1;
    }
    true
}

/// A 1-based position in a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextPosition {
    pub line: u32,
    pub column: u32,
}

/// How a file request wants its file opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opening {
    Preview,
    Keep,
    Reveal,
}

/// A request to show a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRequest {
    pub path: PathBuf,
    pub at: Option<TextPosition>,
    pub opening: Opening,
}

/// Where the frame sent a file request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Routed {
    Editor,
    Tree,
    Nowhere,
}

/// What a part calls to show a file: it routes and returns where the request went; it never blocks.
pub type OpenFile = Rc<dyn Fn(FileRequest, &mut App) -> Routed>;

/// What the tab of an item shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabLook {
    pub lead: Option<TabLead>,
    pub icon_only: Option<Lucide>,
    pub label: String,
    pub description: Option<String>,
    pub mark: Option<TabMark>,
    /// The tooltip's first line and its optional second line.
    pub tooltip: (String, Option<String>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TabLead {
    Dot(DotLook),
    Icon(Lucide),
    /// The icon in the warning colour: something in the tab waits for the user.
    Waiting(Lucide),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DotLook {
    Accent,
    Warning,
    Ring,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabMark {
    Unsaved,
    ReadOnly,
    Deleted,
    /// The item asks the user something: its tab is no open file and does not come back with the layout.
    Question,
}

/// An item with changes not yet saved: the one query of the closing paths.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsaved {
    pub name: String,
    pub path: PathBuf,
    pub deleted: bool,
    /// Whether `WorkItem::save` can keep them. If not, the closing paths offer only to lose them or to stay.
    pub can_save: bool,
}

/// What `WorkItem::save` ended with; `Refused` stops the close or restart that asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Saved {
    Done,
    Refused,
}

/// Whether a panel action can run now and, when not, why (the button's tooltip).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActionState {
    pub enabled: bool,
    pub reason: Option<&'static str>,
}

/// What a part calls when the open folder cannot be listed any more, deleted or renamed outside the program. The
/// frame makes one per window and hands it to the view it asks a point for; it does nothing once the window is gone.
#[derive(Clone)]
pub struct FolderGone(Rc<dyn Fn(&mut App)>);

impl FolderGone {
    pub fn new(report: impl Fn(&mut App) + 'static) -> Self {
        Self(Rc::new(report))
    }

    pub fn report(&self, cx: &mut App) {
        (self.0)(cx);
    }
}

/// The question a panel action asks first: the title, the detail and the label of the button that goes on.
/// `{label}` is the one placeholder: the frame writes the item's title there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Confirm {
    pub title: &'static str,
    pub detail: &'static str,
    pub accept: &'static str,
}

/// An action of a kind's panel strip, such as "Restart Terminal"; the frame lists it and, when `confirm` is
/// set, asks first. The question is asked only of an item whose `busy_probe` is `Some`; a kind whose action must ask
/// gives its items a probe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PanelAction {
    pub id: &'static str,
    pub label: &'static str,
    pub confirm: Option<Confirm>,
    pub icon: gpui_kit::assets::IconName,
}

/// What a component keeps per window (its shells' owner, its counters): one value per type, made with `Default` at the
/// first `get`, shared by every call of the same window and by no other window. The frame makes one per window.
#[derive(Clone)]
pub struct WindowParts(Rc<RefCell<Vec<Rc<dyn Any>>>>);

impl WindowParts {
    pub fn new() -> Self {
        Self(Rc::new(RefCell::new(Vec::new())))
    }

    /// The window's value of type `T`; `T` mutates itself with `Cell` / `RefCell`.
    pub fn get<T: Default + 'static>(&self) -> Rc<T> {
        let mut kept = self.0.borrow_mut();
        if let Some(found) = kept.iter().find_map(|state| state.clone().downcast::<T>().ok()) {
            return found;
        }
        let made = Rc::new(T::default());
        kept.push(made.clone());
        made
    }
}

impl Default for WindowParts {
    fn default() -> Self {
        Self::new()
    }
}

/// What an item calls when it ended by itself (its shell exited): the frame closes its tab. The frame makes one
/// per item and gives it to `ItemKind::open`; it does nothing once the item is closed or the window is gone.
#[derive(Clone)]
pub struct ItemEnded(Rc<dyn Fn(&mut App)>);

impl ItemEnded {
    pub fn new(ended: impl Fn(&mut App) + 'static) -> Self {
        Self(Rc::new(ended))
    }

    pub fn report(&self, cx: &mut App) {
        (self.0)(cx);
    }
}

/// What a restart of the window needs to know and show: the folder the new window opens (none when it is gone), what
/// closing the items would end, one row per item that holds a program, in the frame's order, and the items
/// with unsaved changes, in the same order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RestartFacts {
    pub folder: Option<PathBuf>,
    pub rows: Vec<points::ImpactRow>,
    pub unsaved: Vec<Unsaved>,
}

type FactsFn = Rc<dyn Fn(&mut App) -> Task<RestartFacts>>;
type FolderFn = Rc<dyn Fn(&App) -> Option<PathBuf>>;
type SaveAllFn = Rc<dyn Fn(&mut App) -> Task<Saved>>;

/// The port "restart this window": the frame makes one per window and hands it to the
/// title-bar element it asks a point for. The launch of the new window stays with the part that restarts (Updates).
#[derive(Clone)]
pub struct WindowRestart {
    facts: FactsFn,
    folder: FolderFn,
    save_all: SaveAllFn,
    close: Rc<dyn Fn(&mut App)>,
}

impl WindowRestart {
    pub fn new(
        facts: impl Fn(&mut App) -> Task<RestartFacts> + 'static,
        folder: impl Fn(&App) -> Option<PathBuf> + 'static,
        save_all: impl Fn(&mut App) -> Task<Saved> + 'static,
        close: impl Fn(&mut App) + 'static,
    ) -> Self {
        Self { facts: Rc::new(facts), folder: Rc::new(folder), save_all: Rc::new(save_all), close: Rc::new(close) }
    }

    /// What a restart would end and where the new window opens, asked off the UI thread: the answer arrives later.
    pub fn facts(&self, cx: &mut App) -> Task<RestartFacts> {
        (self.facts)(cx)
    }

    /// The folder the new window opens, read now and without I/O.
    pub fn folder(&self, cx: &App) -> Option<PathBuf> {
        (self.folder)(cx)
    }

    /// Saves every item with unsaved changes; `Refused` when one refused.
    pub fn save_all(&self, cx: &mut App) -> Task<Saved> {
        (self.save_all)(cx)
    }

    /// The new window is up: the frame closes this one as a close does (what the parts hold ends, with the 2 s bound),
    /// once; a second call does nothing.
    pub fn close_for_restart(&self, cx: &mut App) {
        (self.close)(cx);
    }
}

/// The frame's own points.
pub mod points {
    use gpui_kit::assets::IconName;
    use gpui_kit::{AnyView, App, FocusHandle};

    use super::{
        FileRequest, ItemEnded, Notice, PanelAction, Placement, Point, PointId, Ports, WindowParts, WindowRestart, WorkItem,
    };
    use std::path::Path;

    /// The side bar's view of the open folder; one place, the first contribution shows.
    pub struct SideView;

    /// What the `SideView` maker gives: the view and the handle the frame focuses to focus it.
    pub struct SideViewMade {
        pub view: AnyView,
        pub focus: FocusHandle,
    }

    impl Point for SideView {
        const ID: PointId = PointId { host: "frame", name: "side-view" };
        /// How to make the view for a folder, with the window's parts and ports.
        type Contribution = fn(&Path, &WindowParts, Ports, &mut App) -> SideViewMade;
    }

    /// A button at the right end of the side bar's header, 28 x 28 (one place: the first shows).
    /// Made with the side view of each folder, right after it.
    pub struct SideHeaderElement;

    impl Point for SideHeaderElement {
        const ID: PointId = PointId { host: "frame", name: "side-header-element" };
        type Contribution = fn(&WindowParts, &mut App) -> AnyView;
    }

    /// Shows a file a request names (one place: the first contribution acts, the others idle); the frame routes every
    /// `OpenFile` call here.
    pub struct FileOpener {
        pub kind: &'static str,
        pub open: fn(FileRequest, &WindowParts, Ports, Placement, &mut App),
    }

    impl Point for FileOpener {
        const ID: PointId = PointId { host: "frame", name: "file-opener" };
        type Contribution = FileOpener;
    }

    /// Reveals a path in the part's own view (the tree selects the row); nothing when the path is not its.
    pub struct RevealFile;

    impl Point for RevealFile {
        const ID: PointId = PointId { host: "frame", name: "reveal-file" };
        type Contribution = fn(&Path, &WindowParts, &mut App);
    }

    /// The phrase the no-folder sentence uses for this part.
    pub struct NoFolderPhrase;

    impl Point for NoFolderPhrase {
        const ID: PointId = PointId { host: "frame", name: "no-folder-phrase" };
        type Contribution = &'static str;
    }

    /// A kind's least panel size in logical pixels.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct PanelSize {
        pub w: f32,
        pub h: f32,
    }

    /// How a kind makes an item: in the folder, with the window's parts and ports and the handle the item calls when it
    /// ends.
    pub type OpenFn = fn(&Path, &WindowParts, Ports, ItemEnded, &mut App) -> Result<Box<dyn WorkItem>, Notice>;

    /// What the kept layout holds of one tab, for the item that comes back in its place.
    pub struct RestoreItem {
        pub label: String,
        /// The labels of the kept tabs brought back after this one: a name the item picks for itself leaves them free.
        pub later_labels: Vec<String>,
    }

    /// Makes the item of a kept tab, under the label it had: the folder, the window's parts and ports and the ended handle.
    pub type RestoreFn =
        fn(&RestoreItem, &Path, &WindowParts, Ports, ItemEnded, &mut App) -> Result<Box<dyn WorkItem>, Notice>;

    /// What the kind's icon does for a new item.
    #[derive(Clone, Copy)]
    pub enum NewItem {
        /// Makes an item in the folder.
        Open(OpenFn),
        /// Shows a hint instead (the Editor): the phrase when a side view is registered, and when not.
        Hint { with_side_view: &'static str, without: &'static str },
    }

    /// The side of the field where a kind's first panel opens.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Home {
        Below,
        Above,
        Beside,
    }

    /// A kind of work item; the kind strip lists the kinds in the order of the contributions (component-id order).
    /// `layout` still knows kinds only as opaque ids; the frame maps `id`.
    pub struct ItemKind {
        pub single_panel: bool,
        pub id: &'static str,
        pub name: &'static str,
        pub icon: IconName,
        pub least: PanelSize,
        /// Where its first panel opens.
        pub home: Home,
        /// What the kind's icon does for a new item; a notice tells why an `Open` could not start.
        pub new_item: NewItem,
        /// How the item of a kept tab is made, from the label the tab had; none: `new_item` makes it.
        pub restore: Option<RestoreFn>,
        pub panel_actions: &'static [PanelAction],
        /// The frame opens one item of the kind, in a panel of its own, when a folder opens (several kinds: one each, in
        /// the strip's order).
        pub opens_with_folder: bool,
    }

    impl Point for ItemKind {
        const ID: PointId = PointId { host: "frame", name: "item-kind" };
        type Contribution = ItemKind;
    }

    /// The one-place terminal contribution in a window.
    pub struct TerminalService;

    impl Point for TerminalService {
        const ID: PointId = PointId { host: "frame", name: "terminal-service" };
        type Contribution = crate::TerminalRoutes;
    }

    /// App-wide setup, run once per process by the frame's process init, in component-id order, before the first
    /// window: key bindings and actions in the component's own key contexts, nothing else.
    pub struct AppSetup;

    impl Point for AppSetup {
        const ID: PointId = PointId { host: "frame", name: "app-setup" };
        type Contribution = fn(&mut App);
    }

    /// What the part does each time the window opens a folder, the first and every later one; the parts of the folder
    /// before have ended. It must not delay the opening: no I/O on this thread.
    pub struct FolderOpened;

    impl Point for FolderOpened {
        const ID: PointId = PointId { host: "frame", name: "folder-opened" };
        type Contribution = std::rc::Rc<dyn Fn(&Path, &WindowParts, &Ports, &mut App)>;
    }

    /// What the part does when the window closes: it ends what it holds and waits at most the given time (the
    /// frame passes 2 s).
    pub struct WindowClose;

    impl Point for WindowClose {
        const ID: PointId = PointId { host: "frame", name: "window-close" };
        type Contribution = fn(std::time::Duration, &WindowParts, &mut App);
    }

    /// The window's own element at the title bar's right end, made per window; one place, every contribution
    /// shows, in component-id order. The frame hands it the window's parts, its ports and its restart port at creation.
    pub struct TitleBarElement;

    impl Point for TitleBarElement {
        const ID: PointId = PointId { host: "frame", name: "title-bar-element" };
        type Contribution = fn(&WindowParts, &Ports, WindowRestart, &mut App) -> AnyView;
    }

    /// What runs in an item that holds a program, asked off the UI thread (`WorkItem::busy_probe`): never `Idle` on a doubt.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Running {
        Idle,
        /// A program is in front; its name when the system gave one.
        Front(Option<String>),
        /// The shell is in front and a program runs behind it; its name when the system gave one.
        Background(Option<String>),
        Unknown,
    }

    /// The question "what runs?", detached from the item so that it can run on another thread.
    pub type BusyProbe = Box<dyn FnOnce() -> Running + Send>;

    /// One row of what a restart would end: an item's title and what runs in it.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ImpactRow {
        pub label: String,
        pub running: Running,
    }
}
