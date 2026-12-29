//! A page that a component gives to Settings: its place in the window and what the window tells it.

use std::cell::RefCell;
use std::rc::Rc;

use ::frame::test_support::{bottom_line, fail, settings_focus, settings_side};
use contract::points::SettingsPages;
use contract::settings::{
    BottomLine, Levels, PageHost, PageLine, PageState, Refused, SettingsLevel, SettingsPage, SettingsPageKind,
};
use contract::{Component, Contributes, Point, Start};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::IconName;
use gpui_kit::{
    AnyView, App, Context, Entity, IntoElement, ParentElement as _, Render, TestAppContext, Window,
    div,
};
use workbench::signed::Answer;

use super::settings_project::{GLOBAL_SIDE, PROJECT_SIDE, Sides};
use super::*;

const PROBE_NAV: &str = "settings-nav-page-probe";
const KEYS_NAV: &str = "settings-nav-page-shortcuts";

const PAGED: Component = Component {
    id: "paged",
    name: "Paged",
    icon: IconName::FolderOpen,
    written_for: contract::VERSION,
    can_run: None,
    keeps: None,
    requires: &[],
    replaces: None,
    contributes: &[Contributes { point: SettingsPages::ID, what: "Settings: the Probe page" }],
    start,
};

static WITH_PAGE: &[Component] =
    &[file_tree_component::COMPONENT, editor_component::COMPONENT, terminal_component::COMPONENT, PAGED];

thread_local! {
    static HEARD: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static INSIDE: RefCell<Option<Entity<Inside>>> = const { RefCell::new(None) };
}

fn hear(what: impl Into<String>) {
    HEARD.with_borrow_mut(|heard| heard.push(what.into()));
}

/// What the page was told since the last call.
fn heard() -> Vec<String> {
    HEARD.take()
}

fn start(start: &mut Start) {
    start.contribute::<SettingsPages>(SettingsPageKind {
        id: "probe",
        title: "Probe Page",
        icon: Lucide::File,
        // Before the File Tree page's.
        order: 150,
        levels: Levels::GlobalAndProject { file: "tree" },
        make,
    });
}

fn make(_host: &PageHost, _window: &mut Window, cx: &mut App) -> Rc<dyn SettingsPage> {
    hear("made");
    let inside = cx.new(|_| Inside { matches: true, undone: false });
    INSIDE.set(Some(inside.clone()));
    Rc::new(ProbePage(inside))
}

struct ProbePage(Entity<Inside>);

struct Inside {
    matches: bool,
    undone: bool,
}

impl Render for Inside {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().child("probe")
    }
}

impl SettingsPage for ProbePage {
    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    fn shown(&self, _window: &mut Window, _cx: &mut App) {
        hear("shown");
    }

    fn state_changed(&self, state: &PageState, _window: &mut Window, _cx: &mut App) {
        let level = if state.level == SettingsLevel::Project { "project" } else { "global" };
        hear(format!("{level} of {}, refused: {:?}", state.project, state.refused));
    }

    fn line(&self, state: &PageState, _cx: &App) -> PageLine {
        match state.refused {
            Refused::No => PageLine::Usual("the probe's line".into()),
            _ => PageLine::NotUsed("the probe's fault".into()),
        }
    }

    fn bottom_line(&self, _state: &PageState, cx: &App) -> BottomLine {
        let undo = !self.0.read(cx).undone;
        BottomLine::Said { text: if undo { "done" } else { "undone" }.into(), failed: false, undo }
    }

    fn undo(&self, _window: &mut Window, cx: &mut App) {
        self.0.update(cx, |inside, cx| {
            inside.undone = true;
            cx.notify();
        });
    }

    fn search(&self, text: &str, cx: &mut App) {
        self.0.update(cx, |inside, _| inside.matches = "probe".contains(text));
    }

    fn matches(&self, cx: &App) -> bool {
        self.0.read(cx).matches
    }
}

impl Sides {
    fn at<T>(&self, cx: &mut TestAppContext, read: fn(&Window, &App) -> T) -> T {
        cx.update_window(self.kept.page.app.window.into(), |_, window, cx| read(window, cx)).unwrap()
    }

    fn is_listed(&self, id: &'static str, cx: &mut TestAppContext) -> bool {
        self.kept.page.app.placed(&[id.into()], cx).is_some()
    }
}

const GLOBAL: &str = "global of project, refused: No";

// Break (bug): a component's page is made or starts to work at the wrong moment, a change lands in the shared project
// because the side stayed at Project, or the page that is shown is not the one whose words stand around it.
#[gpui_kit::test]
fn a_page_of_a_component_is_shown_by_its_entry_and_starts_on_global(cx: &mut TestAppContext) {
    let sides = Sides::open(cx, WITH_PAGE, "", "");
    let page = &sides.kept.page;
    assert_eq!(heard(), ["made", GLOBAL], "Settings opens on the shortcuts");
    let (keys, probe) = [KEYS_NAV, PROBE_NAV].map(|id| page.app.placed(&[id.into()], cx).expect("an entry")).into();
    assert!(probe.top() > keys.top(), "by the order");

    sides.choose(PROJECT_SIDE, cx);
    assert_eq!(heard(), ["project of project, refused: No"]);
    sides.choose(PROBE_NAV, cx);
    assert_eq!(heard(), [GLOBAL, "shown"]);
    assert_eq!(sides.side(cx), ["Global | on", "Project: project", "the probe's line"]);
    assert!(!sides.is_listed("settings-nav-tabs", cx), "the groups of the page that is left are folded");
    sides.choose(PROBE_NAV, cx);
    assert_eq!(heard(), Vec::<String>::new(), "it is shown already");

    assert_eq!(sides.at(cx, bottom_line), ["done"]);
    page.app.clicked("settings-undo", cx);
    assert_eq!(sides.at(cx, bottom_line), ["undone"]);
    assert!(!sides.is_listed("settings-undo", cx));

    sides.choose(PROJECT_SIDE, cx);
    sides.choose(KEYS_NAV, cx);
    assert_eq!(sides.at(cx, settings_side)[0], "Global | on");
}

