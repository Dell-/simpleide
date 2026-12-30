//! What the close-question tests share: a scripted kind whose items answer the busy probe as the test says (per
//! call, or never), the windows that hold them, and the readers of the two questions. The fakes keep their state in
//! thread-locals: each test runs on its own thread. Nothing here sleeps on the wall clock except the bounded waits.

use std::cell::RefCell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use contract::points::{BusyProbe, ItemKind, PanelSize, Running};
use contract::{Component, ItemEnded, Notice, Start, WindowParts, WorkItem};
use gpui_kit::component::IconName;
use gpui_kit::{
    Decorations, Tiling, AnyView, App, Context, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _,
    TestSupportExt as _, Window, div,
};

use crate::temp_home::temp_home_env;
use super::*;

/// What an item's probe does when it is asked.
#[derive(Clone)]
pub(crate) enum Answer {
    Is(Running),
    /// Blocks until the test calls `release` (bounded at 5 s of wall time, then answers `Idle`).
    Hang,
}

/// One scripted item: what its probe answers, how often it was asked, and what the frame did to it.
pub(crate) struct Script {
    pub(crate) number: usize,
    answer: Mutex<Answer>,
    has_probe: Mutex<bool>,
    pub(crate) calls: AtomicUsize,
    gate: (Mutex<bool>, Condvar),
    pub(crate) closed: Mutex<bool>,
}

impl Script {
    pub(crate) fn answer(&self, running: Running) {
        *self.answer.lock().unwrap() = Answer::Is(running);
    }

    pub(crate) fn hang(&self) {
        *self.answer.lock().unwrap() = Answer::Hang;
    }

    pub(crate) fn release(&self) {
        *self.gate.0.lock().unwrap() = true;
        self.gate.1.notify_all();
    }

    pub(crate) fn no_probe(&self) {
        *self.has_probe.lock().unwrap() = false;
    }

    pub(crate) fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    pub(crate) fn was_closed(&self) -> bool {
        *self.closed.lock().unwrap()
    }

    /// The item ends by itself: `ItemEnded::report`.
    pub(crate) fn end_by_itself(&self, cx: &mut TestAppContext) {
        let ended = ENDED.with_borrow(|all| all.iter().find(|(n, _)| *n == self.number).map(|(_, e)| e.clone()).expect("the item was opened"));
        cx.update(|cx| ended.report(cx));
        cx.run_until_parked();
    }
}

thread_local! {
    static ENDED: RefCell<Vec<(usize, ItemEnded)>> = const { RefCell::new(Vec::new()) };
    static FOCUS: RefCell<Vec<(usize, FocusHandle)>> = const { RefCell::new(Vec::new()) };
    static SCRIPTS: RefCell<Vec<Arc<Script>>> = const { RefCell::new(Vec::new()) };
}

/// The scripted item of this number (the number in its tab's name "script N").
pub(crate) fn script(number: usize) -> Arc<Script> {
    SCRIPTS.with_borrow(|all| all.iter().find(|s| s.number == number).cloned().expect("that item was opened"))
}

struct Body {
    focus: FocusHandle,
}

impl Render for Body {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().id("script-body").track_focus(&self.focus).size_full().child("a scripted item").test_support()
    }
}

struct Item {
    script: Arc<Script>,
    body: AnyView,
    focus: FocusHandle,
}

impl WorkItem for Item {
    fn title(&self) -> String {
        format!("script {}", self.script.number)
    }

    fn view(&self) -> AnyView {
        self.body.clone()
    }

    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }

    fn busy_probe(&self, _: &App) -> Option<BusyProbe> {
        if !*self.script.has_probe.lock().unwrap() {
            return None;
        }
        let script = self.script.clone();
        Some(Box::new(move || {
            script.calls.fetch_add(1, Ordering::SeqCst);
            let answer = script.answer.lock().unwrap().clone();
            match answer {
                Answer::Is(running) => running,
                Answer::Hang => {
                    let (open, changed) = &script.gate;
                    let guard = open.lock().unwrap();
                    let _ = changed.wait_timeout_while(guard, Duration::from_secs(5), |open| !*open).unwrap();
                    Running::Idle
                }
            }
        }))
    }

    fn close(&mut self, _: &mut App) {
        *self.script.closed.lock().unwrap() = true;
    }
}

fn open_script(_: &Path, _: &WindowParts, _: contract::Ports, ended: ItemEnded, cx: &mut App) -> Result<Box<dyn WorkItem>, Notice> {
    let script = SCRIPTS.with_borrow_mut(|all| {
        let script = Arc::new(Script {
            number: all.len() + 1,
            answer: Mutex::new(Answer::Is(Running::Idle)),
            has_probe: Mutex::new(true),
            calls: AtomicUsize::new(0),
            gate: (Mutex::new(false), Condvar::new()),
            closed: Mutex::new(false),
        });
        all.push(script.clone());
        script
    });
    ENDED.with_borrow_mut(|all| all.push((script.number, ended)));
    let focus = cx.focus_handle();
    FOCUS.with_borrow_mut(|all| all.push((script.number, focus.clone())));
    let body = cx.new(|_| Body { focus: focus.clone() }).into();
    Ok(Box::new(Item { script, body, focus }))
}

