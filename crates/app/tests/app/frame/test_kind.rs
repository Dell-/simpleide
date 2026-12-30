//! The test kind and the plain `Ports` that several tests share. A kind
//! "tkind" whose items answer `tab`, `unsaved`, `save` and `busy_probe` as the test says, and a test component with a
//! maker for every point that takes `Ports`, each posting a notice that names it. State is kept in thread-locals: each
//! test runs on its own thread.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::thread::ThreadId;

use contract::points::{
    BusyProbe, FileOpener, Home, ItemKind, NewItem, PanelSize, RestoreItem, Running, SideView, SideViewMade,
    TitleBarElement,
};
use contract::{
    SideChosen, SideFiles, SideFilesHost,
    ActionState, AddMode, Clock, Component, Contributions, FileRequest, FolderGone, ItemEnded, ItemKey, Notice, NoRoom,
    OpenFile, Opening, PanelAction, Placement, Ports, PostNotice, Routed, Saved, Start, TabLook, Tone, Unsaved,
    WindowParts, WindowRestart, WorkItem,
};
use gpui_kit::base::async_util::{Sender, unbounded};
use gpui_kit::component::IconName;
use gpui_kit::{
    AnyView, App, Context, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Task, TestSupportExt as _, Window, div,
};

use super::*;

/// What one test item answers; taken in order as the frame opens items of the kind.
#[derive(Clone)]
pub(crate) struct ItemPlan {
    pub name: String,
    pub running: Option<Running>,
    pub unsaved: Option<Unsaved>,
    pub save: Saved,
    /// The probe never returns (it sleeps far past `CLOSING_CHECK_LIMIT`).
    pub hang: bool,
    /// `save` answers only when the test calls `ItemState::finish_save`.
    pub held: bool,
    /// `is_kept` answers yes while there are unsaved changes.
    pub kept: bool,
}

impl ItemPlan {
    pub(crate) fn named(name: &str) -> Self {
        Self { name: name.into(), running: None, unsaved: None, save: Saved::Done, hang: false, held: false, kept: false }
    }

    pub(crate) fn running(mut self, running: Running) -> Self {
        self.running = Some(running);
        self
    }

    pub(crate) fn unsaved(mut self, save: Saved) -> Self {
        self.unsaved = Some(Unsaved { name: self.name.clone(), path: format!("/proj/{}", self.name).into(), deleted: false, can_save: true });
        self.save = save;
        self
    }

    pub(crate) fn held(mut self) -> Self {
        self.held = true;
        self.unsaved(Saved::Done)
    }

    pub(crate) fn kept(mut self) -> Self {
        self.kept = true;
        self.unsaved(Saved::Done)
    }

    pub(crate) fn hanging(mut self) -> Self {
        self.running = Some(Running::Idle);
        self.hang = true;
        self
    }
}

/// What the test reads back from an item the frame opened.
pub(crate) struct ItemState {
    pub name: RefCell<String>,
    pub saves: Cell<u32>,
    /// What `unsaved` answers now; a save that ends `Done` clears it.
    pub unsaved: RefCell<Option<Unsaved>>,
    pub running: RefCell<Option<Running>>,
    held_save: RefCell<Option<Sender<Saved>>>,
    pub probe_threads: Arc<Mutex<Vec<ThreadId>>>,
    /// The ports the frame gave the kind's open function: the window's own.
    pub ports: Ports,
    /// How many times the frame called the item's `close`.
    pub closes: Cell<u32>,
    /// The handle the item's body tracks (what `WorkItem::focus_handle` answers).
    pub focus: FocusHandle,
}

impl ItemState {
    pub(crate) fn finish_save(&self, saved: Saved) {
        let held = self.held_save.borrow_mut().take().expect("a save is held");
        held.try_send(saved).unwrap();
    }
}

thread_local! {
    static PLACEMENTS: RefCell<Vec<Placement>> = const { RefCell::new(Vec::new()) };
    static ADDED: RefCell<Vec<Result<ItemKey, NoRoom>>> = const { RefCell::new(Vec::new()) };
    static FOCUS_ON_ADD: Cell<bool> = const { Cell::new(true) };
    static NEW_CALLS: Cell<u32> = const { Cell::new(0) };
    static RESTORED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static REFUSED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static PLANS: RefCell<VecDeque<ItemPlan>> = const { RefCell::new(VecDeque::new()) };
    static SIDE_PORTS: RefCell<Vec<Ports>> = const { RefCell::new(Vec::new()) };
    static SIDE_FOCUS: RefCell<Vec<FocusHandle>> = const { RefCell::new(Vec::new()) };
    static TITLE_PORTS: RefCell<Vec<Ports>> = const { RefCell::new(Vec::new()) };
    static ITEMS: RefCell<Vec<Rc<ItemState>>> = const { RefCell::new(Vec::new()) };
    static DRAWN: RefCell<Vec<(FocusHandle, bool)>> = const { RefCell::new(Vec::new()) };
}

