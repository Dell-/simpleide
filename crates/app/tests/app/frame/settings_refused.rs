//! What the page of keyboard shortcuts says of a file that is not used, and the way back it offers.

use std::fs;

use ::frame::test_support::{open_row_focus, settings_focus};
use gpui_kit::TestAppContext;
use workbench::places::Places;
use workbench::signed::{self, Answer};

use super::project_keys::{activate, buttons, lines};
use super::settings_change::HEAD;
use super::settings_project::{EVERY, GLOBAL_SIDE, PROJECT_SIDE, Sides};
use super::shortcuts::TEXTS;
use super::*;

const ASK: &str = "settings-ask-again";
const ASK_LINE: &str = "Ask Again…";
const WARNING_SIGN: &str = "settings-grey-warning";
const PROJECT_ROW: &str = "settings-row-open-project";
const KEYS_REFUSED: &str = "Shortcuts that arrived in project are not used. A change here replaces their file.";
const KEYS_REFUSED_NARROW: &str = "Arrived shortcuts are not used.";
const OTHER_REFUSED: &str = "Settings that arrived in project are not used. Its shortcuts are not among them.";
const OTHER_REFUSED_NARROW: &str = "Other arrived settings are not used.";
const USE: &str = "Use These Settings";
const STAY: &str = "Stay on Defaults";

/// A file of `.side` as it stands at the opening, and what the user answered about it.
type Arrived = (&'static str, &'static str, Answer);

const REFUSED_KEYS: Arrived = ("keys", "linux.open-project = f9\n", Answer::Defaults);
const REFUSED_TREE: Arrived = ("tree", "", Answer::Defaults);
const DAMAGED_KEYS: Arrived = ("keys", "this is no line\n", Answer::Accept);

fn on_project(cx: &mut TestAppContext, files: &[Arrived]) -> Sides {
    let sides = Sides::open_with(cx, TEXTS, "", files);
    sides.choose(PROJECT_SIDE, cx);
    sides.kept.page.app.settle_layout(cx);
    sides
}

impl Sides {
    /// The grey line, then the button's label where there is one.
    fn grey(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.side(cx).split_off(2)
    }

    fn focused(&self, cx: &mut TestAppContext) -> String {
        let window = self.kept.page.app.window.into();
        let focus = cx.update_window(window, |_, window, cx| settings_focus(window, cx)).unwrap();
        focus.unwrap_or_default()
    }

    fn drawn(&self, id: &'static str, cx: &mut TestAppContext) -> bool {
        self.kept.page.app.placed(&[id.into()], cx).is_some()
    }

    fn ask_again(&self, cx: &mut TestAppContext) {
        self.kept.page.app.clicked(ASK, cx);
        self.kept.page.app.settle_layout(cx);
    }

    /// As another window's "Use These Settings" accepts what this one stays on the defaults for.
    fn accept_elsewhere(&self) {
        let places = Places::at(&self.state);
        let refused = signed::look(&places, &self.folder).unwrap().refused;
        signed::answer(&places, &self.folder, &refused, Answer::Accept).unwrap();
    }

    fn unreadable(&self, used: &str) -> String {
        let file = self.folder.join(".side/keys");
        format!("Cannot read {}: line 3 is not valid. The {used} keys are used.", file.display())
    }
}

/// `words`: the line wide and narrow; `None`: the reason of the unreadable file, one text for both.
fn the_grey_line_says_what_is_not_used(cx: &mut TestAppContext, files: &[Arrived], words: Option<(&str, &str)>) {
    let sides = on_project(cx, files);
    let app = &sides.kept.page.app;
    let unreadable = sides.unreadable("global");
    let (wide, narrow) = words.unwrap_or((&unreadable, &unreadable));
    let with = |sentence: &str| [sentence.to_owned(), ASK_LINE.to_owned()];
    assert_eq!(sides.grey(cx), with(wide));
    assert_eq!(sides.drawn(WARNING_SIGN, cx), words.is_none(), "{wide}");
    app.resize(991., 800., cx);
    assert_eq!(sides.grey(cx), with(narrow));
    app.resize(640., 400., cx);
    assert_eq!(sides.grey(cx), with(narrow), "a fault stays in a low window");
    assert!(sides.drawn(ASK, cx));
    app.resize(1280., 800., cx);
    sides.choose(GLOBAL_SIDE, cx);
    assert_eq!(sides.grey(cx), [EVERY]);
    assert!(!sides.drawn(ASK, cx));
}

