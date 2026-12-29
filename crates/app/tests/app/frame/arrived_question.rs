//! The question at the opening of a folder whose `.side` this installation does not know, and the notices of that
//! opening.

use ::frame::test_support::Origin;
use contract::{Component, TerminalInput, TerminalOpening, Tone, dispatch_pair};

use super::arrived::{ONE, listed, open, scratch_home};
use super::layout_keep_labels::{seed, seed_older};
use super::*;

const WITH_TERMINAL: &[Component] = &[file_tree_component::COMPONENT, terminal_component::COMPONENT];
const TITLE_END: &str = "?";
const USE: &str = "Use These Settings";
const STAY: &str = "Stay on Defaults";

impl Fixture {
    pub(super) fn arrived_lines(&self, cx: &mut TestAppContext) -> Option<Vec<String>> {
        cx.update(|cx| self.app.read(cx).arrived_question_lines(cx))
    }

    fn arrived_focus(&self, cx: &mut TestAppContext) -> Option<String> {
        cx.update_window(self.window.into(), |_, window, cx| self.app.read(cx).arrived_question_focus(window, cx))
            .unwrap()
    }

    /// The buttons take a press half a second after the question appeared.
    pub(super) fn wait_for_buttons(&self, cx: &mut TestAppContext) {
        self.advance(Duration::from_millis(600), cx);
    }

    pub(crate) fn press_button(&self, id: &'static str, cx: &mut TestAppContext) {
        self.wait_for_buttons(cx);
        self.click(id, cx);
        self.settle_layout(cx);
    }
}

pub(super) fn write_side(folder: &Path, name: &str, text: &str) -> PathBuf {
    let file = folder.join(".side").join(name);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, text).unwrap();
    file
}

/// A layout, the tree's one folder and a file that nothing reads, as a clone brings them.
fn clone_of_settings(folder: &Path) -> [PathBuf; 3] {
    std::fs::create_dir_all(folder.join("sub")).unwrap();
    std::fs::write(folder.join("sub/inner"), "").unwrap();
    [
        seed(folder, ONE),
        write_side(folder, "tree", "# tree\nformat = 1\nfolder = sub\n"),
        write_side(folder, "notes", "mine\n"),
    ]
}

fn contents(files: &[PathBuf]) -> Vec<Vec<u8>> {
    files.iter().map(|file| std::fs::read(file).unwrap()).collect()
}

pub(super) fn project_name(folder: &Path) -> String {
    folder.file_name().unwrap().to_string_lossy().into_owned()
}

/// The tree lists a folder's files off the UI thread.
fn shows_inner(app: &Fixture, cx: &mut TestAppContext) {
    app.wait_until("the folder's file", cx, |app, cx| app.tree_names(cx).iter().any(|name| name == "inner"));
}

// Breaks (bug): the question lists other files than arrived, or something acts or is written before the answer.
#[gpui_kit::test]
fn a_clone_is_asked_about_before_anything_acts(cx: &mut TestAppContext) {
    let (home, (_guard, folder)) = (scratch_home(), dir());
    let files = clone_of_settings(&folder);
    let before = contents(&files);

    let app = open(cx, home.path(), Some(&folder));

    let title = format!("Use the settings that arrived in {}{TITLE_END}", project_name(&folder));
    let lines = app.arrived_lines(cx).expect("a question");
    assert_eq!(
        lines,
        [
            title.as_str(),
            "Simple IDE on this computer does not know them. They may have come from git or a copy, or been changed \
             outside it.",
            "Panels and tabs .side/layout",
            "Open folders of the file tree .side/tree",
            "Not used by this version .side/notes",
            "They can change what keys do, what opens here and what the file tree hides, but cannot start a program.",
            "If you stay on the defaults, the files stay too, until a change of yours replaces one.",
            USE,
            STAY,
        ]
    );
    assert!(app.shows("header-name", cx));
    assert!(!app.has_tree(cx));
    assert!(app.tabs_by_panel(cx).is_empty());
    assert_eq!(contents(&files), before);
    assert_eq!(listed(home.path()), Vec::<PathBuf>::new());
}

// Breaks (bug): the accepted settings do not come, or are asked about again.
#[gpui_kit::test]
fn accepted_settings_come_and_stay_known(cx: &mut TestAppContext) {
    let (home, (_guard, folder)) = (scratch_home(), dir());
    clone_of_settings(&folder);
    let app = open(cx, home.path(), Some(&folder));

    app.press_button("arrived-use", cx);
    app.wait_until("the layout", cx, |app, cx| app.tabs_by_panel(cx) == [["one"]]);
    shows_inner(&app, cx);
    assert_eq!(app.arrived_lines(cx), None);
    assert_eq!(listed(home.path()), std::slice::from_ref(&folder));

    let again = open(cx, home.path(), Some(&folder));
    assert_eq!(again.arrived_lines(cx), None);
    assert_eq!(again.tabs_by_panel(cx), [["one"]]);
}

