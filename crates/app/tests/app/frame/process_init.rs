//! The process init of the window tests and the windows on it, and what a launch checks and prepares. The counting
//! components are local to this file; they log into a thread-local list (`can_run` and `start` are plain `fn`s).

use std::cell::RefCell;

use ::frame::registry::Launch;
use contract::points::ItemKind;
use contract::{Component, Contributes, Point, Start, VERSION};
use gpui_kit::App;
use gpui_kit::component::IconName;
#[cfg(unix)]
use workbench::record::{self, WindowRecord};
use workbench::shortcuts::System;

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
        contributes: &[],
        start,
    }
}

const A: Component = counting("a-comp", |_| log("start:a-comp"));
const B: Component = counting("b-comp", |_| log("start:b-comp"));

/// The process init as the app runs it, once: the theme, the probe and the keys of the started components. Returns
/// the shells' temporary HOME, which lives as long as the windows.
pub(crate) fn init_once(
    cx: &mut TestAppContext,
    components: &'static [Component],
    choices: &Choices,
) -> tempfile::TempDir {
    init_process(cx, |cx| {
        ::frame::test_support::init_with_probe(cx, None, components, choices, crate::frame::test_facts(&[]));
    })
}

/// `init_once` as `system` binds its keys.
pub(crate) fn init_on_once(
    cx: &mut TestAppContext,
    components: &'static [Component],
    system: System,
) -> tempfile::TempDir {
    init_on_once_with(cx, components, &Choices::all_on(), system)
}

pub(crate) fn init_on_once_with(
    cx: &mut TestAppContext,
    components: &'static [Component],
    choices: &Choices,
    system: System,
) -> tempfile::TempDir {
    let launch = Launch::prepare(components, choices, std::sync::Arc::new(crate::frame::test_facts(&[])))
        .expect("the components pass");
    init_process(cx, |cx| ::frame::test_support::init_on(cx, &launch, system))
}

pub(crate) fn prepared(components: &'static [Component]) -> Launch {
    Launch::prepare(components, &Choices::all_on(), std::sync::Arc::new(crate::frame::test_facts(&[])))
        .expect("the components pass")
}

fn init_process(cx: &mut TestAppContext, init: impl FnOnce(&mut App)) -> tempfile::TempDir {
    cx.executor().allow_parking();
    let home = tempfile::tempdir().unwrap();
    cx.update(|cx| {
        init(cx);
        super::shortcuts::handle_probe_acts(cx);
        terminal_component::test_support::use_shell(cx, "/bin/sh");
        terminal_component::test_support::use_env(cx, &crate::temp_home::temp_home_env(home.path()));
    });
    home
}

/// `init_on_once` for a process whose user's folder lies under `home`.
pub(crate) fn init_on_once_at(
    cx: &mut TestAppContext,
    components: &'static [Component],
    home: &Path,
    system: System,
) -> tempfile::TempDir {
    let facts = crate::frame::test_facts(&[("HOME", home.as_os_str())]);
    let launch =
        Launch::prepare(components, &Choices::all_on(), std::sync::Arc::new(facts)).expect("the components pass");
    init_process(cx, |cx| ::frame::test_support::init_on(cx, &launch, system))
}

/// One more window on the process `init_once` set up; it runs no init of its own.
pub(crate) fn window_only(cx: &mut TestAppContext, folder_arg: Option<&Path>) -> Fixture {
    window_with(cx, folder_arg, ProjectsSetup::none())
}

pub(crate) fn window_with(cx: &mut TestAppContext, folder_arg: Option<&Path>, projects: ProjectsSetup) -> Fixture {
    make_window(cx, folder_arg, |arg, start, setup, window, cx| {
        AppWindow::from_prepared_launch(arg, start, setup, projects, window, cx)
    })
}

/// A window that a restart launched: `record` is what the old one left, `restart_file` what it waits to see removed.
pub(crate) fn window_restarted(cx: &mut TestAppContext, folder: &Path, record: &Path, restart_file: &Path) -> Fixture {
    // The test clock stood still while the old window was made, and the limits after the commit are looked at by the
    // real one: without this the take would begin with its time already gone.
    let executor = cx.executor();
    executor.advance_clock(std::time::Instant::now().saturating_duration_since(executor.now()));
    make_window(cx, Some(folder), |arg, start, mut setup, window, cx| {
        setup.restart_file = Some(restart_file.into());
        setup.record = Some((record.into(), workbench::record::read(record).unwrap()));
        AppWindow::from_prepared_launch(arg, start, setup, ProjectsSetup::none(), window, cx)
    })
}