// Break (bug): a page is not told that its own file or another one is refused, so its words are wrong.
#[gpui_kit::test]
fn a_page_is_told_that_its_own_file_is_refused(cx: &mut TestAppContext) {
    is_told_of_a_refused("tree", "Own", cx);
}

#[gpui_kit::test]
fn a_page_is_told_that_another_file_is_refused(cx: &mut TestAppContext) {
    is_told_of_a_refused("keys", "Others", cx);
}

fn is_told_of_a_refused(file: &str, refused: &str, cx: &mut TestAppContext) {
    let sides = Sides::open_with(cx, WITH_PAGE, "", &[(file, "", Answer::Defaults)]);
    sides.choose(PROBE_NAV, cx);
    heard();
    sides.choose(PROJECT_SIDE, cx);
    sides.kept.page.app.settle_layout(cx);
    let told = ["project of project, refused: No".to_owned(), format!("project of project, refused: {refused}")];
    assert_eq!(heard(), told);
    assert_eq!(sides.side(cx)[2..], ["the probe's fault", "Ask Again…"]);
    sides.choose(GLOBAL_SIDE, cx);
    assert_eq!(sides.side(cx)[2..], ["the probe's line"]);
}

// Break (bug): a search finds nothing though another page has it, or takes the focus out of the field.
#[gpui_kit::test]
fn a_search_goes_to_the_page_that_has_it(cx: &mut TestAppContext) {
    let sides = Sides::open(cx, WITH_PAGE, "", "");
    let app = &sides.kept.page.app;
    app.typed("prob", cx);
    assert_eq!(sides.side(cx)[2], "the probe's line");
    assert!(!sides.is_listed(KEYS_NAV, cx) && sides.is_listed(PROBE_NAV, cx));
    assert_eq!(sides.at(cx, settings_focus).as_deref(), Some("Search"));
    app.typed("zzz", cx);
    assert!(sides.is_listed(PROBE_NAV, cx), "one page stays");
    app.pressed("escape", cx);
    assert!(sides.is_listed(KEYS_NAV, cx) && sides.kept.page.is_open(cx));
}

// Break (bug): the arrows stop at the end of a page's groups, or lose the focus with the page.
#[gpui_kit::test]
fn the_arrows_of_the_left_list_go_on_to_the_next_page_and_back(cx: &mut TestAppContext) {
    let sides = Sides::open(cx, WITH_PAGE, "", "");
    let app = &sides.kept.page.app;
    sides.choose(PROBE_NAV, cx);
    app.pressed("shift-tab", cx);
    for _ in 0..8 {
        if sides.at(cx, settings_focus).as_deref() == Some("Left list") {
            break;
        }
        app.pressed("tab", cx);
    }
    assert_eq!(sides.at(cx, settings_focus).as_deref(), Some("Left list"));
    app.pressed("up", cx);
    sides.kept.page.click_cell("settings-row-close-tab", cx);
    app.clicked("settings-nav-tabs", cx);
    assert!(sides.is_listed("settings-nav-general", cx), "Keyboard Shortcuts and its groups");
    assert_eq!(sides.at(cx, settings_focus).as_deref(), Some("Left list"));
    for _ in 0..20 {
        // A page of another part comes after it.
        if sides.side(cx)[2] == "the probe's line" {
            break;
        }
        app.pressed("down", cx);
    }
    assert_eq!(sides.side(cx)[2], "the probe's line", "past the last group");
    assert_eq!(sides.at(cx, settings_focus).as_deref(), Some("Left list"), "though the page that is left had a row open");
}

// Break (bug): a failed write of the keys hides what the page says from then on, and its Undo with it.
#[gpui_kit::test]
fn a_failure_told_from_outside_goes_with_the_next_message_of_the_page(cx: &mut TestAppContext) {
    let sides = Sides::open(cx, WITH_PAGE, "", "");
    sides.choose(PROBE_NAV, cx);
    let handle = sides.kept.page.app.window.into();
    cx.update(|cx| assert!(fail(handle, "cannot save", cx)));
    sides.kept.page.app.frame(cx);
    assert_eq!(sides.at(cx, bottom_line), ["cannot save"]);
    assert!(!sides.is_listed("settings-undo", cx));
    for (undone, says) in [(true, "undone"), (false, "done")] {
        INSIDE.with_borrow(|page| page.clone().expect("made")).update(cx, |inside, cx| {
            inside.undone = undone;
            cx.notify();
        });
        sides.kept.page.app.frame(cx);
        assert_eq!(sides.at(cx, bottom_line), [says]);
    }
}
