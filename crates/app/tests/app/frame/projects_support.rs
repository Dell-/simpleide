//! What the projects tests share: a window on a temporary place, and the list file read from the outside.

use crate::temp_home::temp_home_env;
use super::*;
use ::frame::test_support::{DrawnNotice, Origin};
use workbench::places::Places;

/// The time every recorded opening gets.
pub(crate) const NOW: u64 = 1_700_000_000;

pub(crate) const CANNOT_READ_LIST: &str = "Cannot read the recent projects list";
pub(crate) const CANNOT_SAVE_LIST: &str = "Cannot save the recent projects list";
pub(crate) const GARBAGE: &[u8] = b"this is no list\n\xff\xfe\n";

/// A setup on `state` (a folder that may not exist yet) with a fixed clock; the caller sets the rest.
pub(crate) fn setup(state: &Path, origin: Origin) -> ProjectsSetup {
    ProjectsSetup {
        places: Some(Places::at(state)),
        origin,
        clock: std::sync::Arc::new(|| NOW),
        ..ProjectsSetup::none()
    }
}

/// A setup the way `run` makes it for a window with no folder: the list is read before the window opens.
pub(crate) fn setup_with_read(state: &Path) -> ProjectsSetup {
    let mut projects = setup(state, Origin::ByUser);
    projects.list_read_in_run = Some(workbench::recent::load(&list_file(state)));
    projects
}

pub(crate) fn list_file(state: &Path) -> PathBuf {
    state.join("recent-projects")
}

/// The paths in the list file, most recent first, read from outside the window.
pub(crate) fn entries(state: &Path) -> Vec<PathBuf> {
    workbench::recent::load(&list_file(state)).0.entries().iter().map(|entry| entry.path.clone()).collect()
}

pub(crate) fn bytes(state: &Path) -> Option<Vec<u8>> {
    std::fs::read(list_file(state)).ok()
}

/// The kept copies of an unreadable list in `state`.
pub(crate) fn kept_copies(state: &Path) -> Vec<PathBuf> {
    let Ok(read) = std::fs::read_dir(state) else { return Vec::new() };
    let mut found: Vec<PathBuf> = read
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.file_name().unwrap().to_string_lossy().starts_with("recent-projects.unreadable-"))
        .collect();
    found.sort();
    found
}

/// `open_updating` with a places setup and the way new instances start.
pub(crate) fn open_projects(
    cx: &mut TestAppContext,
    folder_arg: Option<&Path>,
    projects: ProjectsSetup,
    start: StartInstance,
) -> Fixture {
    cx.executor().allow_parking();
    let home_root = tempfile::tempdir().unwrap();
    cx.update(|cx| {
        ::frame::test_support::init_with_probe(
            cx, None, simple_ide::COMPONENTS, &Choices::all_on(), crate::frame::test_facts(&[]),
        );
        terminal_component::test_support::use_shell(cx, "/bin/sh");
        terminal_component::test_support::use_env(cx, &temp_home_env(home_root.path()));
    });
    let setup = no_updates().apply(cx);
    let arg = folder_arg.map(|p| p.as_os_str().to_owned());
    let mut content = None;
    let window = cx.open_window(size(px(1280.), px(800.)), |window, cx| {
        let app = cx.new(|cx| AppWindow::from_prepared_launch(arg, start, setup, projects, window, cx));
        content = Some(app.clone());
        Root::new(app, window, cx)
    });
    cx.run_until_parked();
    let fixture = Fixture { _home: home_root, window, app: content.unwrap(), launched: Launched::default() };
    fixture.wait_for_shells(cx);
    fixture.frame(cx);
    fixture
}

/// A start that succeeds and is not looked at.
pub(crate) fn starts_fine() -> StartInstance {
    Rc::new(|_| Ok(()))
}

pub(crate) fn open_in(cx: &mut TestAppContext, arg: Option<&Path>, projects: ProjectsSetup) -> Fixture {
    open_projects(cx, arg, projects, starts_fine())
}

impl Fixture {
    /// The no-folder screen's button, then the dialog's answer.
    pub(crate) fn pick_first(&self, folder: &Path, cx: &mut TestAppContext) {
        self.click("open-folder-primary", cx);
        self.choose(folder, cx);
    }

    /// The window takes `folder` as an open does, in one synchronous call.
    pub(crate) fn take(&self, folder: &Path, origin: Origin, cx: &mut TestAppContext) {
        let folder = folder.to_path_buf();
        cx.update(|cx| self.app.update(cx, |app, cx| app.open_checked(folder, origin, cx)));
        cx.run_until_parked();
    }

    /// Waits until the list file holds exactly `paths`.
    pub(crate) fn wait_for_list(&self, state: &Path, paths: &[&Path], cx: &mut TestAppContext) {
        let want: Vec<PathBuf> = paths.iter().map(|p| p.to_path_buf()).collect();
        self.wait_until(&format!("the list {want:?}"), cx, |_, _| entries(state) == want);
    }

    /// Time for anything the window would still do in the background; a bug that records late is caught too.
    pub(crate) fn settle(&self, cx: &mut TestAppContext) {
        for _ in 0..4 {
            cx.run_until_parked();
            self.frame(cx);
            std::thread::sleep(Duration::from_millis(40));
        }
    }

    pub(crate) fn details(&self, cx: &mut TestAppContext) -> Vec<String> {
        cx.update(|cx| self.app.read(cx).notice_details())
    }

    pub(crate) fn drawn(&self, cx: &mut TestAppContext) -> Vec<DrawnNotice> {
        cx.update_window(self.window.into(), |_, window, cx| self.app.read(cx).notice_drawn(window)).unwrap()
    }

    pub(crate) fn rows(&self, cx: &mut TestAppContext) -> usize {
        cx.update(|cx| self.app.read(cx).recent_row_count(cx))
    }

    pub(crate) fn changed(&self, cx: &mut TestAppContext) -> usize {
        cx.update(|cx| self.app.read(cx).recent_changed_count(cx))
    }

    /// How many notices have a title starting with `prefix`.
    pub(crate) fn notices_with(&self, prefix: &str, cx: &mut TestAppContext) -> usize {
        self.notices(cx).iter().filter(|title| title.starts_with(prefix)).count()
    }
}
