//! `simple-ide <file>`: the file opens in the window of its project, and a new window opens the project first.

use super::process_init::window_only;
use ::frame::registry::Launch;

use super::*;

const COMPONENTS: &[contract::Component] = &[file_tree_component::COMPONENT, editor_component::COMPONENT];

struct AppHome(PathBuf);

impl contract::LaunchFacts for AppHome {
    fn helper(&self, _: &str) -> PathBuf {
        PathBuf::new()
    }

    fn app_home(&self) -> Result<PathBuf, String> {
        Ok(self.0.clone())
    }
}

fn started_with(home: &Path, argument: &Path, cx: &mut TestAppContext) -> Fixture {
    cx.executor().allow_parking();
    let launch = Launch::prepare(COMPONENTS, &Choices::all_on(), Arc::new(AppHome(home.to_path_buf()))).unwrap();
    cx.update(|cx| ::frame::test_support::init_prepared(cx, None, &launch));
    window_only(cx, Some(argument))
}

// Breaks (bug): a file opened from outside starts a window without a project, and the window that has
// its project open does not show it; or a closed window still takes files.
#[gpui_kit::test]
fn a_file_opens_in_the_window_of_its_project(cx: &mut TestAppContext) {
    let ((_home, home), (_guard, folder)) = (dir(), dir());
    std::fs::write(folder.join("a.txt"), "first\n").unwrap();
    std::fs::write(folder.join("b.txt"), "second\n").unwrap();
    let windows = home.join(window_link::FOLDER);

    let app = started_with(&home, &folder.join("a.txt"), cx);
    app.wait_for_editor_text("first\n", cx);
    assert_eq!(app.folder(cx), Some(folder.clone()));
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));

    app.wait_until("the listener", cx, |_, _| std::fs::read_dir(&windows).is_ok_and(|files| files.count() == 1));
    assert!(window_link::open(&windows, &folder.join("b.txt")));
    app.wait_for_editor_text("second\n", cx);

    cx.update_window(app.window.into(), |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();
    assert!(!window_link::open(&windows, &folder.join("a.txt")));
    assert_eq!(std::fs::read_dir(&windows).unwrap().count(), 0);
}