// Breaks (bug): refused settings act, are written over, are asked about again, or give way to the layout that an
// older build kept.
#[gpui_kit::test]
fn on_the_defaults_the_files_stay(cx: &mut TestAppContext) {
    let (home, (_guard, folder)) = (scratch_home(), dir());
    let files = clone_of_settings(&folder);
    let before = contents(&files);
    seed_older(home.path(), &folder, ONE);
    let app = open(cx, home.path(), Some(&folder));

    app.press_button("arrived-stay", cx);
    app.wait_until("the tree", cx, |app, cx| app.has_tree(cx));
    assert!(app.tabs_by_panel(cx).is_empty());
    assert!(!app.tree_names(cx).iter().any(|name| name == "inner"));
    assert_eq!(contents(&files), before);

    let again = open(cx, home.path(), Some(&folder));
    assert_eq!(again.arrived_lines(cx), None);
    assert!(again.tabs_by_panel(cx).is_empty());
    assert_eq!(contents(&files), before);
}

// Breaks (bug): the focus is left nowhere after the answer, and what is typed next is lost.
#[gpui_kit::test]
fn the_terminal_has_the_focus_after_the_answer(cx: &mut TestAppContext) {
    let (home, (_guard, folder)) = (scratch_home(), dir());
    write_side(&folder, "notes", "mine\n");
    let variables = [("HOME", home.path().as_os_str())];
    let setup = ProjectsSetup { places: Some(super::arrived::places(home.path())), ..ProjectsSetup::none() };
    let window = size(px(1280.), px(800.));
    let app = open_launched(cx, window, WITH_TERMINAL, &Choices::all_on(), &variables, "/bin/sh", setup, Some(&folder));
    app.settle_layout(cx);

    app.press_button("arrived-stay", cx);
    app.wait_until("the terminal", cx, |app, cx| app.terminal_focused(cx));
}

fn assert_still_asked(app: &Fixture, after: &str, cx: &mut TestAppContext) {
    app.settle_layout(cx);
    assert!(app.arrived_lines(cx).is_some(), "{after}: the question is gone");
    assert!(!app.has_tree(cx), "{after}: the project opened");
    assert!(app.alive(cx), "{after}: the window is gone");
}

// Breaks (bug): a word typed for the terminal, a second click of a double click or a click beside answers.
#[gpui_kit::test]
fn nothing_answers_by_accident(cx: &mut TestAppContext) {
    let (home, (_guard, folder)) = (scratch_home(), dir());
    seed(&folder, ONE);
    let app = open(cx, home.path(), Some(&folder));
    assert_eq!(app.arrived_focus(cx), None);

    app.advance(Duration::from_millis(100), cx);
    app.click("arrived-use", cx);
    assert_still_asked(&app, "an early press", cx);
    app.keys("tab", cx);
    app.press_enter(cx);
    assert_still_asked(&app, "an early Tab and Enter", cx);

    app.wait_for_buttons(cx);
    for key in ["enter", "space", "escape", "a", "ctrl-w"] {
        app.press_key(key, cx);
        assert_still_asked(&app, key, cx);
    }
    app.click_overlay(cx);
    assert_still_asked(&app, "a click beside", cx);
}

// Breaks (bug): a press that began while the buttons took none answers when it is let go after that.
#[gpui_kit::test]
fn a_press_that_began_too_early_answers_nothing(cx: &mut TestAppContext) {
    let (home, (_guard, folder)) = (scratch_home(), dir());
    seed(&folder, ONE);
    let app = open(cx, home.path(), Some(&folder));
    app.advance(Duration::from_millis(100), cx);
    let at = app.drag_bounds("arrived-use", cx).center();

    app.drag_press(at, cx);
    app.wait_for_buttons(cx);
    app.drag_release(at, cx);

    assert_still_asked(&app, "an early press let go late", cx);
}

fn shows_empty_work_area(app: &Fixture, cx: &mut TestAppContext) -> bool {
    let headline = app.shows("empty-headline", cx);
    assert_eq!(app.shows("kind-rkind", cx), headline, "the strip's icon and the empty state come together");
    headline
}

