//! The work area hosts any kind and names none. A second, fake kind (a plain item) and fake contributions to the
//! frame's points stand in for components; Terminal is chosen by the list given to the window, never by features.
//! The fakes keep what the frame did to them in thread-locals: each test runs on its own thread.

use std::cell::RefCell;
use std::time::Duration;

use contract::points::{BusyProbe, Home, ItemKind, NewItem, PanelSize, Running, WindowClose};
use contract::{Component, ItemEnded, Notice, Ports, Start, WindowParts, WorkItem};
use gpui_kit::component::IconName;
use gpui_kit::{
    AnyView, App, Context, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _,
    TestSupportExt as _, Window, div,
};

use crate::temp_home::temp_home_env;
use super::restart_port::{begun, settle_with};
use super::test_kind::EDITOR;
use super::*;

/// Terminal alone, and File tree alone: the lists of the tests that need exactly one of the built-in parts.
const TERMINAL_ONLY: &[Component] = &[terminal_component::COMPONENT];
const TREE_ONLY: &[Component] = &[file_tree_component::COMPONENT];
/// The fake kind registers before Terminal (component-id order).
const SAMPLE_AND_TERMINAL: &[Component] = &[SAMPLE, terminal_component::COMPONENT];
const SAMPLE_ALONE: &[Component] = &[SAMPLE];
/// The restart popover is the Updates component's: the lists of its tests name it.
const UPDATES_ALONE: &[Component] = &[updates_component::COMPONENT];
const UPDATES_AND_SAMPLE: &[Component] = &[SAMPLE, updates_component::COMPONENT];
const UPDATES_SAMPLE_TERMINAL: &[Component] = &[
    SAMPLE,
    terminal_component::COMPONENT,
    terminal_host_component::COMPONENT,
    updates_component::COMPONENT,
];
const UPDATES_EDITOR_TERMINAL: &[Component] = &[
    EDITOR,
    terminal_component::COMPONENT,
    terminal_host_component::COMPONENT,
    updates_component::COMPONENT,
];

const fn part(id: &'static str, start: fn(&mut Start)) -> Component {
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

// --- the fake kind: a plain item that records what the frame does to it ---

#[derive(Default)]
struct SampleLog {
    /// The folders the frame asked the kind to open an item in, one per item, in order.
    opened_in: Vec<PathBuf>,
    /// The numbers of the items that were closed.
    closed: Vec<u32>,
    /// The focus handle of each item, by number - 1.
    focus: Vec<FocusHandle>,
    /// The ended-by-itself handle of each item, by number - 1.
    ended: Vec<ItemEnded>,
    /// What each item reports as running in it (`busy_probe`), by number - 1; an item beyond the list answers idle; `None` is an item that holds no program.
    busy: Vec<Option<Running>>,
}

thread_local! {
    static SAMPLE_LOG: RefCell<SampleLog> = RefCell::default();
    static CLOSE_BOUNDS: RefCell<Vec<Duration>> = const { RefCell::new(Vec::new()) };
}

struct SampleBody {
    focus: FocusHandle,
}

impl Render for SampleBody {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().id("sample-body").track_focus(&self.focus).size_full().child("a sample item").test_support()
    }
}

struct SampleItem {
    number: u32,
    body: AnyView,
    focus: FocusHandle,
    busy: Option<Running>,
}

impl WorkItem for SampleItem {
    fn title(&self) -> String {
        format!("sample {}", self.number)
    }

    fn view(&self) -> AnyView {
        self.body.clone()
    }

    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }

    fn busy_probe(&self, _: &App) -> Option<BusyProbe> {
        let running = self.busy.clone()?;
        Some(Box::new(move || running))
    }

    fn close(&mut self, _: &mut App) {
        SAMPLE_LOG.with_borrow_mut(|log| log.closed.push(self.number));
    }
}