// Break (bug): a refusal with no way back, a reason that is not told, or the line on the wrong side. The next two too.
#[gpui_kit::test]
fn the_grey_line_of_project_says_that_its_keys_are_refused(cx: &mut TestAppContext) {
    the_grey_line_says_what_is_not_used(cx, &[REFUSED_KEYS], Some((KEYS_REFUSED, KEYS_REFUSED_NARROW)));
}

#[gpui_kit::test]
fn the_grey_line_of_project_says_that_other_settings_are_refused(cx: &mut TestAppContext) {
    the_grey_line_says_what_is_not_used(cx, &[REFUSED_TREE], Some((OTHER_REFUSED, OTHER_REFUSED_NARROW)));
}

#[gpui_kit::test]
fn an_unreadable_file_comes_before_what_else_is_refused(cx: &mut TestAppContext) {
    the_grey_line_says_what_is_not_used(cx, &[DAMAGED_KEYS, REFUSED_TREE], None);
}

// Break (bug): the reason of a damaged file is told only in a toast behind the window, or it offers a question with
// nothing to ask about.
#[gpui_kit::test]
fn a_file_that_cannot_be_read_is_told_on_its_side(cx: &mut TestAppContext) {
    let sides = on_project(cx, &[DAMAGED_KEYS]);
    assert_eq!(sides.grey(cx), [sides.unreadable("global")]);
    assert!(sides.drawn(WARNING_SIGN, cx));
    sides.choose(GLOBAL_SIDE, cx);
    assert_eq!(sides.grey(cx), [EVERY]);
}

#[gpui_kit::test]
fn an_unreadable_file_of_the_user_is_told_on_global(cx: &mut TestAppContext) {
    let sides = Sides::open_with(cx, TEXTS, "this is no line\n", &[]);
    // The state folder is the window's HOME.
    assert_eq!(sides.grey(cx), ["Cannot read ~/keys: line 3 is not valid. The default keys are used."]);
    assert!(sides.drawn(WARNING_SIGN, cx));
}

// Break (bug): the way back answers by itself, writes over the refused file, loses the focus or leaves the page as it
// was.
#[gpui_kit::test]
fn ask_again_asks_with_two_buttons_and_the_page_follows_the_answer(cx: &mut TestAppContext) {
    let sides = on_project(cx, &[REFUSED_KEYS]);
    let app = &sides.kept.page.app;
    let off = [
        "Show Changed (0) | Show Changed: nothing is changed",
        "Reset All to Global… | Reset All to Global: \
                nothing is changed",
    ];
    assert_eq!(sides.kept.page.controls(cx), off);
    assert!(!sides.drawn("settings-dim", cx));

    sides.ask_again(cx);
    assert_eq!(buttons(app, cx), [USE, STAY]);
    assert!(sides.drawn("settings-dim", cx));
    sides.kept.page.press("escape", cx);
    assert_eq!(buttons(app, cx), [USE, STAY], "still asked");

    app.press_button("arrived-stay", cx);
    assert_eq!(app.arrived_lines(cx), None);
    assert!(!sides.drawn("settings-dim", cx));
    assert_eq!(sides.grey(cx), [KEYS_REFUSED, ASK_LINE]);
    assert_eq!(sides.focused(cx), "Ask Again");
    assert_eq!(lines(&sides.folder), ["linux.open-project = f9"]);
    assert!(app.line("Open Project…", cx).starts_with("Open Project… | Ctrl+R"));

    sides.ask_again(cx);
    app.press_button("arrived-use", cx);
    assert_eq!(sides.grey(cx).len(), 1, "no button");
    assert!(sides.grey(cx)[0].starts_with("Only in project, "), "{:?}", sides.grey(cx));
    assert!(app.line("Open Project…", cx).starts_with("Open Project… | F9"));
    assert_eq!(sides.focused(cx), "Project");
}

