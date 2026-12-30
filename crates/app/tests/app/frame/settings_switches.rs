//! The switches of the page Components: what a click saves, what the page then shows, and what stays as it is.

use std::cell::RefCell;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ::frame::test_support::{ProjectsSetup, bottom_line, component_switches, open_settings, settings_side};
use component_set::Choices;
use contract::Component;
use gpui_kit::{
    AppContext as _, KeyDownEvent, KeyUpEvent, Keystroke, SharedString, TestAppContext, VisualTestContext, px, size,
};
use workbench::components_file;

use super::part_rows::{HOST, ICONS, TERMINAL, TREE, adds, part};
use super::settings_components::{NAV, PARTS, lines};
use super::support::{Fixture, open_launched};
use crate::components::updates::update_popover::shell_pid;

pub(super) const AT_REST: &str = "A switch acts after a restart.";

/// A window of a user with a scratch home, with Settings at the page Components.
pub(super) fn page_of(cx: &mut TestAppContext, parts: &'static [Component], folder: Option<&Path>) -> (tempfile::TempDir, Fixture) {
    let home = tempfile::tempdir().unwrap();
    let app = shown_at(cx, home.path(), parts, folder);
    (home, app)
}

fn shown_at(cx: &mut TestAppContext, home: &Path, parts: &'static [Component], folder: Option<&Path>) -> Fixture {
    let variables = [("HOME", home.as_os_str())];
    let window = size(px(1280.), px(800.));
    let projects = ProjectsSetup::none();
    let app = open_launched(cx, window, parts, &Choices::all_on(), &variables, "/bin/sh", projects, folder);
    cx.update_window(app.window.into(), |_, window, cx| open_settings(window, cx)).unwrap();
    app.frame(cx);
    press(&app, NAV, cx);
    app
}

pub(super) fn press(app: &Fixture, id: impl Into<SharedString>, cx: &mut TestAppContext) {
    app.click(id.into(), cx);
    cx.run_until_parked();
    app.frame(cx);
}

pub(super) fn flip(app: &Fixture, part: &str, cx: &mut TestAppContext) {
    press(app, format!("components-switch-{part}"), cx);
}

/// A click and its frame, with the write that it asks for not yet run.
pub(super) fn click(app: &Fixture, part: &str, cx: &mut TestAppContext) {
    let id = SharedString::from(format!("components-switch-{part}"));
    cx.update_window(app.window.into(), |_, window, cx| {
        use gpui_kit::test::TestWindowExt as _;
        window.click(id, cx);
        window.render_frame(cx);
    })
    .unwrap();
}

/// The key's repeat while it is held, and its release.
pub(super) fn held(app: &Fixture, key: &'static str, cx: &mut TestAppContext) {
    let keystroke = Keystroke::parse(key).unwrap();
    let mut window = VisualTestContext::from_window(app.window.into(), cx);
    window.simulate_event(KeyDownEvent { keystroke: keystroke.clone(), is_held: true, prefer_character_input: false });
    window.simulate_event(KeyUpEvent { keystroke });
    window.run_until_parked();
    app.frame(cx);
}

pub(super) fn keys(app: &Fixture, keys: &str, cx: &mut TestAppContext) {
    cx.simulate_keystrokes(app.window.into(), keys);
    cx.run_until_parked();
    app.frame(cx);
}

pub(super) fn switches(app: &Fixture, cx: &mut TestAppContext) -> Vec<String> {
    cx.update_window(app.window.into(), |_, window, cx| component_switches(window, cx)).unwrap()
}

pub(super) fn said(app: &Fixture, cx: &mut TestAppContext) -> Vec<String> {
    cx.update_window(app.window.into(), |_, window, cx| bottom_line(window, cx)).unwrap()
}

pub(super) fn file_in(home: &Path) -> PathBuf {
    let app_home = home.join(".simple-ide");
    fs::create_dir_all(&app_home).unwrap();
    components_file::path(&app_home)
}