// Breaks (bug): the work area behind the question offers to open things, and what it opens comes before the answer.
#[gpui_kit::test]
fn the_work_area_is_empty_while_it_is_asked(cx: &mut TestAppContext) {
    let (home, (_guard, folder)) = (scratch_home(), dir());
    seed(&folder, ONE);
    let app = open(cx, home.path(), Some(&folder));
    assert!(!shows_empty_work_area(&app, cx));

    app.press_button("arrived-stay", cx);

    assert!(shows_empty_work_area(&app, cx));
}

// Breaks (bug): a key opens a terminal, and so starts a shell, before `.side` is judged.
#[gpui_kit::test]
fn a_key_opens_no_terminal_while_the_opening_waits(cx: &mut TestAppContext) {
    let (home, (_guard, folder)) = (scratch_home(), dir());
    write_side(&folder, "notes", "mine\n");
    let variables = [("HOME", home.path().as_os_str())];
    let setup = ProjectsSetup { places: Some(super::arrived::places(home.path())), ..ProjectsSetup::none() };
    let window = size(px(1280.), px(800.));
    let app = open_launched(cx, window, WITH_TERMINAL, &Choices::all_on(), &variables, "/bin/sh", setup, None);

    // In one update: the check has not run when the keys come.
    cx.update_window(app.window.into(), |_, window, cx| {
        app.app.update(cx, |app, cx| app.open_checked(folder.clone(), Origin::ByUser, cx));
        window.render_frame(cx);
        for key in ["ctrl-~", "ctrl-`"] {
            window.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
        }
    })
    .unwrap();
    app.settle_layout(cx);

    assert!(app.arrived_lines(cx).is_some());
    assert!(app.tabs_by_panel(cx).is_empty());
}

// Breaks (bug): a program starts a shell of the project behind its question.
#[gpui_kit::test]
fn no_terminal_opens_for_a_program_while_it_is_asked(cx: &mut TestAppContext) {
    let (home, (_guard, folder)) = (scratch_home(), dir());
    write_side(&folder, "notes", "mine\n");
    let variables = [("HOME", home.path().as_os_str())];
    let setup = ProjectsSetup { places: Some(super::arrived::places(home.path())), ..ProjectsSetup::none() };
    let window = size(px(1280.), px(800.));
    let app = open_launched(cx, window, WITH_TERMINAL, &Choices::all_on(), &variables, "/bin/sh", setup, Some(&folder));
    app.settle_layout(cx);
    let terminals = app.ports(cx).terminals;
    let (_issuer, permit) = dispatch_pair();
    let opening = TerminalOpening { folder, input: TerminalInput::Typed("true".into()), by: Some("codex".into()) };

    let opened = cx.update(|cx| terminals.open(opening, permit, cx).map(|_| ()));
    app.settle_layout(cx);

    assert!(opened.is_err());
    assert!(app.tabs_by_panel(cx).is_empty());
}

// Breaks (bug): Tab does not reach the buttons from left to right and round, or a focused button does not answer.
#[gpui_kit::test]
fn tab_goes_over_the_buttons_and_the_x(cx: &mut TestAppContext) {
    let (home, (_guard, folder)) = (scratch_home(), dir());
    seed(&folder, ONE);
    let app = open(cx, home.path(), Some(&folder));
    app.wait_for_buttons(cx);

    for expected in [USE, STAY, "close", USE, STAY] {
        app.keys("tab", cx);
        app.frame(cx);
        assert_eq!(app.arrived_focus(cx).as_deref(), Some(expected));
    }
    app.press_enter(cx);
    app.wait_until("the tree", cx, |app, cx| app.has_tree(cx));
    app.settle_layout(cx);

    assert_eq!(app.arrived_lines(cx), None);
    assert!(app.tabs_by_panel(cx).is_empty(), "the defaults");
}

// Breaks (bug): Tab, Enter does not answer "use".
#[gpui_kit::test]
fn one_tab_and_enter_accept(cx: &mut TestAppContext) {
    let (home, (_guard, folder)) = (scratch_home(), dir());
    seed(&folder, ONE);
    let app = open(cx, home.path(), Some(&folder));
    app.wait_for_buttons(cx);

    app.keys("tab", cx);
    app.press_enter(cx);

    app.wait_until("the layout", cx, |app, cx| app.tabs_by_panel(cx) == [["one"]]);
}

fn assert_asked_again(home: &Path, folder: &Path, cx: &mut TestAppContext) {
    let again = open(cx, home, Some(folder));
    assert!(again.arrived_lines(cx).is_some(), "a close was taken as an answer");
}

// Breaks (bug): the question is a dead end, or closing the window is taken as an answer.
#[gpui_kit::test]
fn the_x_closes_the_window_without_an_answer(cx: &mut TestAppContext) {
    let (home, (_guard, folder)) = (scratch_home(), dir());
    seed(&folder, ONE);
    let app = open(cx, home.path(), Some(&folder));
    app.wait_for_buttons(cx);

    cx.update_window(app.window.into(), |_, window, cx| window.click("arrived-close", cx)).unwrap();
    app.wait_closed(cx);

    assert_asked_again(home.path(), &folder, cx);
}