// Break (bug): a press that needs no question leaves the button, or the focus on nothing.
#[gpui_kit::test]
fn ask_again_with_nothing_refused_any_more_draws_the_usual_line(cx: &mut TestAppContext) {
    let sides = on_project(cx, &[REFUSED_KEYS]);
    sides.accept_elsewhere();

    sides.ask_again(cx);

    assert_eq!(sides.kept.page.app.arrived_lines(cx), None);
    assert_eq!(sides.grey(cx).len(), 1);
    assert_eq!(sides.focused(cx), "Project");
}

// Break (bug): the button cannot be reached by the keyboard, or stands elsewhere in the order.
#[gpui_kit::test]
fn ask_again_is_between_reset_all_and_the_rows(cx: &mut TestAppContext) {
    let sides = on_project(cx, &[REFUSED_KEYS]);
    let page = &sides.kept.page;
    // From the search field: the left list, Global, Project; Show Changed and Reset All are off and take no focus.
    page.press("tab tab tab", cx);
    assert_eq!(sides.focused(cx), "Project");
    for width in [1280., 800.] {
        page.app.resize(width, 800., cx);
        page.press("tab", cx);
        assert_eq!(sides.focused(cx), "Ask Again", "{width}");
        page.press("shift-tab", cx);
        assert_eq!(sides.focused(cx), "Project", "{width}");
    }
    page.press("tab tab", cx);
    assert_eq!(sides.focused(cx), "Open Project…");
}

// Break (bug): after "Stay on Defaults" in the question over Settings the page goes on as if the keys were used.
#[gpui_kit::test]
fn a_stay_over_a_change_shows_the_refusal_at_once(cx: &mut TestAppContext) {
    let sides = on_project(cx, &[("keys", "linux.open-folder = f9\n", Answer::Accept)]);
    let app = &sides.kept.page.app;
    fs::write(sides.folder.join(".side/keys"), format!("{HEAD}linux.open-folder = f10\n")).unwrap();

    sides.give(PROJECT_ROW, "f12", cx);
    assert_eq!(buttons(app, cx), ["Restore Settings", USE, STAY]);
    assert_eq!(sides.kept.page.said(cx), ["“Open Project…” is now F12 in project."], "no failed write is told");
    app.press_button("arrived-stay", cx);

    assert_eq!(sides.grey(cx), [KEYS_REFUSED, ASK_LINE]);
    assert_eq!(lines(&sides.folder), ["linux.open-folder = f10"]);
}

// Break (bug): another window's answer shows only after the page is opened again.
#[gpui_kit::test]
fn the_grey_line_follows_an_activation(cx: &mut TestAppContext) {
    let sides = on_project(cx, &[REFUSED_KEYS]);
    assert_eq!(sides.grey(cx), [KEYS_REFUSED, ASK_LINE]);
    sides.accept_elsewhere();

    activate(&sides.kept.page.app, cx);

    assert_eq!(sides.grey(cx).len(), 1);
}

// Break (bug): the look fails behind the dimming and the button seems dead.
#[cfg(unix)]
#[gpui_kit::test]
fn a_look_that_fails_is_told_in_the_bottom_line(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;
    let sides = on_project(cx, &[REFUSED_KEYS]);
    let records = sides.state.join("signed");
    fs::set_permissions(&records, fs::Permissions::from_mode(0o000)).unwrap();

    sides.ask_again(cx);
    fs::set_permissions(&records, fs::Permissions::from_mode(0o700)).unwrap();

    let said = sides.kept.page.said(cx);
    assert!(said[0].starts_with("Cannot read the list of known settings "), "{said:?}");
    assert_eq!(sides.kept.page.app.arrived_lines(cx), None);
}

// Break (bug): a look that fails takes away the way back from the change made before it.
#[cfg(unix)]
#[gpui_kit::test]
fn a_look_that_fails_leaves_the_last_change_its_undo(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;
    let sides = on_project(cx, &[REFUSED_TREE]);
    let page = &sides.kept.page;
    page.click_cell(PROJECT_ROW, cx);
    page.press("f9", cx);
    page.click_in(PROJECT_ROW, "settings-save", cx);
    // The write has to end while the records can still be read.
    cx.run_until_parked();
    assert!(page.controls(cx).contains(&"Undo".to_owned()), "{:?}", page.controls(cx));
    let records = sides.state.join("signed");
    fs::set_permissions(&records, fs::Permissions::from_mode(0o000)).unwrap();

    sides.ask_again(cx);
    fs::set_permissions(&records, fs::Permissions::from_mode(0o700)).unwrap();

    let said = page.said(cx);
    assert!(said[0].starts_with("Cannot read the list of known settings "), "{said:?}");
    assert!(page.controls(cx).contains(&"Undo".to_owned()), "{:?}", page.controls(cx));
    assert!(page.app.placed(&["settings-undo".into()], cx).is_some(), "the Undo is drawn");
}

