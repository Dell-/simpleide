//! What the shortcuts page needs of the window around the question about arrived settings, and the question over
//! the Settings window.

use std::cell::RefCell;
use std::fs;
use std::rc::Rc;

use ::frame::test_support::{SideSettled, open_settings, settings_lines};
use contract::{FileRequest, Opening};
use gpui_kit::Action as _;
use workbench::shortcuts::Level;
use workbench::signed::Answer;

use super::arrived::{ONE, places, scratch_home};
use super::layout_keep_labels::seed;
use super::project_keys::{Disk, activate, buttons, change_project, changed_over_a_pull, in_window, lines, write_keys};
use super::shortcuts::InWindow;
use super::shortcuts::changes::{change, given};
use super::*;

const STAY: &str = "Stay on Defaults";

/// A window on a project whose key the user stays on the defaults for; the global key acts.
fn refused(disk: &Disk, cx: &mut TestAppContext) -> (PathBuf, Fixture) {
    disk.write_global("linux.probe-window = f6\n");
    let folder = disk.project("project");
    write_keys(&folder, "linux.probe-window = f9\n");
    answer_side(&disk.state(), &folder, Answer::Defaults);
    let app = disk.window(&folder, cx);
    (folder, app)
}

fn asking(app: &Fixture, cx: &mut TestAppContext) -> bool {
    cx.update(|cx| app.app.read(cx).is_asking_arrived())
}

/// Asks as the page's button does.
fn ask(app: &Fixture, cx: &mut TestAppContext) {
    cx.update(|cx| app.app.update(cx, |app, cx| app.ask_refused(|_, _| {}, cx)));
    app.settle_layout(cx);
}

/// What the page finds at each signal: whether a question is open, and the keys bound in the window then.
type Heard = Rc<RefCell<Vec<(bool, Vec<String>)>>>;

fn listen(app: &Fixture, cx: &mut TestAppContext) -> Heard {
    let heard = Heard::default();
    let into = heard.clone();
    cx.update(|cx| {
        cx.subscribe(&app.app, move |app, _: &SideSettled, cx| {
            let keymap = cx.key_bindings();
            let keymap = keymap.borrow();
            let bound = keymap.bindings().filter(|binding| binding.action().name() == InWindow.name());
            let keys = bound
                .flat_map(|binding| binding.keystrokes().iter().map(|key| key.unparse(gpui_kit::OperatingSystem::Mac)))
                .collect();
            into.borrow_mut().push((app.read(cx).is_asking_arrived(), keys));
        })
        .detach();
    });
    heard
}

fn last(heard: &Heard) -> Option<(bool, Vec<String>)> {
    heard.borrow().last().cloned()
}

fn said(key: &str) -> Option<(bool, Vec<String>)> {
    Some((false, vec![key.to_string()]))
}

// Breaks (bug): the page is not dimmed under the question, or keeps its old grey line after "Use", or reads the keys
// before the accepted ones are in force.
#[gpui_kit::test]
fn the_page_hears_of_an_answer_once_the_keys_are_in_force(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = disk.start(cx);
    let (_, app) = refused(&disk, cx);
    assert!(!asking(&app, cx));
    ask(&app, cx);
    assert!(asking(&app, cx));
    let heard = listen(&app, cx);

    app.press_button("arrived-use", cx);

    assert!(!asking(&app, cx));
    assert_eq!(last(&heard), said("f9"));
}

// Breaks (bug): "Stay on Defaults" makes `keys` refused and the page shows no grey line for it.
#[gpui_kit::test]
fn the_page_hears_of_a_stay_in_both_questions(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = disk.start(cx);
    let (_, app) = changed_over_a_pull(&disk, cx);
    assert!(asking(&app, cx));
    let heard = listen(&app, cx);

    app.press_button("arrived-stay", cx);
    assert_eq!(last(&heard), said("f6"));

    ask(&app, cx);
    heard.borrow_mut().clear();
    app.press_button("arrived-stay", cx);
    assert_eq!(last(&heard), said("f6"));
}

// Breaks (bug): the folder goes, the question with it, and the page stays dimmed.
#[gpui_kit::test]
fn the_page_hears_of_a_question_that_goes_with_its_folder(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = disk.start(cx);
    let (folder, app) = refused(&disk, cx);
    app.wait_for_files("listing", cx, |app, cx| app.has_tree(cx));
    ask(&app, cx);
    let heard = listen(&app, cx);

    fs::rename(&folder, folder.with_file_name("moved")).unwrap();
    app.wait_for_files("gone", cx, |app, cx| app.is_gone(cx));

    assert_eq!(last(&heard), said("f6"));
}

