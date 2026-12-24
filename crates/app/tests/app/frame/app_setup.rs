//! The `AppSetup` point: the frame's process init runs each started component's setup once, in
//! component-id order, before the first window. The counting components are local to this file; they log into a
//! thread-local list (a contribution is a plain `fn(&mut App)`).

use std::cell::RefCell;

use contract::points::{AppSetup, ItemKind};
use ::frame::registry::Launch;
use contract::{Component, Contributes, Point, Start, VERSION};
use gpui_kit::App;
use gpui_kit::component::IconName;

use super::*;

thread_local! {
    static LOG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn log(entry: &str) {
    LOG.with(|log| log.borrow_mut().push(entry.to_string()));
}

fn logged() -> Vec<String> {
    LOG.with(|log| log.borrow().clone())
}

fn clear_log() {
    LOG.with(|log| log.borrow_mut().clear());
}

/// The entries that are setups, in the order they ran.
fn setups() -> Vec<String> {
    logged().into_iter().filter(|entry| entry.starts_with("setup:")).collect()
}

fn a_setup(_: &mut App) {
    log("setup:a-comp");
}
fn b_setup(_: &mut App) {
    log("setup:b-comp");
}
fn a_start(start: &mut Start) {
    log("start:a-comp");
    start.contribute::<AppSetup>(a_setup);
}
fn b_start(start: &mut Start) {
    log("start:b-comp");
    start.contribute::<AppSetup>(b_setup);
}

const SETUP: &[Contributes] = &[Contributes { point: AppSetup::ID, what: "App setup: a counted entry" }];

const fn counting(id: &'static str, start: fn(&mut Start)) -> Component {
    Component {
        id,
        name: id,
        icon: IconName::FolderOpen,
        written_for: VERSION,
        can_run: None,
        keeps: None,
        requires: &[],
        replaces: None,
        contributes: SETUP,
        start,
    }
}

const A: Component = counting("a-comp", a_start);
const B: Component = counting("b-comp", b_start);
/// Listed in the opposite order to the ids.
static LIST: &[Component] = &[B, A];

/// The process init as the app runs it, once: the theme, the probe and the setups of the started components. Returns
/// the shells' temporary HOME, which lives as long as the windows.
pub(crate) fn init_once(cx: &mut TestAppContext, components: &'static [Component], choices: &Choices) -> tempfile::TempDir {
    cx.executor().allow_parking();
    let home = tempfile::tempdir().unwrap();
    cx.update(|cx| {
        ::frame::test_support::init_with_probe(cx, None, components, choices, crate::frame::test_facts(&[]));
        terminal_component::test_support::use_shell(cx, "/bin/sh");
        terminal_component::test_support::use_env(cx, &crate::temp_home::temp_home_env(home.path()));
    });
    home
}

/// One more window on the process `init_once` set up; it runs no init of its own.
pub(crate) fn window_only(cx: &mut TestAppContext, folder_arg: Option<&Path>) -> Fixture {
    make_window(cx, folder_arg, |arg, start, setup, window, cx| {
        AppWindow::from_prepared_launch(arg, start, setup, ProjectsSetup::none(), window, cx)
    })
}

fn make_window(
    cx: &mut TestAppContext,
    folder_arg: Option<&Path>,
    make: impl FnOnce(Option<std::ffi::OsString>, StartInstance, WindowSetup, &mut gpui_kit::Window, &mut gpui_kit::Context<AppWindow>) -> AppWindow,
) -> Fixture {
    let setup = no_updates().apply(cx);
    let launched = Launched::default();
    let start: StartInstance = Rc::new(|_| Ok(()));
    let arg = folder_arg.map(|p| p.as_os_str().to_owned());
    let mut content = None;
    let window = cx.open_window(size(px(1280.), px(800.)), |window, cx| {
        let app = cx.new(|cx| {
            make(arg, start, setup, window, cx)
        });
        content = Some(app.clone());
        Root::new(app, window, cx)
    });
    cx.run_until_parked();
    let fixture = Fixture { _home: tempfile::tempdir().unwrap(), window, app: content.unwrap(), launched };
    fixture.wait_for_shells(cx);
    fixture.frame(cx);
    fixture
}

// Break (bug): the setup runs per window, or in the order of the list
// (`b-comp` is listed first), or twice. A bug.
#[gpui_kit::test]
fn app_setup_runs_once_in_id_order(cx: &mut TestAppContext) {
    clear_log();
    let _home = init_once(cx, LIST, &Choices::all_on());
    assert_eq!(setups(), ["setup:a-comp", "setup:b-comp"], "once each, by id");
    let _first = window_only(cx, None);
    let _second = window_only(cx, None);
    assert_eq!(setups(), ["setup:a-comp", "setup:b-comp"], "windows opened after the init call no setup");
}

const CANNOT_START: Component = Component {
    name: "Renderer",
    keeps: None,
    can_run: Some(|facts| {
        log("check:a-comp");
        need_helper(facts, "render-helper")
    }),
    contributes: &[
        Contributes { point: AppSetup::ID, what: "App setup: Renderer keys" },
        Contributes { point: ItemKind::ID, what: "Work area: Renderer items" },
    ],
    start: |start| {
        a_start(start);
        (UKIND.start)(start);
    },
    ..A
};

const DEPENDENT: Component = Component {
    id: "m-dependent",
    name: "Dependent",
    requires: &["a-comp"],
    contributes: &[],
    keeps: None,
    can_run: Some(|_| { log("check:m-dependent"); Ok(()) }),
    start: |_| log("start:m-dependent"),
    ..A
};

const OFF: Component = Component {
    keeps: None,
    can_run: Some(|_| { log("check:b-comp"); Ok(()) }),
    ..B
};

const SURVIVOR: Component = Component {
    id: "z-survivor",
    name: "Survivor",
    keeps: None,
    can_run: Some(|_| { log("check:z-survivor"); Ok(()) }),
    contributes: &[
        Contributes { point: AppSetup::ID, what: "App setup: Survivor keys" },
        Contributes { point: ItemKind::ID, what: "Work area: Survivor items" },
    ],
    start: |start| {
        log("start:z-survivor");
        start.contribute::<AppSetup>(|_| log("setup:z-survivor"));
        (TKIND.start)(start);
    },
    ..B
};

fn prepare_launch(cx: &mut TestAppContext, helpers: &Path) {
    let launch = Launch::prepare(
        &[SURVIVOR, DEPENDENT, OFF, CANNOT_START],
        &Choices::off(&["b-comp"]),
        Arc::new(Helpers(helpers.to_path_buf())),
    ).expect("valid test launch");
    cx.executor().allow_parking();
    cx.update(|cx| ::frame::test_support::init_prepared(cx, None, &launch));
    // The process setup owns the prepared launch by the time this local value goes out of scope.
}

fn prepared_window(cx: &mut TestAppContext, folder: Option<&Path>) -> Fixture {
    make_window(cx, folder, |arg, start, setup, window, cx| {
        let app = AppWindow::from_prepared_launch(arg, start, setup, ProjectsSetup::none(), window, cx);
        assert!(app.notice_titles().is_empty(), "launch notices wait for the first frame");
        app
    })
}

// Break (bug): process setup discards the prepared launch before a window opens, or a window runs checks again.
// Both windows use the production entry point after the fixture's local launch has gone out of scope.
#[gpui_kit::test]
fn launch_checks_run_once_and_only_resolved_components_start(cx: &mut TestAppContext) {
    clear_log();
    let (_root, folder) = dir();
    prepare_launch(cx, &folder);
    let expected = [
        "check:a-comp", "check:m-dependent", "check:z-survivor", "start:z-survivor", "setup:z-survivor",
    ];
    assert_eq!(logged(), expected, "checks by id, explicit off skipped, process setup only for the survivor");

    let first = prepared_window(cx, Some(&folder));
    assert_eq!(logged(), [expected.as_slice(), &["start:z-survivor"]].concat());
    first.wait_until("folder accepted", cx, |window, cx| window.folder(cx).is_some());
    first.frame(cx);
    assert!(!first.shows("kind-ukind", cx), "the failed part's kind was never added");
    assert!(first.shows("kind-tkind", cx), "the surviving kind is available");
    first.add_items(1, cx);
    assert!(first.shows("tkind-body", cx), "the surviving action opens its item");

    let _second = prepared_window(cx, None);
    assert_eq!(logged(), [expected.as_slice(), &["start:z-survivor", "start:z-survivor"]].concat());
}

// Break (bug): a launch notification steals focus, repeats on redraw or a subsequent window, or survives dismissal.
#[gpui_kit::test]
fn launch_checks_show_one_dismissible_notice_in_the_first_window_only(cx: &mut TestAppContext) {
    clear_log();
    let (_root, helpers) = dir();
    prepare_launch(cx, &helpers);
    let first = prepared_window(cx, None);
    first.wait_until("launch notice", cx, |window, cx| !window.notices(cx).is_empty());
    first.frame(cx);
    assert_eq!(first.notices(cx), ["Renderer cannot run: its helper is missing."]);
    assert_eq!(first.details(cx), ["Install the helper, then restart."]);
    assert!(first.button_focused(cx), "showing the toast keeps the workspace focus");

    first.click(("toast-close", 0usize), cx);
    first.frame(cx);
    assert!(first.notices(cx).is_empty(), "dismissal survives redraw");
    assert!(first.button_focused(cx), "dismissal keeps the workspace focus");
    let second = prepared_window(cx, None);
    assert!(second.notices(cx).is_empty(), "another window does not receive launch notices");

    prepare_launch(cx, &helpers);
    let fresh_first = prepared_window(cx, None);
    fresh_first.wait_until("fresh launch notice", cx, |window, cx| !window.notices(cx).is_empty());
    assert_eq!(fresh_first.notices(cx), ["Renderer cannot run: its helper is missing."]);
    assert_eq!(logged().iter().filter(|entry| *entry == "check:a-comp").count(), 2);
}

struct ObservedLaunch;

impl Point for ObservedLaunch {
    const ID: contract::PointId = contract::PointId { host: "frame-test", name: "launch-facts" };
    type Contribution = ObservedFacts;
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ObservedFacts {
    first_root: Option<std::ffi::OsString>,
    second_root: Option<std::ffi::OsString>,
    arbitrary_var: Option<std::ffi::OsString>,
    ambient_path: Option<std::ffi::OsString>,
    helper: PathBuf,
    app_home: Result<PathBuf, String>,
}

const FACTS_READER: Component = Component {
    contributes: &[Contributes { point: ObservedLaunch::ID, what: "Test launch facts" }],
    start: |start| {
        let facts = start.facts();
        start.contribute::<ObservedLaunch>(ObservedFacts {
            first_root: facts.var("TEST_PROVIDER_A_ROOT"),
            second_root: facts.var("TEST_PROVIDER_B_ROOT"),
            arbitrary_var: facts.var("TEST_MISC_SETTING"),
            ambient_path: facts.var("PATH"),
            helper: facts.helper("probe-helper"),
            app_home: facts.app_home(),
        });
    },
    ..A
};

struct InjectedFacts {
    folder: PathBuf,
    first: Option<std::ffi::OsString>,
    second: Option<std::ffi::OsString>,
}

impl contract::LaunchFacts for InjectedFacts {
    fn helper(&self, name: &str) -> PathBuf {
        ::frame::registry::ExecutableLaunchFacts::injected(&self.folder, &[]).helper(name)
    }

    fn var(&self, name: &str) -> Option<std::ffi::OsString> {
        match name {
            "TEST_PROVIDER_A_ROOT" => self.first.clone(),
            "TEST_PROVIDER_B_ROOT" => self.second.clone(),
            "TEST_MISC_SETTING" => Some("injected".into()),
            _ => None,
        }
    }

    fn app_home(&self) -> Result<PathBuf, String> {
        Ok(self.folder.join(".simple-ide"))
    }
}

// Break (bug): each new Start discards the owned launch facts, aliases provider roots or reads ambient variables
// missing from the injected snapshot. Use the same prepared path as product windows after dropping the source handle.
#[gpui_kit::test]
fn prepared_launch_facts_reach_each_windows_start(cx: &mut TestAppContext) {
    let scratch = tempfile::tempdir().unwrap();
    let folder = scratch.path();
    let root_a = folder.join("source-a");
    let root_b = folder.join("source-b");
    let root_a = root_a.into_os_string();
    let root_b = root_b.into_os_string();
    for (first, second) in [
        (Some(root_a.clone()), Some(root_b.clone())),
        (Some(root_a), None),
        (None, Some(root_b)),
    ] {
        {
            let source = Arc::new(InjectedFacts { folder: folder.to_path_buf(), first: first.clone(), second: second.clone() });
            let launch = Launch::prepare(&[FACTS_READER], &Choices::all_on(), source.clone()).unwrap();
            drop(source);
            cx.update(|cx| ::frame::test_support::init_prepared(cx, None, &launch));
        }
        let a = window_only(cx, None);
        let b = window_only(cx, None);
        let expected = ObservedFacts {
            first_root: first,
            second_root: second,
            arbitrary_var: Some("injected".into()),
            ambient_path: None,
            helper: folder.join("probe-helper"),
            app_home: Ok(folder.join(".simple-ide")),
        };
        assert_eq!(a.ports(cx).contributions.of::<ObservedLaunch>(), std::slice::from_ref(&expected));
        assert_eq!(b.ports(cx).contributions.of::<ObservedLaunch>(), std::slice::from_ref(&expected));
    }
}