pub(super) const UNTOUCHED: [&str; 4] = ["Background terminals on", "File tree disabled", "Icons on", "Terminal on"];

// Break (bug): a click writes nothing or more than the clicked part, the rows do not show what a restart changes, or a
// second click does not take it back.
#[gpui_kit::test]
fn a_switch_saves_the_clicked_part_and_marks_what_a_restart_changes(cx: &mut TestAppContext) {
    let (home, app) = page_of(cx, PARTS, None);
    let file = file_in(home.path());
    assert_eq!(switches(&app, cx), UNTOUCHED);
    assert_eq!(said(&app, cx), [AT_REST]);
    let grey = cx.update_window(app.window.into(), |_, window, cx| settings_side(window, cx)).unwrap();
    assert_eq!(
        grey.last().map(String::as_str),
        Some("A switch is saved at once and acts after a restart. The window itself and Settings are always on.")
    );

    flip(&app, "icons", cx);
    assert_eq!(fs::read_to_string(&file).unwrap(), "format = 1\nicons = off\n");
    assert_eq!(switches(&app, cx), ["Background terminals on", "File tree disabled", "Icons off changed", "Terminal on"]);
    assert_eq!(lines(&app, cx)[2], "Icons | On now, off after restart");
    assert_eq!(lines(&app, cx).len(), 4);

    flip(&app, "icons", cx);
    assert_eq!(fs::read_to_string(&file).unwrap(), "format = 1\n");
    assert_eq!(switches(&app, cx), UNTOUCHED);
}

// Break (bug): a second click before the first is saved asks for the same value again, or the writes land in another
// order.
#[gpui_kit::test]
fn quick_clicks_land_in_their_order(cx: &mut TestAppContext) {
    let (home, app) = page_of(cx, PARTS, None);
    click(&app, "icons", cx);
    click(&app, "terminal-host", cx);
    click(&app, "icons", cx);
    cx.run_until_parked();
    assert_eq!(fs::read_to_string(file_in(home.path())).unwrap(), "format = 1\nterminal-host = off\n");
}

// Break (bug): Space does not turn the switch of the keyboard's row, or turns the switch of a part that cannot run.
#[gpui_kit::test]
fn space_turns_the_switch_of_the_row_and_a_part_that_cannot_run_has_none_to_turn(cx: &mut TestAppContext) {
    let (home, app) = page_of(cx, PARTS, None);
    let file = file_in(home.path());
    app.click("settings-search", cx);
    keys(&app, "tab tab down space", cx);
    flip(&app, "tree", cx);
    assert!(!file.exists(), "File tree cannot run");
    assert_eq!(lines(&app, cx).len(), 4);
    keys(&app, "down space", cx);
    assert_eq!(fs::read_to_string(&file).unwrap(), "format = 1\nicons = off\n");
}

// Break (bug): a held key saves the switch or opens the row once per repeat, and where it ends is chance.
#[gpui_kit::test]
fn a_held_key_turns_no_switch_and_opens_no_row(cx: &mut TestAppContext) {
    let (home, app) = page_of(cx, PARTS, None);
    app.click("settings-search", cx);
    keys(&app, "tab tab down down", cx);
    held(&app, "space", cx);
    held(&app, "enter", cx);
    assert!(!file_in(home.path()).exists());
    assert_eq!(lines(&app, cx).len(), 4);
}

// Break (bug): a click is drawn only once its write is on disk, so a second one takes the choice back unseen; or a
// switch that was not saved stays as clicked, or the line does not name the file and the reason.
#[gpui_kit::test]
fn a_switch_that_cannot_be_saved_goes_back_and_says_why(cx: &mut TestAppContext) {
    let (home, app) = page_of(cx, PARTS, None);
    let lock = File::create(file_in(home.path()).with_file_name("components.lock")).unwrap();
    lock.lock().unwrap();
    click(&app, "icons", cx);
    assert_eq!(switches(&app, cx)[2], "Icons off changed");
    cx.run_until_parked();
    app.frame(cx);
    assert_eq!(switches(&app, cx), UNTOUCHED);
    let said = said(&app, cx).join(" ");
    assert!(said.starts_with("Cannot save ~/.simple-ide/components: "), "{said}");
}