// Break (bug): a key goes on to a project whose settings are no longer used.
#[cfg(unix)]
#[gpui_kit::test]
fn the_page_returns_to_global_when_the_projects_settings_turn_not_used(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;
    let sides = on_project(cx, &[("keys", "linux.open-folder = f9\n", Answer::Accept)]);
    fs::write(sides.folder.join(".side/keys"), format!("{HEAD}linux.open-folder = f10\n")).unwrap();
    sides.give(PROJECT_ROW, "f12", cx);
    // An answer is noted under this lock.
    fs::set_permissions(sides.state.join("signed.lock"), fs::Permissions::from_mode(0o000)).unwrap();

    sides.kept.page.app.press_button("arrived-stay", cx);

    let off = ["Global | on", "Project | Project: settings kept in projects are not used and not saved", EVERY];
    assert_eq!(sides.side(cx), off);
}

// Break (bug): a tall open row keeps the focused control out of view.
#[gpui_kit::test]
fn tab_brings_the_focused_control_of_a_tall_row_into_view(cx: &mut TestAppContext) {
    let sides = Sides::open(cx, TEXTS, "", "");
    let page = &sides.kept.page;
    page.app.resize(640., 300., cx);
    page.app.typed("open project", cx);
    page.click_cell(PROJECT_ROW, cx);
    page.press("ctrl-o", cx);
    let top = |id: gpui_kit::ElementId, cx: &mut TestAppContext| {
        page.app.placed(&[PROJECT_ROW.into(), id], cx).expect("drawn").top()
    };
    let list = page.app.placed(&["settings-rows".into()], cx).expect("the rows");
    assert!(top(("settings-key", 0usize).into(), cx) < list.top(), "the box starts above the list");
    let mut seen = Vec::new();
    for _ in 0..6 {
        page.press("tab", cx);
        page.app.frame(cx);
        let focus = cx.update_window(page.app.window.into(), |_, window, cx| open_row_focus(window, cx)).unwrap();
        let focus = focus.expect("a stop of the row");
        let id: gpui_kit::ElementId = match focus.as_str() {
            "Ctrl+O" => ("settings-key", 0usize).into(),
            "Remove Ctrl+O" => ("settings-remove", 0usize).into(),
            "Add Key" => "settings-add".into(),
            "Save" => "settings-move".into(),
            "Press Another Key" => "settings-again".into(),
            "Cancel" => "settings-cancel".into(),
            other => panic!("{other}"),
        };
        let control = page.app.placed(&[PROJECT_ROW.into(), id], cx).expect("the control");
        let list = page.app.placed(&["settings-rows".into()], cx).expect("the rows");
        assert!(control.top() >= list.top() && control.bottom() <= list.bottom(), "{focus}: {control:?} in {list:?}");
        seen.push(focus);
    }
    assert!(seen.contains(&"Ctrl+O".to_owned()), "{seen:?}");
}

// Break (bug): the sentence that a low window does not draw is nowhere to be read.
#[gpui_kit::test]
fn a_low_window_keeps_the_usual_sentence_on_the_chosen_side(cx: &mut TestAppContext) {
    let sides = Sides::open(cx, TEXTS, "", "");
    sides.kept.page.app.resize(1280., 499., cx);
    assert_eq!(sides.side(cx), [format!("Global | on | {EVERY}"), "Project: project".to_owned()]);
    sides.choose(PROJECT_SIDE, cx);
    let only = "Project: project | on | Only in project, before the global keys. Kept in its .side/keys for everyone \
                who uses the project on Linux.";
    assert_eq!(sides.side(cx), ["Global", only]);
}