fn open_sample(folder: &Path, _: &WindowParts, _: Ports, ended: ItemEnded, cx: &mut App) -> Result<Box<dyn WorkItem>, Notice> {
    let number = SAMPLE_LOG.with_borrow_mut(|log| {
        log.opened_in.push(folder.to_path_buf());
        log.opened_in.len() as u32
    });
    let focus = cx.focus_handle();
    SAMPLE_LOG.with_borrow_mut(|log| {
        log.focus.push(focus.clone());
        log.ended.push(ended);
    });
    let body = cx.new(|_| SampleBody { focus: focus.clone() }).into();
    let busy = SAMPLE_LOG.with_borrow(|log| log.busy.get(number as usize - 1).cloned().unwrap_or(Some(Running::Idle)));
    Ok(Box::new(SampleItem { number, body, focus, busy }))
}

const SAMPLE: Component = part("sample", |start| {
    start.contribute::<ItemKind>(ItemKind {
        single_panel: false,
        id: "sample",
        name: "Sample",
        icon: gpui_kit::assets::IconName::FolderOpen,
        least: PanelSize { w: 200., h: 120. },
        home: Home::Below,
        new_item: NewItem::Open(open_sample),
        restore: None,
        panel_actions: &[],
        opens_with_folder: false,
    });
});

/// A kind that asks for one item when a folder opens.
const OPENER: Component = part("opener", |start| {
    start.contribute::<ItemKind>(ItemKind {
        single_panel: false,
        id: "opener",
        name: "Opener",
        icon: gpui_kit::assets::IconName::FolderOpen,
        least: PanelSize { w: 200., h: 120. },
        home: Home::Below,
        new_item: NewItem::Open(open_sample),
        restore: None,
        panel_actions: &[],
        opens_with_folder: true,
    });
});
const OPENER_ALONE: &[Component] = &[OPENER];

/// A window of the list's components; `shell` is the terminal's program, `updates` the update setup.
fn window_of(
    cx: &mut TestAppContext,
    components: &'static [Component],
    folder: Option<&Path>,
    shell: &str,
    updates: UpdateSetup,
) -> Fixture {
    window_choosing(cx, components, &Choices::all_on(), folder, shell, updates)
}

/// `window_of` with the user's choices of components.
fn window_choosing(
    cx: &mut TestAppContext,
    components: &'static [Component],
    choices: &Choices,
    folder: Option<&Path>,
    shell: &str,
    updates: UpdateSetup,
) -> Fixture {
    cx.executor().allow_parking();
    let home_root = tempfile::tempdir().unwrap();
    let setup = updates.apply(cx);
    cx.update(|cx| {
        ::frame::test_support::init_with_probe(cx, None, components, choices, crate::frame::test_facts(&[]));
        terminal_component::test_support::use_shell(cx, shell);
        terminal_component::test_support::use_env(cx, &temp_home_env(home_root.path()));
    });
    let launched = Launched::default();
    let start: StartInstance = Rc::new(|_| Ok(()));
    let arg = folder.map(|p| p.as_os_str().to_owned());
    let mut content = None;
    let window = cx.open_window(size(px(1280.), px(800.)), |window, cx| {
        let app = cx
            .new(|cx| AppWindow::from_prepared_launch(arg, start, setup, ProjectsSetup::none(), window, cx));
        content = Some(app.clone());
        Root::new(app, window, cx)
    });
    cx.run_until_parked();
    let fixture = Fixture { _home: home_root, window, app: content.unwrap(), launched };
    fixture.wait_for_shells(cx);
    fixture.frame(cx);
    fixture
}

fn x_of(app: &Fixture, id: &str, cx: &mut TestAppContext) -> f32 {
    let id = id.to_string();
    cx.update_window(app.window.into(), |_, window, _| f32::from(window.find(id).bounds().origin.x)).unwrap()
}

fn sample_has_focus(number: usize, app: &Fixture, cx: &mut TestAppContext) -> bool {
    let focus = SAMPLE_LOG.with_borrow(|log| log.focus[number - 1].clone());
    cx.update_window(app.window.into(), |_, window, _| focus.is_focused(window)).unwrap()
}