/// The plans of the next items of the kind, in order; an item beyond them is a plain "item N" with no program.
pub(crate) fn plan_items(plans: Vec<ItemPlan>) {
    PLANS.with_borrow_mut(|queue| queue.extend(plans));
}

/// The ports the side-view maker and the title-bar element were called with, in call order. A maker that posts at once
/// would re-enter the window it is called under, so the makers keep their ports and the test posts afterwards.
pub(crate) fn side_view_ports() -> Vec<Ports> {
    SIDE_PORTS.with_borrow(|ports| ports.clone())
}

/// The focus handles the side-view maker returned, in call order.
pub(crate) fn side_view_focus() -> Vec<FocusHandle> {
    SIDE_FOCUS.with_borrow(|handles| handles.clone())
}

pub(crate) fn title_element_ports() -> Vec<Ports> {
    TITLE_PORTS.with_borrow(|ports| ports.clone())
}

/// The items opened so far, in order.
pub(crate) fn opened_items() -> Vec<Rc<ItemState>> {
    ITEMS.with_borrow(|items| items.clone())
}

/// Whether the last drawing of the body with this handle had the focus.
pub(crate) fn drawn_with_focus(handle: &FocusHandle) -> Option<bool> {
    DRAWN.with_borrow(|drawn| drawn.iter().rev().find(|(of, _)| of == handle).map(|(_, focused)| *focused))
}

struct Body {
    focus: FocusHandle,
}

impl Render for Body {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        DRAWN.with_borrow_mut(|drawn| drawn.push((self.focus.clone(), self.focus.is_focused(window))));
        div().id("tkind-body").track_focus(&self.focus).size_full().child("a test item").test_support()
    }
}

struct TestItem {
    plan: ItemPlan,
    state: Rc<ItemState>,
    ports: Ports,
    body: AnyView,
    focus: FocusHandle,
}

impl WorkItem for TestItem {
    fn title(&self) -> String {
        self.state.name.borrow().clone()
    }

    fn view(&self) -> AnyView {
        self.body.clone()
    }

    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }

    fn tab(&self, _: &App) -> TabLook {
        let label = self.state.name.borrow().clone();
        TabLook { lead: None, icon_only: None, tooltip: (label.clone(), None), label, description: None, mark: None }
    }

    fn unsaved(&self, _: &App) -> Option<Unsaved> {
        self.state.unsaved.borrow().clone()
    }

    fn is_kept(&self, _: &App) -> bool {
        self.plan.kept && self.state.unsaved.borrow().is_some()
    }

    fn save(&mut self, cx: &mut App) -> Task<Saved> {
        self.state.saves.set(self.state.saves.get() + 1);
        let (state, ports) = (self.state.clone(), self.ports.clone());
        let ends = move |saved: Saved, cx: &mut App| {
            if saved == Saved::Refused {
                let name = state.name.borrow().clone();
                ports.notices.post(plain_notice(&format!("Cannot save {name}")), cx);
            } else {
                state.unsaved.replace(None);
            }
            saved
        };
        if !self.plan.held {
            return Task::ready(ends(self.plan.save, cx));
        }
        let (send, answer) = unbounded();
        self.state.held_save.replace(Some(send));
        cx.spawn(async move |cx| {
            let saved = answer.recv().await.unwrap_or(Saved::Refused);
            cx.update(|cx| ends(saved, cx))
        })
    }

    fn close(&mut self, _: &mut App) {
        self.state.closes.set(self.state.closes.get() + 1);
    }

    fn action_state(&self, _: &'static str, _: &App) -> ActionState {
        ActionState { enabled: true, reason: None }
    }

    fn busy_probe(&self, _: &App) -> Option<BusyProbe> {
        let running = self.state.running.borrow().clone()?;
        let threads = self.state.probe_threads.clone();
        let hang = self.plan.hang;
        Some(Box::new(move || {
            threads.lock().unwrap().push(std::thread::current().id());
            if hang {
                std::thread::sleep(Duration::from_secs(20));
            }
            running
        }))
    }
}