const fn kind_part(id: &'static str, start: fn(&mut Start)) -> Component {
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

const SCRIPT: Component = kind_part("script", |start| start.contribute::<ItemKind>(kind("script")));
const BETA: Component = kind_part("beta", |start| start.contribute::<ItemKind>(kind("beta")));

fn kind(id: &'static str) -> ItemKind {
    ItemKind {
        single_panel: false,
        id,
        name: "Script",
        icon: gpui_kit::assets::IconName::FolderOpen,
        least: PanelSize { w: 200., h: 120. },
        home: contract::points::Home::Below,
        new_item: contract::points::NewItem::Open(open_script),
        restore: None,
        panel_actions: &[],
        opens_with_folder: true,
    }
}

/// One kind, "script": the first item opens with the folder, `new-script` adds more to its panel.
pub(crate) const SCRIPT_ONLY: &[Component] = &[SCRIPT];
/// The scripted kind and the File tree, which watches the folder (a gone folder is found by it) and gives the header's
/// Open Project button.
pub(crate) const SCRIPT_AND_TREE: &[Component] = &[SCRIPT, file_tree_component::COMPONENT];
/// Two kinds, so that a second panel exists, which a test can hide: "script" then "beta" (component-id order).
/// A named way to act on the fixture (a way to cancel a question).
pub(crate) type Way = (&'static str, fn(&Fixture, &mut TestAppContext));
pub(crate) const TWO_KINDS: &[Component] = &[BETA, SCRIPT];

/// A window of this size and kinds on a new folder; the first item of each kind is open.
pub(crate) fn open_scripts(
    cx: &mut TestAppContext,
    window_size: gpui_kit::Size<gpui_kit::Pixels>,
    components: &'static [Component],
) -> (tempfile::TempDir, PathBuf, Fixture) {
    let (guard, folder) = dir();
    let app = open_scripts_at(cx, window_size, components, &folder);
    (guard, folder, app)
}

/// The same on a folder the test made.
pub(crate) fn open_scripts_at(
    cx: &mut TestAppContext,
    window_size: gpui_kit::Size<gpui_kit::Pixels>,
    components: &'static [Component],
    folder: &Path,
) -> Fixture {
    cx.executor().allow_parking();
    let home_root = tempfile::tempdir().unwrap();
    let setup = no_updates().apply(cx);
    cx.update(|cx| {
        ::frame::test_support::init_with_probe(cx, None, components, &Choices::all_on(), crate::frame::test_facts(&[]));
        terminal_component::test_support::use_shell(cx, "/bin/sh");
        terminal_component::test_support::use_env(cx, &temp_home_env(home_root.path()));
    });
    let launched = Launched::default();
    let recorder = launched.clone();
    let start: StartInstance = Rc::new(move |folder| {
        recorder.borrow_mut().push(folder.to_path_buf());
        Ok(())
    });
    let arg = Some(folder.as_os_str().to_owned());
    let mut content = None;
    let window = cx.open_window(window_size, |window, cx| {
        let app = cx.new(|cx| {
            AppWindow::from_prepared_launch(arg, start, setup, ProjectsSetup::none(), window, cx)
        });
        content = Some(app.clone());
        Root::new(app, window, cx)
    });
    cx.run_until_parked();
    let fixture = Fixture { _home: home_root, window, app: content.unwrap(), launched };
    fixture.wait_for_shells(cx);
    fixture.frame(cx);
    fixture
}

/// 1280 x 800, one kind, `count` items in its panel.
pub(crate) fn open_items(count: usize, cx: &mut TestAppContext) -> (tempfile::TempDir, PathBuf, Fixture) {
    let (guard, folder, app) = open_scripts(cx, size(px(1280.), px(800.)), SCRIPT_ONLY);
    for _ in 1..count {
        app.click("new-script", cx);
    }
    (guard, folder, app)
}

pub(crate) fn busy(name: &str) -> Running {
    Running::Front(Some(name.to_string()))
}

pub(crate) fn background(name: &str) -> Running {
    Running::Background(Some(name.to_string()))
}

impl Fixture {
    /// The tab question's lines (title, row, detail, the two buttons) while it is open.
    pub(crate) fn tab_lines(&self, cx: &mut TestAppContext) -> Option<Vec<String>> {
        cx.update(|cx| self.app.read(cx).tab_question_lines(cx))
    }

    /// Whether the scripted item of this number holds the keyboard focus.
    pub(crate) fn item_has_focus(&self, number: usize, cx: &mut TestAppContext) -> bool {
        let focus = FOCUS.with_borrow(|all| all.iter().find(|(n, _)| *n == number).map(|(_, f)| f.clone()).expect("the item was opened"));
        cx.update_window(self.window.into(), |_, window, _| focus.is_focused(window)).unwrap()
    }

    /// The item asks for its own tab to be closed, from inside its view.
    pub(crate) fn item_asks_close(&self, number: usize, cx: &mut TestAppContext) {
        let focus = FOCUS.with_borrow(|all| all.iter().find(|(n, _)| *n == number).map(|(_, f)| f.clone()).expect("the item was opened"));
        cx.update_window(self.window.into(), |_, window, cx| focus.dispatch_action(&contract::CloseItem, window, cx)).unwrap();
        cx.run_until_parked();
    }

    /// The window question's lines while it is open.
    pub(crate) fn window_lines(&self, cx: &mut TestAppContext) -> Option<Vec<String>> {
        cx.update(|cx| self.app.read(cx).window_question_lines(cx))
    }

    pub(crate) fn tab_focus(&self, cx: &mut TestAppContext) -> Option<String> {
        cx.update_window(self.window.into(), |_, window, cx| self.app.read(cx).tab_question_focus(window, cx)).unwrap()
    }

    pub(crate) fn window_focus(&self, cx: &mut TestAppContext) -> Option<String> {
        cx.update_window(self.window.into(), |_, window, cx| self.app.read(cx).window_question_focus(window, cx)).unwrap()
    }

    /// How many elements of the window carry exactly this accessible label (a button's drawn word).
    pub(crate) fn drawn_labelled(&self, label: &str, cx: &mut TestAppContext) -> usize {
        use gpui_kit::test::TestQueryExt;
        cx.update_window(self.window.into(), |_, window, _| window.find_all_by_label(label).len()).unwrap()
    }

    /// Waits (bounded, wall time; the test clock does not move) until the tab's question is open.
    pub(crate) fn wait_tab_question(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.wait_until("the tab's question", cx, |this, cx| this.tab_lines(cx).is_some());
        self.tab_lines(cx).unwrap()
    }

    pub(crate) fn wait_window_question(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.wait_until("the window's question", cx, |this, cx| this.window_lines(cx).is_some());
        self.window_lines(cx).unwrap()
    }

    /// Moves the test clock by `by` and lets what it woke run, including answers that come from another thread.
    pub(crate) fn advance(&self, by: Duration, cx: &mut TestAppContext) {
        cx.executor().advance_clock(by);
        for _ in 0..20 {
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(5));
        }
        if self.alive(cx) {
            self.frame(cx);
        }
    }

    /// Waits (bounded, wall time) until the window is gone.
    pub(crate) fn wait_closed(&self, cx: &mut TestAppContext) {
        let started = Instant::now();
        while self.alive(cx) {
            assert!(started.elapsed() < Duration::from_secs(5), "the window is still there");
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Whether the window still exists.
    pub(crate) fn alive(&self, cx: &mut TestAppContext) -> bool {
        cx.update_window(self.window.into(), |_, _, _| ()).is_ok()
    }

    /// The window's close as the system sends it (the should-close hook); whether the hook let it close at once.
    pub(crate) fn system_close(&self, cx: &mut TestAppContext) -> bool {
        let mut window = VisualTestContext::from_window(self.window.into(), cx);
        let closed = window.simulate_close();
        window.run_until_parked();
        closed
    }

    /// The title bar's close button.
    pub(crate) fn title_bar_close(&self, cx: &mut TestAppContext) {
        // The test window is server-decorated, which draws no window controls: the platform changes to client-side.
        cx.simulate_window_decorations_change(self.window.into(), Decorations::Client { tiling: Tiling::default() });
        cx.update_window(self.window.into(), |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
            window.within("window-controls").click("close", cx)
        })
        .expect("the window stays after the platform changed its decorations");
        cx.run_until_parked();
    }

    /// The `Dialog`'s box as (left, top, width, height).
    pub(crate) fn dialog_rect(&self, cx: &mut TestAppContext) -> (f32, f32, f32, f32) {
        cx.update_window(self.window.into(), |_, window, _| {
            let b = window.within("dialog").find("surface").bounds();
            (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height))
        })
        .unwrap()
    }

    /// A click on the overlay: a window point left of the `Dialog`'s box, level with its top edge (the kit refuses a
    /// click offset outside an element, so the click is a plain window-level press and release).
    pub(crate) fn click_overlay(&self, cx: &mut TestAppContext) {
        let (left, top, _, _) = self.dialog_rect(cx);
        let at = point(px(left - 60.), px(top + 10.));
        let mut visual = VisualTestContext::from_window(self.window.into(), cx);
        visual.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
        visual.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
    }
}