fn make_window(
    cx: &mut TestAppContext,
    folder_arg: Option<&Path>,
    make: impl FnOnce(
        Option<std::ffi::OsString>,
        StartInstance,
        WindowSetup,
        &mut gpui_kit::Window,
        &mut gpui_kit::Context<AppWindow>,
    ) -> AppWindow,
) -> Fixture {
    let setup = no_updates().apply(cx);
    let launched = Launched::default();
    let start: StartInstance = Rc::new(|_| Ok(()));
    let arg = folder_arg.map(|p| p.as_os_str().to_owned());
    let mut content = None;
    let window = cx.open_window(size(px(1280.), px(800.)), |window, cx| {
        let app = cx.new(|cx| make(arg, start, setup, window, cx));
        content = Some(app.clone());
        Root::new(app, window, cx)
    });
    cx.run_until_parked();
    let fixture = Fixture { _home: tempfile::tempdir().unwrap(), window, app: content.unwrap(), launched };
    fixture.wait_for_shells(cx);
    fixture.frame(cx);
    fixture
}

const CANNOT_START: Component = Component {
    name: "Renderer",
    keeps: None,
    can_run: Some(|facts| {
        log("check:a-comp");
        need_helper(facts, "render-helper")
    }),
    contributes: &[Contributes { point: ItemKind::ID, what: "Work area: Renderer items" }],
    start: |start| {
        log("start:a-comp");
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
    can_run: Some(|_| {
        log("check:m-dependent");
        Ok(())
    }),
    start: |_| log("start:m-dependent"),
    ..A
};

const OFF: Component = Component {
    keeps: None,
    can_run: Some(|_| {
        log("check:b-comp");
        Ok(())
    }),
    ..B
};

const SURVIVOR: Component = Component {
    id: "z-survivor",
    name: "Survivor",
    keeps: None,
    can_run: Some(|_| {
        log("check:z-survivor");
        Ok(())
    }),
    contributes: &[Contributes { point: ItemKind::ID, what: "Work area: Survivor items" }],
    start: |start| {
        log("start:z-survivor");
        (TKIND.start)(start);
    },
    ..B
};

fn prepare_launch(cx: &mut TestAppContext, helpers: &Path) {
    let launch = Launch::prepare(
        &[SURVIVOR, DEPENDENT, OFF, CANNOT_START],
        &Choices::off(&["b-comp"]),
        Arc::new(Helpers(helpers.to_path_buf())),
    )
    .expect("valid test launch");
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
    let expected = ["check:a-comp", "check:z-survivor", "start:z-survivor"];
    assert_eq!(logged(), expected, "checks by id; a part off or needing a failed one is not asked; only the survivor started");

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

// Breaks (bug): records of dead windows piling up, with folders in them; a living window's removed, or the one this
// launch reads; a first frame that waits for the disk.
#[cfg(unix)]
#[gpui_kit::test]
fn a_launch_removes_the_records_of_gone_windows(cx: &mut TestAppContext) {
    let state = tempfile::tempdir().unwrap();
    let windows = state.path().join("simple-ide/windows");
    let pid = std::process::id();
    let start = record::process_start(pid).unwrap();
    // A start time this process did not have stands for a process that is gone.
    let write = |start| {
        let record = WindowRecord { folder: None, head: Vec::new(), layout: None };
        record::write(&windows, pid, start, &record).unwrap()
    };
    let (living, gone, read) = (write(start), write(start + 1), write(start + 2));
    let unfinished = windows.join(format!("{pid}-{}.tmp", start + 3));
    std::fs::write(&unfinished, "").unwrap();
    let mut setup = no_updates().apply(cx);
    setup.record = Some((read.clone(), record::read(&read).unwrap()));
    cx.executor().allow_parking();
    let variables = [("XDG_STATE_HOME", state.path().as_os_str())];
    cx.update(|cx| init_launched(cx, &[TKIND], &Choices::all_on(), &variables));

    cx.open_window(size(px(1280.), px(800.)), |window, cx| {
        let start: StartInstance = Rc::new(|_| Ok(()));
        let none = ProjectsSetup::none();
        let app = cx.new(|cx| AppWindow::from_prepared_launch(None, start, setup, none, window, cx));
        assert!(gone.exists(), "not on the UI thread");
        Root::new(app, window, cx)
    });
    cx.run_until_parked();

    assert_eq!([gone.exists(), unfinished.exists()], [false, false]);
    assert_eq!([living.exists(), read.exists()], [true, true]);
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
    for (first, second) in [(Some(root_a.clone()), Some(root_b.clone())), (Some(root_a), None), (None, Some(root_b))] {
        {
            let source =
                Arc::new(InjectedFacts { folder: folder.to_path_buf(), first: first.clone(), second: second.clone() });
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