// Breaks (bug): an answer that could not be kept drops the project's keys and the page is not told.
#[cfg(unix)]
#[gpui_kit::test]
fn the_page_hears_of_an_answer_that_cannot_be_kept(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;

    let disk = Disk::new();
    let _home = disk.start(cx);
    let (_, app) = refused(&disk, cx);
    ask(&app, cx);
    // An answer is noted under this lock; the records stay readable.
    fs::set_permissions(disk.state().join("signed.lock"), fs::Permissions::from_mode(0o000)).unwrap();
    let heard = listen(&app, cx);

    app.press_button("arrived-use", cx);

    assert_eq!(last(&heard), said("f6"));
}

// Breaks (bug): a second press puts a second question over the first, and one of them stays for ever.
#[gpui_kit::test]
fn a_second_press_asks_no_second_question(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = disk.start(cx);
    let (_, app) = refused(&disk, cx);
    ask(&app, cx);
    ask(&app, cx);

    app.press_button("arrived-stay", cx);

    assert!(!asking(&app, cx));
    assert!(!app.shows("arrived-stay", cx), "a second question was under the first");
}

// Breaks (bug): a press during an opening asks about the folder that is not judged yet, and the dialog of the
// opening then takes its place, leaving one that no button answers.
#[gpui_kit::test]
fn nothing_is_asked_of_a_folder_that_is_still_opening(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = disk.start(cx);
    let second = disk.project("second");
    write_keys(&second, "linux.probe-window = f11\n");
    answer_side(&disk.state(), &second, Answer::Defaults);
    let (_, app) = refused(&disk, cx);
    let told = Rc::new(RefCell::new(Vec::new()));
    let (looked, asked) = (told.clone(), told.clone());

    cx.update(|cx| {
        app.app.update(cx, |app, cx| {
            app.open_checked(second.clone(), ::frame::test_support::Origin::ByUser, cx);
            app.look_refused(move |_, _| looked.borrow_mut().push("looked"), cx);
            app.ask_refused(move |_, _| asked.borrow_mut().push("asked"), cx);
        })
    });
    app.settle_layout(cx);

    assert_eq!(app.arrived_lines(cx), None);
    assert!(told.borrow().is_empty(), "{:?}", told.borrow());
}

// Breaks (bug): a file that a program opens behind the question writes over the refused layout before the user
// answers, so that "Use These Settings" accepts a file that is gone.
#[gpui_kit::test]
fn a_refused_layout_is_not_written_over_while_it_is_asked_about(cx: &mut TestAppContext) {
    for (answer, written) in [("arrived-stay", true), ("arrived-use", false)] {
        let (home, (_guard, folder)) = (scratch_home(), dir());
        let file = seed(&folder, ONE);
        fs::write(folder.join("a.txt"), "one").unwrap();
        let before = fs::read(&file).unwrap();
        answer_side(&home.path().join(".simple-ide"), &folder, Answer::Defaults);
        let variables = [("HOME", home.path().as_os_str())];
        let setup = ProjectsSetup { places: Some(places(home.path())), ..ProjectsSetup::none() };
        let window = size(px(1280.), px(800.));
        let parts = &[file_tree_component::COMPONENT, editor_component::COMPONENT];
        let app = open_launched(cx, window, parts, &Choices::all_on(), &variables, "/bin/sh", setup, Some(&folder));
        app.settle_layout(cx);
        ask(&app, cx);

        let ports = app.ports(cx);
        let request = FileRequest { path: folder.join("a.txt"), at: None, opening: Opening::Keep };
        cx.update(|cx| (ports.open_file)(request, cx));
        app.wait_until("the file's tab", cx, |app, cx| app.tabs_by_panel(cx) == [["a.txt"]]);
        app.settle_layout(cx);
        assert_eq!(fs::read(&file).unwrap(), before, "{answer}: while asked");

        app.press_button(answer, cx);
        assert_eq!(fs::read(&file).unwrap() != before, written, "{answer}");
    }
}