pub(crate) fn plain_notice(title: &str) -> Notice {
    Notice { title: title.into(), detail: String::new(), path: None, detail_path: None, tone: Tone::Error, actions: Vec::new() }
}

fn open_item(
    _: &Path,
    _: &WindowParts,
    ports: Ports,
    _: ItemEnded,
    cx: &mut App,
) -> Result<Box<dyn WorkItem>, Notice> {
    NEW_CALLS.set(NEW_CALLS.get() + 1);
    let number = ITEMS.with_borrow(|items| items.len()) + 1;
    let plan = PLANS.with_borrow_mut(|queue| queue.pop_front()).unwrap_or_else(|| ItemPlan::named(&format!("item {number}")));
    Ok(make_item(plan, ports, cx))
}

fn restore_item(
    item: &RestoreItem,
    _: &Path,
    _: &WindowParts,
    ports: Ports,
    _: ItemEnded,
    cx: &mut App,
) -> Result<Box<dyn WorkItem>, Notice> {
    RESTORED.with_borrow_mut(|labels| labels.push(item.label.clone()));
    if REFUSED.with_borrow(|labels| labels.contains(&item.label)) {
        return Err(plain_notice("Cannot bring back"));
    }
    Ok(make_item(ItemPlan::named(&item.label), ports, cx))
}

/// The labels `restore` of `rkind` was called with since the last call of this, in call order.
pub(crate) fn take_restored() -> Vec<String> {
    RESTORED.take()
}

pub(crate) fn new_item_calls() -> u32 {
    NEW_CALLS.get()
}

/// Puts a mark of the test's own among the labels `take_restored` answers, to order a call against `restore`.
pub(crate) fn note_restored(mark: &str) {
    RESTORED.with_borrow_mut(|labels| labels.push(mark.to_string()));
}

/// An item of the test kind made by the test itself, for a `Placement`.
pub(crate) fn plain_item(name: &str, ports: Ports, cx: &mut App) -> Box<dyn WorkItem> {
    make_item(ItemPlan::named(name), ports, cx)
}

/// `restore` of `rkind` answers an error for these labels, until the next call.
pub(crate) fn refuse_restore(labels: &[&str]) {
    REFUSED.set(labels.iter().map(|label| label.to_string()).collect());
}

fn make_item(plan: ItemPlan, ports: Ports, cx: &mut App) -> Box<dyn WorkItem> {
    // A maker that posts through its own `Ports` shows where the notice lands.
    let focus = cx.focus_handle();
    let state = Rc::new(ItemState {
        name: RefCell::new(plan.name.clone()),
        saves: Cell::new(0),
        unsaved: RefCell::new(plan.unsaved.clone()),
        running: RefCell::new(plan.running.clone()),
        held_save: RefCell::new(None),
        probe_threads: Arc::new(Mutex::new(Vec::new())),
        ports: ports.clone(),
        closes: Cell::new(0),
        focus: focus.clone(),
    });
    ITEMS.with_borrow_mut(|items| items.push(state.clone()));
    let body = cx.new(|_| Body { focus: focus.clone() }).into();
    Box::new(TestItem { plan, state, ports, body, focus })
}

fn side(_: &Path, _: &WindowParts, ports: Ports, cx: &mut App) -> SideViewMade {
    SIDE_PORTS.with_borrow_mut(|kept| kept.push(ports));
    let focus = cx.focus_handle();
    SIDE_FOCUS.with_borrow_mut(|kept| kept.push(focus.clone()));
    let view = cx.new(|_| Body { focus: focus.clone() }).into();
    SideViewMade { view, focus }
}

fn file_open(request: FileRequest, _: &WindowParts, ports: Ports, _: Placement, cx: &mut App) {
    ports.notices.post(plain_notice(&format!("open {}", request.path.display())), cx);
}

/// The file opener of the Editor-like test kind: makes an item named by the file and puts it through its
/// `Placement` (preview for `Opening::Preview`, focus as `set_focus_on_add` says); a refusal posts the opener's own toast.
pub(crate) fn placing_open(request: FileRequest, _: &WindowParts, ports: Ports, placement: Placement, cx: &mut App) {
    PLACEMENTS.with_borrow_mut(|kept| kept.push(placement.clone()));
    let name = request.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let item = make_item(ItemPlan::named(&name), ports.clone(), cx);
    let mode = AddMode { pinned: false, preview: request.opening == Opening::Preview, focus: FOCUS_ON_ADD.get() };
    let added = placement.add(item, mode, cx);
    if added.is_err() {
        ports.notices.post(plain_notice(&format!("Cannot open {}: not enough room.", request.path.display())), cx);
    }
    ADDED.with_borrow_mut(|kept| kept.push(added));
}