// Breaks: the work area assumes that Terminal is the only kind, or
// the registered kind is ignored. A bug (AR-9): a second kind has to open, focus, tab and close like the first.
// Also kills: the item opened in the wrong folder, `close` never called (the item's own state outlives its tab),
// the strip drawn in another order than the contributions' (component-id order).
#[gpui_kit::test]
fn a_second_kind_beside_terminal_opens_focuses_tabs_and_closes(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = window_of(cx, SAMPLE_AND_TERMINAL, Some(&folder), "/bin/sh", no_updates());
    assert!(app.shows("kind-sample", cx), "the strip shows the fake kind's icon");
    assert!(app.shows("kind-terminal", cx), "and Terminal's");
    assert!(
        x_of(&app, "kind-sample", cx) < x_of(&app, "kind-terminal", cx),
        "the icons stand in the order of the contributions: sample, then terminal"
    );
    assert!(app.shows(app.numbered("tab", "sh 1", cx), cx), "Terminal opened its first terminal with the folder");
    assert!(!app.shows(app.numbered("tab", "sample 1", cx), cx), "no sample item before it is asked for");

    app.click("kind-sample", cx);
    app.frame(cx);
    assert_eq!(SAMPLE_LOG.with_borrow(|log| log.opened_in.clone()), vec![folder.clone()], "opened in the open folder");
    assert!(app.shows(app.numbered("tab", "sample 1", cx), cx), "the item has its tab");
    assert!(app.shows("sample-body", cx), "its view is drawn in its panel");
    assert!(app.shows(app.numbered("tab", "sh 1", cx), cx), "Terminal's tab is still there");
    assert!(sample_has_focus(1, &app, cx), "a new item takes the keyboard focus");

    app.close_tab("sample 1", cx);
    // Whether it is idle, the item answers from another thread.
    app.wait_until("the tab to close", cx, |app, cx| !app.shows(app.numbered("tab", "sample 1", cx), cx));
    assert!(!app.shows("sample-body", cx), "and its view");
    assert_eq!(SAMPLE_LOG.with_borrow(|log| log.closed.clone()), [1], "the item was told it is closed");
    assert!(app.shows(app.numbered("tab", "sh 1", cx), cx), "Terminal's tab stays");
}

// Breaks: the `ItemEnded` handle the frame gives is not wired (a shell that exits by itself leaves its dead tab open), or
// it closes another tab, or it closes the item without calling `close` on it. A bug. Asserts what is drawn.
#[gpui_kit::test]
fn an_item_that_ends_by_itself_has_its_tab_closed(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = window_of(cx, SAMPLE_ALONE, Some(&folder), "/bin/sh", no_updates());
    app.click("kind-sample", cx);
    app.frame(cx);
    assert!(app.shows(app.numbered("tab", "sample 1", cx), cx), "the item is open");
    let first = SAMPLE_LOG.with_borrow(|log| log.ended[0].clone());
    cx.update(|cx| first.report(cx));
    cx.run_until_parked();
    app.frame(cx);
    assert!(!app.shows(app.numbered("tab", "sample 1", cx), cx), "the ended item's tab is closed");
    assert_eq!(SAMPLE_LOG.with_borrow(|log| log.closed.clone()), [1], "and it was told it is closed");
}

// Breaks: `opens_with_folder` is ignored (the item is never opened with the folder), or it is applied to a kind that does
// not ask (the first test shows none for the sample kind). A bug.
#[gpui_kit::test]
fn a_kind_that_opens_with_the_folder_gets_one_item_in_a_panel_of_its_own(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = window_of(cx, OPENER_ALONE, Some(&folder), "/bin/sh", no_updates());
    assert!(app.shows(app.numbered("tab", "sample 1", cx), cx), "the item is open without a click");
    assert_eq!(SAMPLE_LOG.with_borrow(|log| log.opened_in.clone()), [folder], "one item, in the folder");
}