// Break (bug, the choice is lost in silence): the window, and with it the process, goes before the click is written.
#[gpui_kit::test(iterations = 20)]
fn a_close_waits_for_the_switch_clicked_before_it(cx: &mut TestAppContext) {
    let (home, app) = page_of(cx, PARTS, None);
    let file = file_in(home.path());
    let at_close = Rc::new(RefCell::new(None));
    let (seen, read) = (at_close.clone(), file.clone());
    cx.update(|cx| cx.on_window_closed(move |_, _| *seen.borrow_mut() = Some(fs::read_to_string(&read).ok())).detach());
    let lock = File::create(file.with_file_name("components.lock")).unwrap();
    lock.lock().unwrap();
    click(&app, "icons", cx);
    drop(lock);
    app.system_close(cx);
    app.wait_closed(cx);
    assert_eq!(at_close.take(), Some(Some("format = 1\nicons = off\n".to_string())));
}

// Break (bug): a file that cannot be read shows as all on without a word, or is set aside without one.
#[gpui_kit::test]
fn an_unreadable_file_is_said_and_so_is_where_a_switch_keeps_it(cx: &mut TestAppContext) {
    let (home, app) = page_of(cx, PARTS, None);
    let file = file_in(home.path());
    fs::write(&file, "format = 9\nterminal = off\n").unwrap();
    press(&app, "settings-nav-page-shortcuts", cx);
    press(&app, NAV, cx);
    assert_eq!(said(&app, cx), ["Cannot read ~/.simple-ide/components: made by a newer version."]);

    flip(&app, "icons", cx);
    let names = fs::read_dir(file.parent().unwrap()).unwrap().map(|entry| entry.unwrap().file_name());
    let kept: Vec<_> = names.filter(|name| name.to_string_lossy().starts_with("components.unreadable-")).collect();
    let [kept] = &kept[..] else { panic!("one kept file: {kept:?}") };
    let kept = kept.to_string_lossy();
    assert_eq!(said(&app, cx), [format!("All other switches are on again. The old file is kept as {kept}.")]);
}

// Break (bug): a read asked for after a switch wipes what the switch has to say.
#[gpui_kit::test]
fn what_a_switch_has_to_say_outlives_a_read_asked_for_after_it(cx: &mut TestAppContext) {
    let (home, app) = page_of(cx, PARTS, None);
    let lock = File::create(file_in(home.path()).with_file_name("components.lock")).unwrap();
    lock.lock().unwrap();
    cx.update_window(app.window.into(), |_, window, cx| {
        use gpui_kit::test::TestWindowExt as _;
        for id in ["components-switch-icons", "settings-nav-page-shortcuts", NAV] {
            window.click(SharedString::from(id), cx);
            window.render_frame(cx);
        }
    })
    .unwrap();
    cx.run_until_parked();
    app.frame(cx);
    let said = said(&app, cx).join(" ");
    assert!(said.starts_with("Cannot save ~/.simple-ide/components: "), "{said}");
}

// Break (bug): a folder for the program's own files that is refused shows every switch on and says nothing.
#[gpui_kit::test]
fn a_refused_folder_is_said_when_the_page_is_shown(cx: &mut TestAppContext) {
    let home = tempfile::tempdir().unwrap();
    fs::write(home.path().join(".simple-ide"), "").unwrap();
    let app = shown_at(cx, home.path(), PARTS, None);
    let said = said(&app, cx).join(" ");
    assert!(said.starts_with("Cannot save the component settings: "), "{said}");
}

