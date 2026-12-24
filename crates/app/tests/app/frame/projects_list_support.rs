//! What the start-screen list tests share: a list file made on a temporary place, windows of a given size,
//! the field's keys and the rectangles of the elements the screen names by id.
//!
//! The ids the list tests read: `project-search` (the field's whole box), `open-folder-primary` (the button),
//! `project-list-box`, `start-hint` (also on the hint of the screen without a list), `project-row-{i}` (the
//! row's band, i = index among the shown rows), `project-fill-{i}` (the drawn hover / highlight fill, present only while
//! row i is hovered or highlighted), `project-slider` (the slider's 10 px, present only while the rows overflow) and the
//! `project-clear` (the field's clear button).

use super::projects_support::{list_file, setup_with_read};
use crate::temp_home::temp_home_env;
use std::sync::OnceLock;

use super::*;
use gpui_kit::Bounds;
use ::frame::test_support::{LocalTime, ShownProject};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use workbench::places::Places;
use workbench::project_text::CivilTime;
use workbench::recent::Op;

/// Writes the list file: `entries` oldest first (each opening goes to the front), so the last is the top row.
pub(crate) fn seed(state: &Path, entries: &[(PathBuf, u64)]) {
    let places = Places::at(state);
    for (path, at) in entries {
        workbench::recent::update(&places, Op::Opened(path.clone(), *at), Instant::now() + Duration::from_secs(5))
            .unwrap();
    }
    assert!(list_file(state).exists());
}

/// `count` projects `p00`, `p01`, ... under a folder no test creates; `p00` is the most recent.
pub(crate) fn numbered(count: usize) -> Vec<(PathBuf, u64)> {
    (0..count).rev().map(|i| (PathBuf::from(format!("/srv/projects/p{i:02}")), 1_000 + (count - i) as u64)).collect()
}

/// A setup whose list `run` read from `state`, like a window that starts without a folder.
pub(crate) fn read_setup(state: &Path) -> ProjectsSetup {
    setup_with_read(state)
}

/// Opens a window of `window_size` the way `open_projects` does, with a start that records into `launched`.
pub(crate) fn open_project_window(
    cx: &mut TestAppContext,
    window_size: gpui_kit::Size<gpui_kit::Pixels>,
    arg: Option<&Path>,
    projects: ProjectsSetup,
) -> Fixture {
    cx.executor().allow_parking();
    let home_root = tempfile::tempdir().unwrap();
    cx.update(|cx| {
        init_launched(cx, simple_ide::COMPONENTS, &Choices::all_on(), &[("HOME", home().as_os_str())]);
        terminal_component::test_support::use_shell(cx, "/bin/sh");
        terminal_component::test_support::use_env(cx, &temp_home_env(home_root.path()));
    });
    let launched = Launched::default();
    let recorder = launched.clone();
    let start: StartInstance = Rc::new(move |folder| {
        recorder.borrow_mut().push(folder.to_path_buf());
        Ok(())
    });
    let setup = no_updates().apply(cx);
    let arg = arg.map(|p| p.as_os_str().to_owned());
    let mut content = None;
    let window = cx.open_window(window_size, |window, cx| {
        let app = cx.new(|cx| AppWindow::from_prepared_launch(arg, start, setup, projects, window, cx));
        content = Some(app.clone());
        Root::new(app, window, cx)
    });
    cx.run_until_parked();
    let fixture = Fixture { _home: home_root, window, app: content.unwrap(), launched };
    fixture.wait_for_shells(cx);
    fixture.frame(cx);
    fixture
}

pub(crate) fn open_1280(cx: &mut TestAppContext, projects: ProjectsSetup) -> Fixture {
    open_project_window(cx, size(px(1280.), px(800.)), None, projects)
}

/// A rectangle as (left, top, right, bottom).
pub(crate) type Edges = (f32, f32, f32, f32);

pub(crate) fn edges(bounds: Bounds<gpui_kit::Pixels>) -> Edges {
    (bounds.left().into(), bounds.top().into(), bounds.right().into(), bounds.bottom().into())
}

/// `actual` is `want` within half a pixel on every edge.
#[track_caller]
pub(crate) fn assert_edges(what: &str, actual: Edges, want: Edges) {
    let close = |a: f32, b: f32| (a - b).abs() <= 0.5;
    assert!(
        close(actual.0, want.0) && close(actual.1, want.1) && close(actual.2, want.2) && close(actual.3, want.3),
        "{what}: {actual:?}, want {want:?}"
    );
}

impl Fixture {
    /// Every element drawn with this id.
    pub(crate) fn all_edges(&self, id: &'static str, cx: &mut TestAppContext) -> Vec<Edges> {
        cx.update_window(self.window.into(), |_, window, _| window.find_all(id).iter().map(|found| edges(found.bounds())).collect())
            .unwrap()
    }

    pub(crate) fn edges_of(&self, id: impl Into<ElementId>, cx: &mut TestAppContext) -> Edges {
        edges(self.bounds_of(id, cx))
    }

    pub(crate) fn projects(&self, cx: &mut TestAppContext) -> Vec<ShownProject> {
        cx.update(|cx| self.app.read(cx).shown_projects(cx))
    }

