//! The window's own restart: one act, with a stand-in program for the new window.

use std::fs::{self, File};
use std::os::unix::fs::{PermissionsExt as _, symlink};

use contract::points::{RestartImpact, Running};
use contract::{Component, Impact, Keeps, RestartImpactPart, Saved, Unsaved, WindowParts};
use gpui_kit::{App, px, size};

use super::hand_over::{TSTATE, own_record_name, part_holds, part_is_not_taken, part_is_taken, part_saves};
use super::settings_components::NAV;
use super::settings_offer::{button, click_button};
use ::frame::test_support::{settings_focus, switch_question};
use super::settings_switches::{AT_REST, click, file_in, flip, page_of, press as press_on, said};
use super::test_kind::{ItemPlan, opened_items, plan_items};
use super::*;

/// The frame's bound of a wait for a write to the disk.
const SAVING_LIMIT: Duration = Duration::from_secs(2);

fn kept_if_taken(keeps: &[Keeps], _: &WindowParts, _: &App) -> Impact {
    if keeps.is_empty() { Impact::Ends } else { Impact::Kept }
}

const OWN: Component = Component {
    keeps: Some(1),
    ..part("zown", |start| {
        start.contribute::<RestartImpact>(RestartImpactPart { kind: "tkind", impact: kept_if_taken })
    })
};
const PARTS: &[Component] = &[TKIND, TSTATE, OWN];
/// Without `OWN`, the test kind's programs end at a restart.
const ENDING: &[Component] = &[TKIND, TSTATE];
/// `ENDING` and one more to switch.
const ENDING_OFFERED: &[Component] = &[TKIND, TSTATE, part("other", |_| {})];
const SWITCHED: &[Component] = &[part("other", |_| {})];
/// `PARTS` and one more to switch.
const OFFERED: &[Component] = &[TKIND, TSTATE, OWN, part("other", |_| {})];

/// The stand-in records what it was given and takes the restart file away, which says "I am up".
const UP: &str = "cat \"$2\" >>\"$0.started\"\necho \"$3\" >>\"$0.started\"\nrm \"$2\"";
const ENDS: &str = "echo started >>\"$0.started\"\nexit 3";
/// Comes up and runs on, so this window is not told that it ended.
const STAYS: &str = "rm \"$2\"\nexec sleep 8";
const HANGS: &str = "echo started >>\"$0.started\"\nexec sleep 30";

struct Stand {
    programs: tempfile::TempDir,
    _home: tempfile::TempDir,
    _folder: tempfile::TempDir,
    folder: PathBuf,
    app: Fixture,
}

fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// A window whose own program is a link to a stand-in with `body`, and which has one item with a running program.
fn stand(cx: &mut TestAppContext, parts: &'static [Component], body: &str, with_home: bool) -> Stand {
    stand_as(cx, parts, body, with_home, false)
}

/// `installed`: the program is the installed copy of the folder it lies in.
fn stand_as(cx: &mut TestAppContext, parts: &'static [Component], body: &str, with_home: bool, installed: bool) -> Stand {
    let item = ItemPlan::named("one").running(Running::Front(None));
    stand_with(cx, parts, body, with_home, installed, item)
}

