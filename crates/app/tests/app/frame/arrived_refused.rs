//! The question about the settings the user stays on the defaults for, asked again from the Project side of the
//! shortcuts page: the calls are the page's own.

use std::cell::{Cell, RefCell};
use std::fs;
use std::rc::Rc;

use ::frame::test_support::Origin;
use workbench::signed::Answer;

use super::arrived::{ONE, open, records, scratch_home};
use super::arrived_question::{project_name, write_side};
use super::layout_keep_labels::seed;
use super::project_keys::{Disk, buttons, change_project, in_window, lines, open_in_place, write_keys};
use super::*;

const USE: &str = "Use These Settings";
const STAY: &str = "Stay on Defaults";

/// A window on a project whose key the user stays on the defaults for; the global key acts.
fn refused(disk: &Disk, cx: &mut TestAppContext) -> (PathBuf, Fixture) {
    disk.write_global("linux.probe-window = f6\n");
    let folder = disk.project("project");
    write_keys(&folder, "linux.probe-window = f9\n");
    answer_side(&disk.state(), &folder, Answer::Defaults);
    let app = disk.window(&folder, cx);
    assert_eq!(app.arrived_lines(cx), None);
    assert_eq!(in_window(cx), ["f6"]);
    (folder, app)
}

/// The names of the refused files as the page is told them.
fn looked(app: &Fixture, cx: &mut TestAppContext) -> Option<Vec<String>> {
    let told = Rc::new(RefCell::new(None));
    let into = told.clone();
    cx.update(|cx| {
        app.app.update(cx, |app, cx| {
            let then = move |versions: workbench::signed::Versions, _: &mut gpui_kit::App| {
                *into.borrow_mut() = Some(versions.files().map(|(_, name)| name.to_string()).collect());
            };
            app.look_refused(then, cx);
        })
    });
    app.settle_layout(cx);
    told.take()
}

/// Asks as the page's button does; the count says how often the page was told that it is answered.
fn ask(app: &Fixture, cx: &mut TestAppContext) -> Rc<Cell<u32>> {
    let told = Rc::new(Cell::new(0));
    let into = told.clone();
    cx.update(|cx| app.app.update(cx, |app, cx| app.ask_refused(move |_, _| into.set(into.get() + 1), cx)));
    app.settle_layout(cx);
    told
}

// Breaks (bug): the page has no grey line for what is refused, or shows one where nothing is.
#[gpui_kit::test]
fn the_page_is_told_what_is_refused(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = disk.start(cx);
    let (_, app) = refused(&disk, cx);
    assert_eq!(looked(&app, cx), Some(vec!["keys".to_string()]));

    let known = disk.known("known", "linux.probe-window = f9\n");
    open_in_place(&app, &known, cx);
    app.settle_layout(cx);
    assert_eq!(looked(&app, cx), Some(Vec::new()));
}

// Breaks (bug): the way back asks with a third button, answers by itself, or Escape answers.
#[gpui_kit::test]
fn the_refused_files_are_asked_about_with_two_buttons(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = disk.start(cx);
    let (folder, app) = refused(&disk, cx);
    write_side(&folder, "notes", "mine\n");
    answer_side(&disk.state(), &folder, Answer::Defaults);

    let told = ask(&app, cx);

    let lines_shown = app.arrived_lines(cx).expect("a question");
    assert_eq!(lines_shown[0], format!("Use the settings that arrived in {}?", project_name(&folder)));
    assert!(lines_shown.contains(&"Keyboard shortcuts .side/keys".to_string()), "{lines_shown:?}");
    assert!(lines_shown.contains(&"Not used by this version .side/notes".to_string()), "{lines_shown:?}");
    assert_eq!(buttons(&app, cx), [USE, STAY]);
    assert!(!app.shows("arrived-close", cx), "no x in an open project");

    app.wait_for_buttons(cx);
    app.press_key("escape", cx);
    assert!(app.arrived_lines(cx).is_some(), "Escape chooses nothing");
    assert_eq!((in_window(cx), told.get()), (vec!["f6".to_string()], 0));
}