    pub(crate) fn project_names(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.projects(cx).into_iter().map(|row| row.name).collect()
    }

    pub(crate) fn highlighted(&self, cx: &mut TestAppContext) -> Option<usize> {
        cx.update(|cx| self.app.read(cx).highlighted_project(cx))
    }

    pub(crate) fn search_text(&self, cx: &mut TestAppContext) -> String {
        cx.update(|cx| self.app.read(cx).project_search_text(cx))
    }

    pub(crate) fn field_focused(&self, cx: &mut TestAppContext) -> bool {
        cx.update_window(self.window.into(), |_, window, cx| self.app.read(cx).project_search_focused(window, cx)).unwrap()
    }

    pub(crate) fn clear_tooltip(&self, cx: &mut TestAppContext) -> Option<String> {
        cx.update(|cx| self.app.read(cx).clear_tooltip(cx))
    }

    pub(crate) fn no_match_line(&self, cx: &mut TestAppContext) -> Option<String> {
        cx.update(|cx| self.app.read(cx).no_match_line(cx))
    }

    pub(crate) fn button_focused(&self, cx: &mut TestAppContext) -> bool {
        cx.update_window(self.window.into(), |_, window, cx| self.app.read(cx).open_folder_button_has_focus(window))
            .unwrap()
    }

    /// A click in the field, then the text typed into it: the field must take the focus from the click.
    pub(crate) fn search_for(&self, text: &str, cx: &mut TestAppContext) {
        self.click("project-search", cx);
        self.type_text(text, cx);
    }

    pub(crate) fn type_text(&self, text: &str, cx: &mut TestAppContext) {
        cx.update_window(self.window.into(), |_, window, cx| window.input(text, cx)).unwrap();
        cx.run_until_parked();
    }

    /// Exactly one frame, as the next one the window would draw.
    pub(crate) fn one_frame(&self, cx: &mut TestAppContext) {
        cx.update_window(self.window.into(), |_, window, cx| window.render_frame(cx)).unwrap();
    }

    /// A press and release of the left button at `at` (window coordinates), no element named.
    pub(crate) fn press_at(&self, at: (f32, f32), cx: &mut TestAppContext) {
        let mut pointer = VisualTestContext::from_window(self.window.into(), cx);
        let at = point(px(at.0), px(at.1));
        pointer.simulate_mouse_move(at, None, Modifiers::default());
        pointer.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        pointer.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        pointer.run_until_parked();
        self.frame(cx);
    }

    pub(crate) fn move_pointer_to(&self, at: (f32, f32), cx: &mut TestAppContext) {
        cx.update_window(self.window.into(), |_, window, cx| {
            window.simulate_mouse_move(point(px(at.0), px(at.1)), cx);
        })
        .unwrap();
        self.frame(cx);
    }

    pub(crate) fn scroll_list(&self, lines: f32, cx: &mut TestAppContext) {
        cx.update_window(self.window.into(), |_, window, cx| {
            window.scroll("project-list-box", ScrollDelta::Lines(point(0., lines)), cx)
        })
        .unwrap();
        self.frame(cx);
    }
}

/// A conversion that knows a few instants and counts its calls; `now` is what `clock` says.
pub(crate) struct FixedZone {
    pub(crate) known: Vec<(u64, CivilTime)>,
    /// What any other instant is.
    pub(crate) fallback: Option<CivilTime>,
    pub(crate) calls: Arc<AtomicUsize>,
}

impl LocalTime for FixedZone {
    fn civil(&self, unix_seconds: u64) -> CivilTime {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let named = self.known.iter().find(|(at, _)| *at == unix_seconds).map(|(_, civil)| *civil);
        named.or(self.fallback).expect("an instant the test did not name")
    }
}

/// A clock that says `at` and counts its calls.
pub(crate) fn counting_clock(at: u64, calls: &Arc<AtomicUsize>) -> Arc<dyn Fn() -> u64 + Send + Sync> {
    let calls = calls.clone();
    Arc::new(move || {
        calls.fetch_add(1, Ordering::SeqCst);
        at
    })
}

/// The checks the window made, in order, answered by the real one.
pub(crate) type Seen = Arc<Mutex<Vec<PathBuf>>>;

pub(crate) fn recording_check() -> (Seen, ::frame::test_support::CheckFolder) {
    let seen = Seen::default();
    let record = seen.clone();
    let check: ::frame::test_support::CheckFolder = Arc::new(move |path: &Path| {
        record.lock().unwrap().push(path.to_path_buf());
        workbench::check_folder(path)
    });
    (seen, check)
}

/// The `HOME` of the windows `open_project_window` opens: one folder of the test run.
pub(crate) fn home() -> PathBuf {
    static HOME: OnceLock<PathBuf> = OnceLock::new();
    HOME.get_or_init(|| tempfile::tempdir().expect("home folder").keep()).clone()
}

/// A check that finds every folder (a row whose folder is missing is muted and shows its reason instead of
/// its time, so a test of the time words or colours lists folders that "are there").
pub(crate) fn every_folder_is_there() -> ::frame::test_support::CheckFolder {
    Arc::new(|path: &Path| Ok(path.to_path_buf()))
}