// Breaks (bug): a question about the refused keys alone holds the layout too, so that a window closed with the
// question open forgets a tab that was opened behind it.
#[gpui_kit::test]
fn a_layout_that_is_not_asked_about_is_written_behind_the_question(cx: &mut TestAppContext) {
    let (home, (_guard, folder)) = (scratch_home(), dir());
    let file = seed(&folder, ONE);
    fs::write(folder.join("a.txt"), "one").unwrap();
    accept(home.path(), &folder);
    write_keys(&folder, "linux.open-folder = f9\n");
    answer_side(&home.path().join(".simple-ide"), &folder, Answer::Defaults);
    let variables = [("HOME", home.path().as_os_str())];
    let setup = ProjectsSetup { places: Some(places(home.path())), ..ProjectsSetup::none() };
    let window = size(px(1280.), px(800.));
    let parts = &[file_tree_component::COMPONENT, editor_component::COMPONENT];
    let app = open_launched(cx, window, parts, &Choices::all_on(), &variables, "/bin/sh", setup, Some(&folder));
    app.settle_layout(cx);
    ask(&app, cx);
    assert!(asking(&app, cx));
    let before = fs::read_to_string(&file).unwrap();
    assert!(!before.contains("a.txt"), "{before}");

    let ports = app.ports(cx);
    let request = FileRequest { path: folder.join("a.txt"), at: None, opening: Opening::Keep };
    cx.update(|cx| (ports.open_file)(request, cx));
    app.wait_until("the file's tab", cx, |app, cx| app.tabs_by_panel(cx) == [["a.txt"]]);
    app.settle_layout(cx);

    assert!(asking(&app, cx));
    let after = fs::read_to_string(&file).unwrap();
    assert!(after.contains("a.txt"), "{after}");
}

// Breaks (bug): a change that no question could be asked about, with a close being asked, stays unwritten until
// another change.
#[gpui_kit::test]
fn an_activation_writes_a_change_that_waits_with_no_question(cx: &mut TestAppContext) {
    let (home, (_guard, folder)) = (scratch_home(), dir());
    let known = "linux.open-folder = f9\n";
    write_keys(&folder, known);
    accept(home.path(), &folder);
    let variables = [("HOME", home.path().as_os_str())];
    let setup = ProjectsSetup { places: Some(places(home.path())), ..ProjectsSetup::none() };
    let window = size(px(1280.), px(800.));
    let parts = super::close_support::SCRIPT_ONLY;
    let app = open_launched(cx, window, parts, &Choices::all_on(), &variables, "/bin/sh", setup, Some(&folder));
    app.settle_layout(cx);
    super::close_support::script(1).answer(super::close_support::busy("sleep"));
    write_keys(&folder, "linux.open-folder = f10\n");

    change(Level::Project, given("open-project", "f12"), cx);
    app.system_close(cx);
    app.settle_layout(cx);
    app.wait_window_question(cx);
    assert_eq!(app.arrived_lines(cx), None);
    assert_eq!(lines(&folder), ["linux.open-folder = f10"], "the change waits");
    write_keys(&folder, known);
    activate(&app, cx);

    assert_eq!(app.arrived_lines(cx), None);
    assert_eq!(lines(&folder), ["linux.open-folder = f9", "linux.open-project = f12"]);
}

// Breaks (bug): the question comes up under the Settings window, where no press reaches it, or its answer closes
// Settings.
#[gpui_kit::test]
fn both_questions_are_answered_over_the_settings_window(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = disk.start(cx);
    disk.write_global("linux.probe-window = f6\n");
    let folder = disk.known("project", "linux.probe-window = f9\n");
    let app = disk.window(&folder, cx);
    let settings = |app: &Fixture, cx: &mut TestAppContext| {
        cx.update_window(app.window.into(), |_, window, cx| settings_lines(window, cx).is_some()).unwrap()
    };
    cx.update_window(app.window.into(), |_, window, cx| open_settings(window, cx)).unwrap();
    app.frame(cx);
    write_keys(&folder, "linux.probe-window = f10\n");

    change_project(&app, "probe-tree-row", "f12", cx);
    assert_eq!(buttons(&app, cx), ["Restore Settings", "Use These Settings", STAY]);
    app.press_button("arrived-stay", cx);
    assert_eq!((app.arrived_lines(cx), settings(&app, cx)), (None, true));

    ask(&app, cx);
    app.press_button("arrived-use", cx);
    assert_eq!((app.arrived_lines(cx), settings(&app, cx)), (None, true));
    assert_eq!(in_window(cx), ["f10"]);
}