// Break (bug): a change made by another window is not seen when the page is shown again.
#[gpui_kit::test]
fn the_file_is_read_again_when_the_page_is_shown(cx: &mut TestAppContext) {
    let (home, app) = page_of(cx, PARTS, None);
    fs::write(file_in(home.path()), "format = 1\nicons = off\n").unwrap();
    press(&app, "settings-nav-page-shortcuts", cx);
    press(&app, NAV, cx);
    assert_eq!(switches(&app, cx)[2], "Icons off changed");
}

// Break (bug): a switch stops what runs: the shell of a part switched off ends before the restart.
#[gpui_kit::test]
fn a_switch_ends_nothing_that_runs(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let (home, app) = page_of(cx, simple_ide::COMPONENTS, Some(folder.path()));
    press(&app, "settings-close", cx);
    app.click("new-terminal", cx);
    let shell = shell_pid(&app, cx);
    let tabs = app.tabs(cx).len();
    cx.update_window(app.window.into(), |_, window, cx| open_settings(window, cx)).unwrap();
    app.frame(cx);
    press(&app, NAV, cx);
    flip(&app, "terminal", cx);
    press(&app, "components-switch-off-yes", cx);
    assert!(fs::read_to_string(file_in(home.path())).unwrap().contains("terminal = off"));
    assert_eq!(app.tabs(cx).len(), tabs);
    press(&app, "settings-close", cx);
    fs::remove_file(folder.path().join("shellpid")).unwrap();
    assert_eq!(shell_pid(&app, cx), shell);
}

const TALL: Component = Component {
    contributes: &[
        adds("frame", "One"),
        adds("frame", "Two"),
        adds("frame", "Three"),
        adds("frame", "Four"),
        adds("frame", "Five"),
        adds("frame", "Six"),
        adds("frame", "Seven"),
        adds("frame", "Eight"),
    ],
    ..part("a", "A")
};
static MANY: &[Component] = &[
    TALL,
    part("b", "B"),
    part("c", "C"),
    part("d", "D"),
    part("e", "E"),
    part("f", "F"),
    part("g", "G"),
    part("h", "H"),
];
static FOUR: &[Component] = &[TREE, HOST, ICONS, TERMINAL];

fn focused(app: &Fixture, cx: &mut TestAppContext) -> Option<String> {
    cx.update_window(app.window.into(), |_, window, cx| ::frame::test_support::settings_focus(window, cx)).unwrap()
}

// Break (bug): a page is counted in rows of the height of the one under the keyboard, so a tall open row makes it
// jump short.
#[gpui_kit::test]
fn page_down_goes_by_the_heights_of_the_rows(cx: &mut TestAppContext) {
    let (_home, app) = page_of(cx, MANY, None);
    app.click("settings-search", cx);
    keys(&app, "tab tab enter", cx);
    keys(&app, "pagedown", cx);
    // The open row is over 150 high and the view about 450: rows of 49 fill the rest of it.
    let at = focused(&app, cx).unwrap();
    assert!(["E", "F", "G"].contains(&at.as_str()), "{at}");
}

// Break (bug): the last row is reached and the sentence under it stays out of a low window's sight.
#[gpui_kit::test]
fn end_in_a_low_window_shows_the_sentence_under_the_last_row(cx: &mut TestAppContext) {
    let (_home, app) = page_of(cx, FOUR, None);
    cx.simulate_window_resize(app.window.into(), size(px(640.), px(400.)));
    app.frame(cx);
    app.click("settings-search", cx);
    keys(&app, "tab tab end enter", cx);
    keys(&app, "home", cx);
    keys(&app, "end", cx);
    let inside = app.placed(&["components-always-on".into()], cx).expect("drawn");
    let view = app.placed(&["components-rows".into()], cx).expect("drawn");
    assert!(inside.bottom() <= view.bottom(), "{inside:?} in {view:?}");
}
