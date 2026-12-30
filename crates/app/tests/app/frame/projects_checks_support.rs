//! What the tests of the recent projects' rows share: folders on a temporary place, a list file of them, and injected
//! checks that count their calls and can be held until the test lets them go (a check that never returns).

use super::projects_list_support::*;
use super::*;
use ::frame::test_support::{CheckFolder, ShownProject};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use workbench::FolderError;

/// The muted colour of a row's name and path (fg.muted), a literal of the look.
pub(crate) const MUTED: u32 = 0x9da0a8;

/// Makes the folders `names` under `root`, writes the list file with them (the first name the top row) and returns the
/// paths in that order.
pub(crate) fn listed(root: &Path, state: &Path, names: &[&str]) -> Vec<PathBuf> {
    let paths: Vec<PathBuf> = names.iter().map(|name| root.join(name)).collect();
    for path in &paths {
        std::fs::create_dir_all(path).unwrap();
    }
    let oldest_first: Vec<(PathBuf, u64)> =
        paths.iter().rev().enumerate().map(|(i, path)| (path.clone(), 1_000 + i as u64)).collect();
    seed(state, &oldest_first);
    paths
}

pub(crate) fn muted(row: &ShownProject) -> bool {
    row.warning && row.name_color == MUTED && row.path_color == MUTED
}

impl Fixture {
    pub(crate) fn shown_row(&self, name: &str, cx: &mut TestAppContext) -> ShownProject {
        self.projects(cx).into_iter().find(|row| row.name == name).unwrap_or_else(|| panic!("no row {name}"))
    }

    pub(crate) fn wait_muted(&self, name: &str, muted_now: bool, cx: &mut TestAppContext) {
        let name = name.to_string();
        self.wait_until(&format!("row {name} muted = {muted_now}"), cx, move |app, cx| muted(&app.shown_row(&name, cx)) == muted_now);
    }

    pub(crate) fn index_of(&self, name: &str, cx: &mut TestAppContext) -> usize {
        self.project_names(cx).iter().position(|n| n == name).unwrap()
    }

    pub(crate) fn click_row(&self, name: &str, cx: &mut TestAppContext) {
        let index = self.index_of(name, cx);
        self.click(format!("project-row-{index}"), cx);
    }

    /// The window loses the focus and gets it back.
    pub(crate) fn refocus(&self, cx: &mut TestAppContext) {
        cx.update_window(self.window.into(), |_, window, _| window.activate_window()).unwrap();
        cx.run_until_parked();
        VisualTestContext::from_window(self.window.into(), cx).deactivate_window();
        cx.run_until_parked();
        cx.update_window(self.window.into(), |_, window, _| window.activate_window()).unwrap();
        self.frame(cx);
    }

    /// A key typed into the field must reach it while every check of `probe` is still held: had one run on the window's
    /// thread, it would have ended (by its own 30 s) before the key.
    pub(crate) fn answers_a_key_while_held(&self, probe: &Probe, cx: &mut TestAppContext) {
        self.click("project-search", cx);
        self.type_text("z", cx);
        self.one_frame(cx);
        assert_eq!(self.search_text(cx), "z", "the key reached the field");
        assert_eq!(probe.finished(), 0, "the window waited for a check");
        self.click("project-clear", cx);
    }
}

/// What an injected check does with a path, given the number of earlier calls for that path.
pub(crate) type Then = Arc<dyn Fn(&Path, usize) -> Result<PathBuf, FolderError> + Send + Sync>;

/// An injected check: records its calls, holds the paths in `held` (none listed = every path) until `release`, then
/// answers with `then`. Held calls end by themselves after 30 s, so a failing test leaves no thread behind.
#[derive(Clone)]
pub(crate) struct Probe {
    calls: Arc<Mutex<Vec<PathBuf>>>,
    finished: Arc<AtomicUsize>,
    held: Option<Vec<PathBuf>>,
    released: Arc<AtomicBool>,
}

impl Probe {
    /// Answers every path with the real check at once.
    pub(crate) fn real() -> Self {
        Probe { calls: Arc::default(), finished: Arc::default(), held: None, released: Arc::new(true.into()) }
    }

    /// Holds the calls for `paths` (all paths when empty) until `release`.
    pub(crate) fn holding(paths: Vec<PathBuf>) -> Self {
        Probe { held: Some(paths), released: Arc::new(false.into()), ..Probe::real() }
    }

    pub(crate) fn release(&self) {
        self.released.store(true, Ordering::SeqCst);
    }

    pub(crate) fn calls_for(&self, path: &Path) -> usize {
        self.calls.lock().unwrap().iter().filter(|p| p.as_path() == path).count()
    }

    pub(crate) fn total(&self) -> usize {
        self.calls.lock().unwrap().len()
    }

    /// Calls that have returned (or panicked out).
    pub(crate) fn finished(&self) -> usize {
        self.finished.load(Ordering::SeqCst)
    }

    pub(crate) fn check(&self) -> CheckFolder {
        self.check_with(Arc::new(|path, _| workbench::check_folder(path)))
    }

    pub(crate) fn check_with(&self, then: Then) -> CheckFolder {
        let probe = self.clone();
        Arc::new(move |path: &Path| {
            let number = {
                let mut calls = probe.calls.lock().unwrap();
                calls.push(path.to_path_buf());
                calls.iter().filter(|p| p.as_path() == path).count() - 1
            };
            let hold = probe.held.as_ref().is_some_and(|paths| paths.is_empty() || paths.iter().any(|p| p == path));
            let started = Instant::now();
            while hold && !probe.released.load(Ordering::SeqCst) && started.elapsed() < Duration::from_secs(30) {
                std::thread::sleep(Duration::from_millis(5));
            }
            struct Count(Arc<AtomicUsize>);
            impl Drop for Count {
                fn drop(&mut self) {
                    self.0.fetch_add(1, Ordering::SeqCst);
                }
            }
            let _count = Count(probe.finished.clone());
            then(path, number)
        })
    }
}

/// Lets the held checks go when the test ends, by passing or by panicking.
pub(crate) struct ReleaseAtEnd(pub(crate) Probe);

impl Drop for ReleaseAtEnd {
    fn drop(&mut self) {
        self.0.release();
    }
}

/// A setup that reads the list in `state` and checks with `check`.
pub(crate) fn with_check(state: &Path, check: CheckFolder) -> ProjectsSetup {
    let mut projects = read_setup(state);
    projects.check = check;
    projects
}