/// What the next `placing_open` asks of the focus (`AddMode::focus`); the default is true.
pub(crate) fn set_focus_on_add(focus: bool) {
    FOCUS_ON_ADD.set(focus);
}

/// What `Placement::add` answered for each file the test opener placed, in order.
pub(crate) fn added() -> Vec<Result<ItemKey, NoRoom>> {
    ADDED.with_borrow(|kept| kept.clone())
}

/// The key of the n-th placed file (0-based); panics with the refusal when `add` answered `NoRoom`.
pub(crate) fn key(n: usize) -> ItemKey {
    added().get(n).copied().unwrap_or_else(|| panic!("file {n} was never placed")).unwrap_or_else(|_| panic!("file {n}: add answered NoRoom"))
}

/// The `Placement` the opener was given (the first call's).
pub(crate) fn placement() -> Placement {
    PLACEMENTS.with_borrow(|kept| kept.first().cloned()).expect("the opener ran")
}

fn title_element(_: &WindowParts, ports: &Ports, _: WindowRestart, cx: &mut App) -> AnyView {
    TITLE_PORTS.with_borrow_mut(|kept| kept.push(ports.clone()));
    cx.new(|cx| Body { focus: cx.focus_handle() }).into()
}

pub(crate) const fn part(id: &'static str, start: fn(&mut Start)) -> Component {
    Component {
        id,
        name: id,
        icon: IconName::FolderOpen,
        written_for: contract::VERSION,
        can_run: None,
        keeps: None,
        requires: &[],
        replaces: None,
        contributes: &[],
        start,
    }
}

pub(crate) fn kind(id: &'static str) -> ItemKind {
    ItemKind {
        single_panel: false,
        id,
        name: "Test kind",
        icon: gpui_kit::assets::IconName::File,
        least: PanelSize { w: 200., h: 120. },
        opens_with_folder: false,
        home: Home::Below,
        new_item: NewItem::Open(open_item),
        restore: None,
        panel_actions: &[],
    }
}

/// The test kind alone: `click("kind-tkind")` adds an item.
pub(crate) const TKIND: Component = part("tkind", |start| start.contribute::<ItemKind>(kind("tkind")));
/// A second kind, so that a second panel exists (which a test can hide): after `tkind` in the strip.
pub(crate) const UKIND: Component = part("ukind", |start| start.contribute::<ItemKind>(kind("ukind")));
pub(crate) const TWO_TEST_KINDS: &[Component] = &[TKIND, UKIND];
pub(crate) const TKIND_ALONE: &[Component] = &[TKIND];
pub(crate) const RKIND: Component =
    part("rkind", |start| start.contribute::<ItemKind>(ItemKind { restore: Some(restore_item), ..kind("rkind") }));
/// A maker for every point that takes `Ports`: the side view, the file opener and the title-bar element, besides the kind.
pub(crate) const MAKERS: Component = part("tmakers", |start| {
    start.contribute::<ItemKind>(kind("tkind"));
    start.contribute::<SideView>(side);
    start.contribute::<FileOpener>(FileOpener { kind: "tkind", open: file_open });
    start.contribute::<TitleBarElement>(title_element);
});
pub(crate) const MAKERS_ALONE: &[Component] = &[MAKERS];

const FILE_ACTION: PanelAction = PanelAction {
    id: "act",
    label: "Act",
    confirm: None,
    icon: gpui_kit::assets::IconName::File,
};

/// The phrase of the hint with a side view, as the test kind gives it.
pub(crate) const HINT_WITH_TREE: &str = "No file is open. Click a file in the tree to open it here.";
/// The phrase of the hint without one.
pub(crate) const HINT_WITHOUT_TREE: &str = "No file is open. Files open here when another part opens one.";

/// A file kind like the Editor: named "Editor", key "editor", home Above, least 220 x 140, its icon shows a
/// hint; its opener places an item named by the file. One panel action, so the strip's action slot is there.
pub(crate) const EDITOR: Component = part("editor-test", |start| {
    start.contribute::<ItemKind>(ItemKind {
        single_panel: false,
        id: "editor",
        name: "Editor",
        icon: gpui_kit::assets::IconName::File,
        least: PanelSize { w: 220., h: 140. },
        opens_with_folder: false,
        home: Home::Above,
        new_item: NewItem::Hint { with_side_view: HINT_WITH_TREE, without: HINT_WITHOUT_TREE },
        restore: None,
        panel_actions: &[FILE_ACTION],
    });
    start.contribute::<FileOpener>(FileOpener { kind: "editor", open: placing_open });
});
fn reveal(_: &Path, _: &WindowParts, _: &mut App) {}