fn stand_with(
    cx: &mut TestAppContext,
    parts: &'static [Component],
    body: &str,
    with_home: bool,
    installed: bool,
    item: ItemPlan,
) -> Stand {
    let (programs, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (guard, folder) = dir();
    let own_exe = programs.path().join("simple-ide");
    symlink(script(programs.path(), "first", body), &own_exe).unwrap();
    let mut variables = vec![("XDG_STATE_HOME", home.path().as_os_str())];
    if with_home {
        variables.push(("HOME", home.path().as_os_str()));
    }
    plan_items(vec![item]);
    let install = installed.then(|| update::Install::at(programs.path()));
    let setup = UpdateSetup { own_exe, install, step_limit: Duration::from_millis(500), ..no_updates() };
    let window = size(px(1280.), px(800.));
    let app = open_updating_of(cx, window, parts, &variables, Some(&folder), "/bin/sh", None, setup);
    app.add_items(1, cx);
    part_saves("one", Vec::new());
    part_is_taken();
    Stand { programs, _home: home, _folder: guard, folder, app }
}

fn press(app: &Fixture, cx: &mut TestAppContext) {
    cx.update_window(app.window.into(), |_, window, cx| app.app.update(cx, |app, cx| app.restart_now(window, cx)))
        .unwrap();
}

fn state(app: &Fixture, cx: &mut TestAppContext) -> String {
    cx.update(|cx| app.app.read(cx).own_restart_state(cx))
}

fn is_open(app: &Fixture, cx: &mut TestAppContext) -> bool {
    cx.update_window(app.window.into(), |_, _, _| ()).is_ok()
}

/// Lets the act run until it has ended: the window is gone, or it is no longer restarting.
fn ended(app: &Fixture, cx: &mut TestAppContext) -> String {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(10) {
        cx.run_until_parked();
        let now = state(app, cx);
        if now != "restarting" || !is_open(app, cx) {
            return now;
        }
        cx.executor().advance_clock(Duration::from_millis(100));
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the restart never ended");
}

impl Stand {
    fn started(&self) -> String {
        fs::read_to_string(self.programs.path().join("simple-ide.started")).unwrap_or_default()
    }
}

// Breaks (bug): nothing is started although every program is kept, it is started twice, without the folder or the
// record, or the window stays.
#[gpui_kit::test]
fn a_restart_that_ends_nothing_starts_the_own_program_once_and_closes_the_window(cx: &mut TestAppContext) {
    let stand = stand(cx, PARTS, UP, true);
    press(&stand.app, cx);
    ended(&stand.app, cx);
    assert!(!is_open(&stand.app, cx), "the window is closed");
    let started = stand.started();
    assert_eq!(started.matches(&own_record_name()).count(), 1, "{started}");
    assert_eq!(started.lines().last(), stand.folder.to_str());
}

// Breaks (bug, running programs end unasked): the program is started although the restart ends something.
#[gpui_kit::test]
fn a_restart_that_would_end_a_program_starts_nothing_and_keeps_the_facts(cx: &mut TestAppContext) {
    let stand = stand(cx, ENDING, UP, true);
    press(&stand.app, cx);
    let now = ended(&stand.app, cx);
    assert!(now.starts_with("would end: "), "{now}");
    assert!(is_open(&stand.app, cx));
    assert_eq!(stand.started(), "");
}

// Breaks (bug, running programs end unasked): the running build's rows are promised for a program that has been
// replaced since the start.
#[gpui_kit::test]
fn a_restart_of_a_replaced_program_starts_nothing(cx: &mut TestAppContext) {
    let stand = stand(cx, PARTS, UP, true);
    let own_exe = stand.programs.path().join("simple-ide");
    fs::remove_file(&own_exe).unwrap();
    symlink(script(stand.programs.path(), "second", UP), &own_exe).unwrap();
    press(&stand.app, cx);
    let now = ended(&stand.app, cx);
    assert!(now.starts_with("would end: "), "{now}");
    assert_eq!(stand.started(), "");
}

// Breaks (bug): a start that failed is silent, closes the window, or leaves the act unable to run again.
#[gpui_kit::test]
fn a_new_program_that_ends_is_said_and_the_act_runs_again(cx: &mut TestAppContext) {
    let stand = stand(cx, PARTS, ENDS, true);
    for starts in 1..=2 {
        press(&stand.app, cx);
        let now = ended(&stand.app, cx);
        assert!(now.starts_with("failed: Cannot restart simple-ide: the new window ended"), "{now}");
        assert!(is_open(&stand.app, cx));
        assert_eq!(stand.started().lines().count(), starts);
    }
}

// Breaks (bug): an installed update is taken back and nobody says so.
#[gpui_kit::test]
fn a_new_version_that_was_put_back_is_said_with_both_versions(cx: &mut TestAppContext) {
    let stand = stand_as(cx, PARTS, ENDS, true, true);
    let (install, own) = (update::Install::at(stand.programs.path()), env!("CARGO_PKG_VERSION"));
    let previous = script(stand.programs.path(), "simple-ide.previous", &format!("echo simple-ide {own}"));
    let manifest = |version: &str, size| update::Manifest {
        version: update::Version::parse(version).unwrap(),
        commit: None,
        published: None,
        binary: "simple-ide".into(),
        size,
        keeps: vec![("zown".into(), 1)],
        helpers: Vec::new(),
        notes: vec!["Notes.".into()],
    };
    let size = fs::metadata(&previous).unwrap().len();
    fs::write(install.manifest(), manifest("999.0.0", 1).write()).unwrap();
    fs::write(install.manifest().with_file_name("manifest.previous"), manifest(own, size).write()).unwrap();
    press(&stand.app, cx);
    let now = ended(&stand.app, cx);
    assert!(now.starts_with("failed: Cannot start simple-ide 999.0.0: the new window ended"), "{now}");
    let kept = format!("{own} was put back; this window keeps running with its terminals.");
    assert!(now.ends_with(&kept), "{now}");
    assert!(is_open(&stand.app, cx));
    let notices = stand.app.notices(cx);
    let [notice] = &notices[..] else { panic!("one notice: {notices:?}") };
    assert!(notice.ends_with("the new window ended (exit status: 3)."), "{notice}");
    let detail = format!("{kept} The changes apply the next time you open simple-ide.");
    assert_eq!(details(&stand.app, cx), [detail]);
}

// Breaks (bug): a program that hangs holds the restart for good.
#[gpui_kit::test]
fn a_new_program_that_hangs_fails_the_restart(cx: &mut TestAppContext) {
    let stand = stand(cx, PARTS, HANGS, true);
    press(&stand.app, cx);
    let now = ended(&stand.app, cx);
    assert!(now.starts_with("failed: Cannot restart simple-ide: "), "{now}");
    assert!(is_open(&stand.app, cx));
}

// Breaks (bug): a restart file with no folder of the app's own ends up somewhere else, or nothing is said.
#[gpui_kit::test]
fn without_a_folder_of_the_apps_own_nothing_starts_and_the_reason_is_said(cx: &mut TestAppContext) {
    let stand = stand(cx, PARTS, UP, false);
    press(&stand.app, cx);
    let now = ended(&stand.app, cx);
    assert!(now.starts_with("failed: Cannot restart simple-ide: "), "{now}");
    assert_eq!(stand.started(), "");
}

// Breaks (bug): the program starts with a switch that the file does not have, so it is not what the user chose.
#[gpui_kit::test]
fn a_switch_that_cannot_be_saved_stops_the_restart(cx: &mut TestAppContext) {
    let (home, app) = page_of(cx, SWITCHED, None);
    let lock = File::create(file_in(home.path()).with_file_name("components.lock")).unwrap();
    lock.lock().unwrap();
    click(&app, "other", cx);
    press(&app, cx);
    let now = ended(&app, cx);
    assert!(now.starts_with("failed: Cannot restart simple-ide: cannot save "), "{now}");
}

// Breaks (bug): the program starts while a switch is still to be written, which is then lost with the window.
#[gpui_kit::test]
fn a_switch_still_waiting_after_the_bound_stops_the_restart(cx: &mut TestAppContext) {
    let (_home, app) = page_of(cx, SWITCHED, None);
    cx.update(hang_saved_choices);
    click(&app, "other", cx);
    press(&app, cx);
    cx.run_until_parked();
    cx.executor().advance_clock(SAVING_LIMIT);
    assert_eq!(ended(&app, cx), "failed: Cannot restart simple-ide: a switch is still being saved.");
}

// Break (bug): a new window that does not take in time closes this one, or leaves the user without a word.
#[gpui_kit::test]
fn a_new_window_that_does_not_take_leaves_this_one_and_says_so(cx: &mut TestAppContext) {
    let stand = stand(cx, PARTS, STAYS, true);
    part_is_not_taken();
    press(&stand.app, cx);
    assert_eq!(ended(&stand.app, cx), "at rest");
    assert!(is_open(&stand.app, cx));
    let [title, _] = workbench::close_text::old_window_notice(true);
    assert_eq!(stand.app.notices(cx), [title]);
}

// Break (bug): an install that could not be put back is said as if nothing had changed.
#[gpui_kit::test]
fn a_put_back_that_fails_is_said_in_a_notice_too(cx: &mut TestAppContext) {
    let stand = stand_as(cx, PARTS, ENDS, true, true);
    let own = env!("CARGO_PKG_VERSION");
    let previous = format!("format = 1\nversion = {own}\nbinary = simple-ide\nsize = 1\nnote = Old.\n");
    fs::write(update::Install::at(stand.programs.path()).manifest().with_file_name("manifest.previous"), previous).unwrap();
    press(&stand.app, cx);
    let now = ended(&stand.app, cx);
    assert!(now.starts_with("failed: Cannot restart simple-ide: the new window ended"), "{now}");
    let notices = stand.app.notices(cx);
    let [notice] = &notices[..] else { panic!("one notice: {notices:?}") };
    assert!(notice.starts_with(&format!("Cannot put simple-ide {own} back after {own} did not start: ")), "{notice}");
}

/// Settings at the page Components, with one change waiting.
fn offered(cx: &mut TestAppContext, body: &str) -> Stand {
    show_offer(stand(cx, OFFERED, body, true), cx)
}

fn show_offer(stand: Stand, cx: &mut TestAppContext) -> Stand {
    cx.update_window(stand.app.window.into(), |_, window, cx| ::frame::test_support::open_settings(window, cx))
        .unwrap();
    stand.app.frame(cx);
    press_on(&stand.app, NAV, cx);
    flip(&stand.app, "other", cx);
    stand
}

const YES: &str = "components-restart-yes";
const SECOND: &str = "components-restart-without-saving";
const CANCEL: &str = "components-restart-cancel";

fn question(app: &Fixture, cx: &mut TestAppContext) -> Option<Vec<String>> {
    app.frame(cx);
    cx.update_window(app.window.into(), |_, window, cx| switch_question(window, cx)).unwrap()
}

fn focus(app: &Fixture, cx: &mut TestAppContext) -> Option<String> {
    cx.update_window(app.window.into(), |_, window, cx| settings_focus(window, cx)).unwrap()
}

/// Restart Now of the bottom line, pressed to the question it leads to.
fn asked(stand: &Stand, cx: &mut TestAppContext) -> Vec<String> {
    click_button(&stand.app, cx);
    ended(&stand.app, cx);
    question(&stand.app, cx).expect("a question")
}

fn ending(cx: &mut TestAppContext) -> Stand {
    show_offer(stand(cx, ENDING_OFFERED, UP, true), cx)
}

fn unsaved(cx: &mut TestAppContext, save: Saved) -> Stand {
    let item = ItemPlan::named("one").unsaved(save);
    show_offer(stand_with(cx, OFFERED, UP, true, false, item), cx)
}

// Break (bug, running programs end unasked): no question, one that does not say what ends, Cancel not focused, or a
// Cancel that starts something.
#[gpui_kit::test]
fn restart_now_asks_when_a_program_would_end_and_cancel_ends_nothing(cx: &mut TestAppContext) {
    let stand = ending(cx);
    let lines = asked(&stand, cx);
    assert_eq!(lines.first().map(String::as_str), Some("Restart now?"), "{lines:?}");
    assert!(lines.iter().any(|line| line.starts_with("Restart ends it")), "{lines:?}");
    assert!(lines.ends_with(&["Restart Now".to_owned(), "Cancel".to_owned()]), "{lines:?}");
    assert_eq!(focus(&stand.app, cx).as_deref(), Some("Cancel"));
    press_on(&stand.app, CANCEL, cx);
    assert_eq!(question(&stand.app, cx), None);
    assert!(is_open(&stand.app, cx));
    assert_eq!(stand.started(), "");
    assert_eq!(button(&stand.app, cx).as_deref(), Some("Restart Now"));
}

// Break (bug): the yes starts nothing, or asks the same again.
#[gpui_kit::test]
fn the_yes_restarts_although_a_program_ends(cx: &mut TestAppContext) {
    let stand = ending(cx);
    asked(&stand, cx);
    press_on(&stand.app, YES, cx);
    ended(&stand.app, cx);
    assert!(!is_open(&stand.app, cx));
    assert_eq!(stand.started().matches(&own_record_name()).count(), 1);
}

// Break (bug, an edit lost): a file edited after the question was drawn is lost by the yes, which was not about it.
#[gpui_kit::test]
fn a_yes_that_would_lose_more_than_it_showed_asks_again(cx: &mut TestAppContext) {
    let stand = ending(cx);
    asked(&stand, cx);
    let file = Unsaved { name: "late".into(), path: "/proj/late".into(), deleted: false, can_save: true };
    cx.update(|_| opened_items()[0].unsaved.replace(Some(file)));
    press_on(&stand.app, YES, cx);
    ended(&stand.app, cx);
    assert_eq!(stand.started(), "");
    let lines = question(&stand.app, cx).expect("asked again");
    assert!(lines.iter().any(|line| line == "Unsaved changes in late."), "{lines:?}");
}

// Break (bug, running programs end unasked): a program that begins after a question about a file alone is ended by its
// yes.
#[gpui_kit::test]
fn a_yes_to_a_question_that_named_no_program_asks_again_about_one(cx: &mut TestAppContext) {
    let item = ItemPlan::named("one").unsaved(Saved::Done);
    let stand = show_offer(stand_with(cx, ENDING_OFFERED, UP, true, false, item), cx);
    let lines = asked(&stand, cx);
    assert!(!lines.iter().any(|line| line.starts_with("Restart ends")), "{lines:?}");
    cx.update(|_| opened_items()[0].running.replace(Some(Running::Front(None))));
    press_on(&stand.app, YES, cx);
    ended(&stand.app, cx);
    assert_eq!(stand.started(), "");
    let lines = question(&stand.app, cx).expect("asked again");
    assert!(lines.iter().any(|line| line.starts_with("Restart ends it")), "{lines:?}");
}

// Break (bug): the open question keeps what was true when it opened.
#[gpui_kit::test]
fn an_open_question_follows_the_files_once_a_second_and_keeps_its_buttons(cx: &mut TestAppContext) {
    let stand = unsaved(cx, Saved::Done);
    asked(&stand, cx);
    cx.update(|_| opened_items()[0].unsaved.replace(None));
    cx.executor().advance_clock(Duration::from_millis(1100));
    cx.run_until_parked();
    let lines = question(&stand.app, cx).expect("still open");
    assert!(lines.iter().any(|line| line == workbench::close_text::NO_UNSAVED), "{lines:?}");
    assert!(lines.iter().any(|line| line == "Save and Restart"), "{lines:?}");
}

// Break (bug): a file is lost without a question, the question lacks one of the three acts, or Save and Restart does
// not save.
#[gpui_kit::test]
fn save_and_restart_saves_and_then_restarts(cx: &mut TestAppContext) {
    let stand = unsaved(cx, Saved::Done);
    let lines = asked(&stand, cx);
    let buttons = ["Save and Restart", "Restart Without Saving", "Cancel"].map(String::from);
    assert!(lines.ends_with(&buttons), "{lines:?}");
    assert!(lines.iter().any(|line| line == "Unsaved changes in one."), "{lines:?}");
    assert_eq!(focus(&stand.app, cx).as_deref(), Some("Cancel"));
    press_on(&stand.app, YES, cx);
    ended(&stand.app, cx);
    assert!(!is_open(&stand.app, cx));
    assert_eq!(opened_items()[0].saves.get(), 1);
    assert_eq!(stand.started().matches(&own_record_name()).count(), 1);
}

// Break (bug, an edit lost): the restart goes on although a file was not saved.
#[gpui_kit::test]
fn a_refused_save_restarts_nothing_and_the_item_says_why(cx: &mut TestAppContext) {
    let stand = unsaved(cx, Saved::Refused);
    asked(&stand, cx);
    press_on(&stand.app, YES, cx);
    assert_eq!(ended(&stand.app, cx), "at rest");
    assert!(is_open(&stand.app, cx));
    assert_eq!(stand.started(), "");
    assert_eq!(stand.app.notices(cx), ["Cannot save one"]);
}

// Break (bug): Restart Without Saving saves, or does not restart.
#[gpui_kit::test]
fn restart_without_saving_saves_nothing(cx: &mut TestAppContext) {
    let stand = unsaved(cx, Saved::Done);
    asked(&stand, cx);
    press_on(&stand.app, SECOND, cx);
    ended(&stand.app, cx);
    assert!(!is_open(&stand.app, cx));
    assert_eq!(opened_items()[0].saves.get(), 0);
    assert_eq!(stand.started().matches(&own_record_name()).count(), 1);
}

// Break (bug): Restart Now of the bottom line does nothing.
#[gpui_kit::test]
fn restart_now_of_the_bottom_line_restarts_the_window(cx: &mut TestAppContext) {
    let stand = offered(cx, UP);
    click_button(&stand.app, cx);
    ended(&stand.app, cx);
    assert!(!is_open(&stand.app, cx));
    assert_eq!(stand.started().matches(&own_record_name()).count(), 1);
}

// Break (bug): a failed restart is silent, takes the offer away, or stays in the line after the change is taken back.
#[gpui_kit::test]
fn a_failed_restart_is_said_in_the_line_beside_the_offer(cx: &mut TestAppContext) {
    let stand = offered(cx, ENDS);
    click_button(&stand.app, cx);
    ended(&stand.app, cx);
    stand.app.frame(cx);
    let line = said(&stand.app, cx).join(" ");
    assert!(line.starts_with("Cannot restart simple-ide: the new window ended"), "{line}");
    assert_eq!(button(&stand.app, cx).as_deref(), Some("Restart Now"));
    assert_eq!(stand.app.notices(cx), Vec::<String>::new(), "the line says it");
    flip(&stand.app, "other", cx);
    assert_eq!((said(&stand.app, cx), button(&stand.app, cx)), (vec![AT_REST.to_owned()], None));
}

const KEEPS_ON: &str = "This window keeps running with its terminals; the changes apply the next time you open simple-ide.";

fn details(app: &Fixture, cx: &mut TestAppContext) -> Vec<String> {
    cx.update(|cx| app.app.read(cx).notice_details())
}

// Break (bug): a restart that failed where the page Components does not show it is never said, or said without the
// word that the window and its terminals are safe.
#[gpui_kit::test]
fn a_failed_restart_is_said_in_a_toast_unless_its_page_is_shown(cx: &mut TestAppContext) {
    for leave in ["settings-close", "settings-nav-page-shortcuts"] {
        let stand = offered(cx, ENDS);
        click_button(&stand.app, cx);
        press_on(&stand.app, leave, cx);
        ended(&stand.app, cx);
        let notices = stand.app.notices(cx);
        let [notice] = &notices[..] else { panic!("one notice after {leave}: {notices:?}") };
        assert!(notice.starts_with("Cannot restart simple-ide: the new window ended"), "{notice}");
        assert_eq!(details(&stand.app, cx), [KEEPS_ON]);
    }
}

// Break (bug): the toast promises that the changes apply although the last switch is not saved.
#[gpui_kit::test]
fn the_toast_of_a_switch_that_is_not_saved_says_so(cx: &mut TestAppContext) {
    let (_home, app) = page_of(cx, SWITCHED, None);
    cx.update(hang_saved_choices);
    click(&app, "other", cx);
    click_button(&app, cx);
    press_on(&app, "settings-close", cx);
    cx.run_until_parked();
    cx.executor().advance_clock(SAVING_LIMIT);
    ended(&app, cx);
    assert_eq!(details(&app, cx), ["This window keeps running with its terminals; the last switch is not saved."]);
}

// Break (bug): an update installed meanwhile is started without a word.
#[gpui_kit::test]
fn the_offer_names_the_installed_version_that_the_restart_starts(cx: &mut TestAppContext) {
    let stand = stand_as(cx, OFFERED, UP, true, true);
    let manifest = "format = 1\nversion = 999.0.0\nbinary = simple-ide\nsize = 1\nnote = New.\n";
    fs::write(update::Install::at(stand.programs.path()).manifest(), manifest).unwrap();
    cx.update_window(stand.app.window.into(), |_, window, cx| ::frame::test_support::open_settings(window, cx))
        .unwrap();
    stand.app.frame(cx);
    press_on(&stand.app, NAV, cx);
    flip(&stand.app, "other", cx);
    assert_eq!(
        said(&stand.app, cx),
        ["1 change waits for a restart. Restart also starts 999.0.0, which is installed."]
    );
}

// Breaks (bug): Restart Now goes on past a write of the window's record that hangs, or is refused without a word.
#[gpui_kit::test]
fn a_restart_while_the_disk_stands_in_the_record_is_refused_and_said(cx: &mut TestAppContext) {
    let stand = stand(cx, PARTS, UP, true);
    let _held = cx.update(|cx| stand.app.app.update(cx, |app, _| app.hold_record_disk()));
    part_holds(Some("held"), vec![std::process::id()]);
    stand.app.frame(cx);
    press(&stand.app, cx);
    cx.run_until_parked();
    cx.executor().advance_clock(SAVING_LIMIT);
    let now = ended(&stand.app, cx);
    assert_eq!(now, "failed: Cannot restart simple-ide: the window's record cannot be written.");
    assert_eq!(stand.started(), "");
}