// Breaks: with Terminal off the window still draws or starts it: the icon, "New Terminal" in the empty state, a shell
// (a screen offers nothing that is not built). A bug. The bad shell is the probe: a started terminal would post
// "Cannot start the shell", and the control window proves that the same list with Terminal on does.
#[gpui_kit::test]
fn with_terminal_absent_nothing_of_it_is_drawn_and_no_shell_starts(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = window_of(cx, &[], Some(&folder), "/no/such/shell", no_updates());
    assert!(!app.shows("kind-terminal", cx), "no Terminal icon in the strip");
    assert!(!app.shows("new-terminal-empty", cx), "the empty work area offers no New Terminal");
    assert!(!app.shows("show-terminal-empty", cx), "nor Show Terminal");
    let lines = app.empty_lines(cx);
    assert!(lines.iter().all(|line| !line.to_lowercase().contains("terminal")), "the empty state names it: {lines:?}");
    assert!(app.tabs(cx).is_empty(), "no terminal tab");
    assert!(app.notices(cx).is_empty(), "no shell was started, so none failed to start: {:?}", app.notices(cx));

    let control = window_of(cx, TERMINAL_ONLY, Some(&folder), "/no/such/shell", no_updates());
    assert_eq!(control.notices(cx), ["Cannot start the shell /no/such/shell: no such file."]);
}

// Breaks: the shells' owner (their names) is kept per process or per component instead of per window (WindowParts): a
// second window in the same App continues the first one's numbering ("sh 2"). A bug (each window numbers its own terminals).
#[gpui_kit::test]
fn two_windows_in_one_app_do_not_share_terminal_names(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let first = window_of(cx, TERMINAL_ONLY, Some(&folder), "/bin/sh", no_updates());
    let second = window_of(cx, TERMINAL_ONLY, Some(&folder), "/bin/sh", no_updates());
    assert_eq!(first.tabs(cx), ["sh 1"]);
    assert_eq!(second.tabs(cx), ["sh 1"], "the second window starts at sh 1 too");
}

// --- WindowClose ---

const CLOSER: Component = part("closer", |start| {
    start.contribute::<WindowClose>(|bound, _, _| CLOSE_BOUNDS.with_borrow_mut(|bounds| bounds.push(bound)));
});