/// A side view (a tree stand-in): its focus handle is `side_view_focus()`; it also reveals files (`RevealFile`), as the
/// real tree does, so the router answers `Tree` for a path inside the folder.
pub(crate) const TREE: Component = part("tree-test", |start| {
    start.contribute::<SideView>(side);
    start.contribute::<contract::points::RevealFile>(reveal);
});
pub(crate) const EDITOR_TERMINAL_TREE: &[Component] = &[terminal_component::COMPONENT, EDITOR, TREE];
pub(crate) const EDITOR_TERMINAL: &[Component] = &[terminal_component::COMPONENT, EDITOR];
pub(crate) const EDITOR_TREE: &[Component] = &[EDITOR, TREE];
pub(crate) const EDITOR_ONLY: &[Component] = &[EDITOR];
pub(crate) const TERMINAL_TREE: &[Component] = &[terminal_component::COMPONENT, TREE];

struct NoSideFiles;

impl SideFilesHost for NoSideFiles {
    fn keeps(&self, _: &'static str, _: SideChosen, _: &mut gpui_kit::App) {}
    fn arrived(&self, _: &mut gpui_kit::App) {}
    fn restored(&self, _: &'static str, _: &mut gpui_kit::App) {}
    fn settled(&self, _: &mut gpui_kit::App) {}
}

/// A `Ports` that belongs to no window, for a test that calls a maker by hand; posted notices are dropped.
pub(crate) fn bare_ports(cx: &mut gpui_kit::App) -> Ports {
    let open_file: OpenFile = Rc::new(|_, _| Routed::Nowhere);
    let notices = PostNotice::new(|_, _| contract::NoticeKey(0), |_, _| {});
    let clock = Clock::new(
        || 0,
        |_| contract::CivilTime { year: 1970, month: 1, day: 1, weekday: contract::Weekday::Thursday, hour: 0, minute: 0 },
    );
    Ports { terminals: contract::Terminals::default(), open_file, notices, folder_gone: FolderGone::new(|_| {}), contributions: Contributions::new(Vec::new()), clock, open_files: cx.new(|_| Default::default()), launch: Arc::new(crate::frame::test_facts(&[])), side_files: SideFiles::new(Rc::new(NoSideFiles)), settings: contract::OpenSettings::new(|_, _, _| {}) }
}

impl Fixture {
    /// Asks the window's file router for `path` (what a part's `open_file` port does) and answers where it went.
    pub(crate) fn open_file(&self, path: &str, opening: Opening, cx: &mut TestAppContext) -> Routed {
        let ports = self.ports(cx);
        let routed = cx.update(|cx| (ports.open_file)(FileRequest { path: path.into(), at: None, opening }, cx));
        cx.run_until_parked();
        self.frame(cx);
        routed
    }

    /// The window's own ports.
    pub(crate) fn ports(&self, cx: &mut TestAppContext) -> Ports {
        cx.update(|cx| self.app.read(cx).ports())
    }

    /// The window's restart port.
    pub(crate) fn window_restart(&self, cx: &mut TestAppContext) -> WindowRestart {
        cx.update(|cx| self.app.update(cx, |window, cx| window.restart_port(cx)))
    }

    /// The titles of the notices shown, oldest first.
    pub(crate) fn shown_notices(&self, cx: &mut TestAppContext) -> Vec<::frame::test_support::ShownNotice> {
        cx.update(|cx| self.app.read(cx).shown_notices())
    }

    /// Adds `count` items of the test kind (the window has a folder).
    pub(crate) fn add_items(&self, count: usize, cx: &mut TestAppContext) {
        self.add_items_of("tkind", count, cx);
    }

    pub(crate) fn add_items_of(&self, kind: &str, count: usize, cx: &mut TestAppContext) {
        for _ in 0..count {
            // The kind icon only makes the first item (the panel is then Focused, and the icon hides it): later items
            // come from the panel's own "+" button.
            let new = SharedString::from(format!("new-{kind}"));
            let id = if self.shows(new.clone(), cx) { new } else { format!("kind-{kind}").into() };
            self.click(id, cx);
            self.frame(cx);
        }
    }
}