// Breaks (bug): the system's close is refused while the question is open.
#[gpui_kit::test]
fn the_systems_close_works_while_it_is_asked(cx: &mut TestAppContext) {
    let (home, (_guard, folder)) = (scratch_home(), dir());
    seed(&folder, ONE);
    let app = open(cx, home.path(), Some(&folder));

    app.system_close(cx);
    app.wait_closed(cx);

    assert_asked_again(home.path(), &folder, cx);
}

// Breaks (bug): the question of the folder that was left stays over the next one, and answers for it.
#[gpui_kit::test]
fn another_project_takes_the_question_away(cx: &mut TestAppContext) {
    let (home, (_guard, first), (_other, second)) = (scratch_home(), dir(), dir());
    seed(&first, ONE);
    let app = open(cx, home.path(), Some(&first));
    assert!(app.arrived_lines(cx).is_some());

    cx.update(|cx| app.app.update(cx, |app, cx| app.open_checked(second.clone(), Origin::ByUser, cx)));
    app.settle_layout(cx);

    assert_eq!(app.arrived_lines(cx), None);
    assert!(app.has_tree(cx));
    assert_eq!(listed(home.path()), [second]);
    assert!(!app.shows("arrived-use", cx), "the dialog is still drawn");
}

// Breaks (bug): a deleted layout is not told of, is told of twice, or the toast looks like an error.
#[gpui_kit::test]
fn deleted_settings_are_told_of_once(cx: &mut TestAppContext) {
    let (home, (_guard, folder)) = (scratch_home(), dir());
    let files = [seed(&folder, ONE), write_side(&folder, "keys", "format = 1\n")];
    accept(home.path(), &folder);
    files.iter().for_each(|file| std::fs::remove_file(file).unwrap());

    let app = open(cx, home.path(), Some(&folder));
    let told = format!("Settings of {} are gone: .side/keys and .side/layout were deleted.", project_name(&folder));
    let notices = cx.update(|cx| app.app.read(cx).shown_notices());
    let shown: Vec<_> = notices.iter().map(|notice| (notice.title.as_str(), notice.tone)).collect();
    assert_eq!(shown, [(told.as_str(), Tone::Warning)]);

    let again = open(cx, home.path(), Some(&folder));
    assert!(again.notices(cx).is_empty());
}

fn assert_one_notice(folder: &Path, expected: &str, cx: &mut TestAppContext) {
    let home = scratch_home();
    let app = open(cx, home.path(), Some(folder));
    assert_eq!(app.notices(cx), [expected]);
}

// Breaks (bug): a folder over a bound is left unchecked without a word.
#[gpui_kit::test]
fn a_passed_bound_is_told_of(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    for number in 0..201 {
        write_side(&folder, &format!("stray{number}"), "");
    }
    assert_one_notice(&folder, "Cannot check all files in .side: more than 200 files and folders.", cx);
}

// Breaks (bug): a file that cannot be read is passed over without a word.
#[cfg(unix)]
#[gpui_kit::test]
fn an_unreadable_entry_is_told_of(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;
    let (_guard, folder) = dir();
    let file = write_side(&folder, "old/notes", "mine\n");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
    assert_one_notice(&folder, "Cannot check .side/old/notes: permission denied.", cx);
}

// Breaks (bug): an answer that was not kept is used as if it were, or the question stays for ever.
#[gpui_kit::test]
fn an_answer_that_cannot_be_kept_ends_on_the_defaults(cx: &mut TestAppContext) {
    let (home, (_guard, folder)) = (scratch_home(), dir());
    let file = seed(&folder, ONE);
    let before = std::fs::read(&file).unwrap();
    let app = open(cx, home.path(), Some(&folder));
    // Without the key that signed them, the versions cannot be kept.
    std::fs::remove_dir_all(home.path().join(".simple-ide")).unwrap();

    app.press_button("arrived-use", cx);
    app.wait_until("the tree", cx, |app, cx| app.has_tree(cx));
    app.settle_layout(cx);

    assert_eq!(app.arrived_lines(cx), None);
    assert!(app.tabs_by_panel(cx).is_empty());
    assert_eq!(std::fs::read(&file).unwrap(), before);
    assert_eq!(listed(home.path()), Vec::<PathBuf>::new());
    let notices = app.notices(cx);
    assert!(matches!(&notices[..], [one] if one.starts_with("Cannot read the installation key ")), "{notices:?}");
}