// Breaks: the window close does not ask the contributions of `WindowClose` (the shells are then never
// ended), asks twice, or hands a bound other than 2 s. A bug.
#[gpui_kit::test]
fn closing_the_window_asks_each_window_close_contribution_once_with_a_two_second_bound(cx: &mut TestAppContext) {
    let app = window_of(cx, &[CLOSER], None, "/bin/sh", no_updates());
    assert!(CLOSE_BOUNDS.with_borrow(|bounds| bounds.is_empty()), "nothing before the close");
    cx.update_window(app.window.into(), |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();
    assert_eq!(CLOSE_BOUNDS.with_borrow(|bounds| bounds.clone()), [Duration::from_secs(2)]);
}

// --- the no-folder sentence ---

// Breaks: the sentence names a terminal the build does not have, a missing File tree still shows "its files", or
// a part's own phrase is lost or changed. A bug.
#[gpui_kit::test]
fn the_no_folder_sentence_names_only_the_parts_that_are_on(cx: &mut TestAppContext) {
    let table: [(&'static [Component], &str); 4] = [
        (&[], "Open a folder to work in it."),
        (TREE_ONLY, "Open a folder to see its files."),
        (TERMINAL_ONLY, "Open a folder to work in a terminal in it."),
        (simple_ide::COMPONENTS, "Open a folder to see its files and a terminal in it."),
    ];
    for (list, want) in table {
        let app = window_of(cx, list, None, "/bin/sh", no_updates());
        assert_eq!(cx.update(|cx| app.app.read(cx).no_folder_sentence()), want);
    }
}

// --- the restart popover: the frame builds the rows from each item's `busy_probe`, in tab order ---

/// The restart popover (0.3.1 installed, this window runs 0.3.0, folder `proj`) of a window of `components`: the sample
/// kind's first item is opened with `busy` as what runs in it (none: no sample item), then the rows are waited for.
#[cfg(unix)]
fn restart_popover(
    cx: &mut TestAppContext,
    components: &'static [Component],
    busy: Option<Running>,
) -> (Vec<String>, bool) {
    restart_popover_answering(cx, components, busy.map(Some))
}

/// The same, with what the sample item answers to `busy_probe`: `Some(None)` is an item that holds no program.
#[cfg(unix)]
fn restart_popover_answering(
    cx: &mut TestAppContext,
    components: &'static [Component],
    answer: Option<Option<Running>>,
) -> (Vec<String>, bool) {
    use crate::components::updates::update_pill::{install_version, installed, setup};
    use crate::components::updates::update_popover::write_script;
    let (_install_dir, install) = installed();
    install_version(&install, "0.3.1");
    write_script(&install.binary(), "exit 0");
    let (_guard, parent) = dir();
    let folder = parent.join("proj");
    std::fs::create_dir(&folder).unwrap();
    let app = window_of(cx, components, Some(&folder), "/bin/sh", setup(&install, install.binary()));
    if components.iter().any(|component| component.id == terminal_component::COMPONENT.id) {
        app.assert_shell_in_the_helper(cx);
    }
    // The file kind has no item until a file is opened.
    if components.iter().any(|component| component.id == EDITOR.id) {
        app.open_keep("/proj/a.rs", cx);
    }
    if let Some(answer) = answer {
        SAMPLE_LOG.with_borrow_mut(|log| log.busy = vec![answer]);
        app.click("kind-sample", cx);
        app.frame(cx);
        assert!(app.shows(app.numbered("tab", "sample 1", cx), cx), "the sample item is open");
    }
    app.wait_for_pill("Restart to Update", cx);
    app.open_popover_when_answered(cx);
    app.wait_within(Duration::from_secs(3), "the rows", cx, |this, cx| {
        this.popover(cx).is_some_and(|lines| lines.len() >= 3)
    });
    (app.popover(cx).unwrap(), app.popover_warning(cx))
}

const TITLE: &str = "Restart to update?";
const FACTS: &str = "0.3.1 is installed; this window still runs 0.3.0.";

// Breaks: the popover still reads the work area's terminals: with Terminal off it lists "No program is running in
// sh 1" for a shell that is not there. A bug: nothing runs, so it lists nothing.
#[cfg(unix)]
#[gpui_kit::test]
fn with_no_item_open_the_restart_popover_lists_no_terminal(cx: &mut TestAppContext) {
    let (lines, warning) = restart_popover(cx, UPDATES_ALONE, None);
    assert_eq!(lines, [TITLE, FACTS, "The window restarts and proj opens again."]);
    assert!(!warning);
}

// Breaks: the rows ignore `busy_probe` of the items of a kind that is not Terminal, or map an answer wrongly: a busy
// item loses its program or its row, an idle one warns, one the system cannot tell about reads as idle (a busy shell
// would be ended without a warning), or one that holds no program (an editor tab) is listed. Bugs.
#[cfg(unix)]
#[gpui_kit::test]
fn each_answer_of_an_item_has_its_line_and_warning_in_the_restart_popover(cx: &mut TestAppContext) {
    let ends_it = "Restart ends it. proj opens again with its tabs; each terminal starts a new shell.";
    let table: [(Option<Running>, &[&str], bool); 5] = [
        (Some(Running::Front(Some("vim".into()))), &["vim is running in sample 1.", ends_it], true),
        (Some(Running::Front(None)), &["a program is running in sample 1.", ends_it], true),
        (
            Some(Running::Idle),
            &["No program is running in sample 1. Restart closes it. proj opens again with its tabs; each terminal starts a new shell."],
            false,
        ),
        (
            Some(Running::Unknown),
            &["Restart ends the programs in sample 1. proj opens again with its tabs; each terminal starts a new shell."],
            true,
        ),
        (None, &["The window restarts and proj opens again."], false),
    ];
    for (answer, rows, warns) in table {
        // The sample items of a new window count from 1 again.
        SAMPLE_LOG.take();
        let (lines, warning) = restart_popover_answering(cx, UPDATES_AND_SAMPLE, Some(answer.clone()));
        assert_eq!(lines, [&[TITLE, FACTS], rows].concat(), "{answer:?}");
        assert_eq!(warning, warns, "{answer:?}");
    }
}

// Breaks: the rows are grouped by kind in the strip's order, or leave a kind out (panels in their order, then
// tabs, whatever the kind). Terminal's panel opens with the folder, the sample's second; the sample kind registers
// first, so a grouping by kind would list "sample 1" before "sh 1". A bug.
#[cfg(unix)]
#[gpui_kit::test]
fn the_restart_rows_of_two_kinds_follow_the_order_of_the_panels(cx: &mut TestAppContext) {
    let (lines, _) = restart_popover(cx, UPDATES_SAMPLE_TERMINAL, Some(Running::Idle));
    assert_eq!(
        lines,
        [
            TITLE,
            FACTS,
            "No program is running in sh 1 and sample 1. Restart closes them. proj opens again with its tabs; each terminal starts a new shell."
        ]
    );
}

// Breaks: with a file open the popover words the return another way; the file is one of the tabs.
#[cfg(unix)]
#[gpui_kit::test]
fn with_a_file_open_the_restart_popover_says_the_tabs_come_back(cx: &mut TestAppContext) {
    let (lines, _) = restart_popover(cx, UPDATES_EDITOR_TERMINAL, None);
    assert_eq!(lines, [TITLE, FACTS, "No program is running in sh 1. Restart closes it. proj opens again with its tabs; each terminal starts a new shell."]);
}

// --- The Updates component, the restart rows from `busy_probe` and the frame's restart port ---

// Breaks: a `None` item beside Terminal is read as idle or cannot-tell, or ends the list. Only the shell has a row. A bug.
#[cfg(unix)]
#[gpui_kit::test]
fn an_item_that_answers_none_beside_a_shell_leaves_the_shells_row_alone(cx: &mut TestAppContext) {
    let (lines, warning) = restart_popover_answering(cx, UPDATES_SAMPLE_TERMINAL, Some(None));
    assert_eq!(
        lines,
        [TITLE, FACTS, "No program is running in sh 1. Restart closes it. proj opens again with its tabs; each terminal starts a new shell."]
    );
    assert!(!warning);
}

/// The window's restart port, as the frame hands it to the title-bar element.
fn port_of(app: &Fixture, cx: &mut TestAppContext) -> contract::WindowRestart {
    cx.update(|cx| app.app.update(cx, |window, cx| window.restart_port(cx)))
}

// Breaks: the close does nothing (the old window stays beside the new one), or closes without ending what the
// parts hold (the window-close contributions run once, with their two-second bound). A bug.
#[gpui_kit::test]
fn a_restart_close_through_the_port_closes_the_window_and_ends_what_the_parts_hold(cx: &mut TestAppContext) {
    let app = window_of(cx, &[CLOSER], None, "/bin/sh", no_updates());
    let port = port_of(&app, cx);
    let first = begun(&port, cx);
    let task = cx.update(|cx| port.begin(&Default::default(), cx));
    let second = settle_with(task, Duration::from_secs(1), cx, |_| {}).expect("begin answers");
    assert_eq!(second.err().as_deref(), Some("a restart is already under way"));
    assert!(CLOSE_BOUNDS.with_borrow(|bounds| bounds.is_empty()), "nothing before the request");
    let done = cx.update(|cx| first.done(cx));
    assert_eq!(settle_with(done, Duration::from_secs(1), cx, |_| {}), Some(contract::Done::Closed));
    assert!(cx.update_window(app.window.into(), |_, _, _| ()).is_err(), "the window is closed");
    assert_eq!(CLOSE_BOUNDS.with_borrow(|bounds| bounds.clone()), [Duration::from_secs(2)]);
}

// --- Updates is a part like the others: with it off nothing of it runs ---

// Breaks: the pill, the install-folder watch or the update scan run whatever the list says (the part cannot be
// switched off), or the title loses its version when the part is off. The same install with Updates on shows the
// pill, so a window that never found the install would not pass. A bug.
#[cfg(unix)]
#[gpui_kit::test]
fn without_the_updates_component_there_is_no_pill_no_watch_and_the_title_keeps_its_version(cx: &mut TestAppContext) {
    use crate::components::updates::update_pill::{installed, publish, setup};
    let (_install_dir, install) = installed();
    publish(&install, "0.3.1");
    let (_guard, parent) = dir();
    let folder = parent.join("proj");
    std::fs::create_dir(&folder).unwrap();
    let on = window_of(cx, UPDATES_ALONE, Some(&folder), "/bin/sh", setup(&install, install.binary()));
    on.wait_for_pill("Update to 0.3.1", cx);
    assert!(on.watching(cx), "with Updates on, the installed copy watches");

    let off = window_of(cx, TERMINAL_ONLY, Some(&folder), "/bin/sh", setup(&install, install.binary()));
    off.quiet(Duration::from_millis(1200), cx);
    assert_eq!(off.pill(cx), None, "no pill with Updates off");
    assert!(!off.watching(cx), "no watch with Updates off");
    assert_eq!(off.title_bar(cx), "proj - simple-ide 0.3.0", "the title still names the version");
}

// Breaks: the update words are mapped to the frame's notice by hand and lose a part: the title, the detail, or the
// range that marks the shown path; or `detail_path` is set though the update messages have no path in the
// detail. A bug.
#[gpui_kit::test]
fn an_update_message_becomes_a_notice_with_the_same_words_and_the_path_range(_cx: &mut TestAppContext) {
    use updates_component::test_support::notice_of;
    let message = update::text::Message {
        title: "Cannot read the update ~/m.manifest: bad.".into(),
        detail: "This window keeps running 0.3.0.".into(),
        path: Some(23..35),
    };
    assert_eq!(
        notice_of(&message),
        Notice {
            title: "Cannot read the update ~/m.manifest: bad.".into(),
            detail: "This window keeps running 0.3.0.".into(),
            path: Some(23..35),
            detail_path: None,
            tone: contract::Tone::Error,
            actions: Vec::new(),
        }
    );
    let f1 = notice_of(&update::text::cannot_read_update("~/u/x.manifest", "line 3 is not key = value.", "0.3.0"));
    assert_eq!(&f1.title[f1.path.expect("F-1 marks its path")], "~/u/x.manifest");
    let none = notice_of(&update::text::cannot_install_timeout("0.3.1", "0.3.0"));
    assert_eq!((none.path, none.detail_path), (None, None), "a message without a path marks nothing");
}

// Breaks: the window starts its registry with all components on instead of the choices it was given (a switch
// would not work). A bug: a component the user switched off starts nothing in the window.
#[gpui_kit::test]
fn a_component_the_choices_switch_off_is_absent_from_the_window(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = window_choosing(cx, SAMPLE_AND_TERMINAL, &Choices::off(&["terminal"]), Some(&folder), "/bin/sh", no_updates());
    assert!(app.shows("kind-sample", cx), "the component left on is in the strip");
    assert!(!app.shows("kind-terminal", cx), "Terminal, switched off, contributes no kind");
    assert!(!app.shows(app.numbered("tab", "sh 1", cx), cx), "and opens no terminal");
}