// Breaks (bug): the accepted keys wait for the next opening, the file is written over, or the page is not told.
#[gpui_kit::test]
fn used_refused_keys_act_at_once(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = disk.start(cx);
    let (folder, app) = refused(&disk, cx);
    let told = ask(&app, cx);

    app.press_button("arrived-use", cx);

    assert_eq!(in_window(cx), ["f9"]);
    assert_eq!(lines(&folder), ["linux.probe-window = f9"]);
    assert_eq!(told.get(), 1);
    assert_eq!(looked(&app, cx), Some(Vec::new()));
}

// Breaks (bug): staying on the defaults writes something, forgets the refusal, or the page is not told.
#[gpui_kit::test]
fn staying_on_the_defaults_writes_nothing(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = disk.start(cx);
    let (folder, app) = refused(&disk, cx);
    let told = ask(&app, cx);
    let before = records(disk.home.path());

    app.press_button("arrived-stay", cx);

    assert_eq!(app.arrived_lines(cx), None);
    assert_eq!((in_window(cx), told.get()), (vec!["f6".to_string()], 1));
    assert_eq!(records(disk.home.path()), before);
    assert_eq!(lines(&folder), ["linux.probe-window = f9"]);
    assert_eq!(looked(&app, cx), Some(vec!["keys".to_string()]));
}

// Breaks (bug): a change that found the file changed while this question stood waits for the next activation.
#[gpui_kit::test]
fn a_change_that_waited_behind_the_question_is_asked_about_after_stay(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = disk.start(cx);
    let (folder, app) = refused(&disk, cx);
    ask(&app, cx);
    write_keys(&folder, "linux.probe-window = f10\n");
    change_project(&app, "probe-tree-row", "f12", cx);

    app.press_button("arrived-stay", cx);

    assert_eq!(buttons(&app, cx), ["Restore Settings", USE, STAY]);
}

// Breaks (bug): the accepted layout is applied under the user's hands, or the window writes over it.
#[gpui_kit::test]
fn a_used_refused_layout_shows_at_the_next_opening(cx: &mut TestAppContext) {
    let (home, (_guard, folder)) = (scratch_home(), dir());
    let file = seed(&folder, ONE);
    let kept = fs::read(&file).unwrap();
    answer_side(&home.path().join(".simple-ide"), &folder, Answer::Defaults);
    let app = open(cx, home.path(), Some(&folder));
    ask(&app, cx);

    app.press_button("arrived-use", cx);
    let shown = app.tabs_by_panel(cx);
    app.add("rkind", cx);

    assert!(shown.is_empty(), "{shown:?}");
    assert_eq!(fs::read(&file).unwrap(), kept);
}

// Breaks (bug): there is nothing left to ask about and the page waits for an answer that never comes.
#[gpui_kit::test]
fn with_nothing_refused_the_page_is_told_at_once(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = disk.start(cx);
    let folder = disk.known("project", "linux.probe-window = f9\n");
    let app = disk.window(&folder, cx);

    let told = ask(&app, cx);

    assert_eq!((app.arrived_lines(cx), told.get()), (None, 1));
}

// Breaks (bug): an answer about one folder reaches the page after another one was opened.
#[gpui_kit::test]
fn an_answer_after_the_folder_changed_does_nothing(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = disk.start(cx);
    let second = disk.project("second");
    let (_, app) = refused(&disk, cx);
    let told = ask(&app, cx);
    app.wait_for_buttons(cx);

    cx.update_window(app.window.into(), |_, window, cx| {
        window.click("arrived-use", cx);
        app.app.update(cx, |app, cx| app.open_checked(second.clone(), Origin::ByUser, cx));
    })
    .unwrap();
    app.settle_layout(cx);
    assert_eq!(told.get(), 0, "while the answer was kept");

    // Other bytes than the first project's, which the answer above may have signed.
    let third = disk.project("third");
    write_keys(&third, "linux.probe-window = f11\n");
    answer_side(&disk.state(), &third, Answer::Defaults);
    open_in_place(&app, &third, cx);
    app.settle_layout(cx);
    let told = ask(&app, cx);
    open_in_place(&app, &second, cx);
    app.settle_layout(cx);
    assert_eq!((app.arrived_lines(cx), told.get()), (None, 0), "while the question was open");
}
