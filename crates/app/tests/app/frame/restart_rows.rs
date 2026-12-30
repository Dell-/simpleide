//! The rows a restart hands over by: the look at the press leaves out those of the parts that the next launch does not
//! run, and `begin` goes by that look.

use std::fs::File;
use std::path::Path;
use std::time::Duration;

use ::frame::choices;
use ::frame::test_support::{ProjectsSetup, hang_saved_choices};
use contract::points::{RestartImpact, Running, WindowState};
use contract::{
    Adopted, CannotRun, Component, Done, Impact, KeptState, Keeps, LaunchFacts, Over, Placement, Ports, RestartFacts,
    RestartImpactPart, WindowParts, WindowStatePart,
};
use gpui_kit::{App, Task, px, size};

use super::restart_port::{report_gone, settle_with};
use super::settings_switches::{click, file_in, page_of};
use super::test_kind::{TKIND, opened_items};
use super::*;

/// The frame's bound of a wait for a write to the disk.
const SAVING_LIMIT: Duration = Duration::from_secs(2);

thread_local! {
    static SAVED_WITH: RefCell<Vec<Vec<String>>> = const { RefCell::new(Vec::new()) };
}

fn note_rows(keeps: &[Keeps], _: &WindowParts, _: &App) -> Option<KeptState> {
    SAVED_WITH.with_borrow_mut(|saved| saved.push(names(keeps)));
    None
}

fn adopt_nothing(_: Adopted, _: &WindowParts, _: &Ports, _: Placement, _: &mut App) -> Task<()> {
    Task::ready(())
}

fn cannot(_: &dyn LaunchFacts) -> Result<(), CannotRun> {
    Err(CannotRun { reason: "no".into(), fix: "none".into(), not_on_this_system: false, said_at_start: true })
}

const BASE: Component = part("base", |_| {});
const NEEDS: Component = Component { requires: &["base"], ..part("needs", |_| {}) };
const BROKEN: Component = Component { can_run: Some(cannot), ..part("broken", |_| {}) };
const OTHER: Component = part("other", |_| {});
const SAVER: Component = part("zsaver", |start| {
    start.contribute::<WindowState>(WindowStatePart {
        component: "zsaver",
        kind: "tkind",
        save: note_rows,
        takes: |_| true,
        adopt: adopt_nothing,
        taken: |_, _| true,
        over: |_, _: Over, _| {},
        state: |_, _| None,
        left: None,
        unowned: None,
        waits: None,
        kept_running: |_| "kept".into(),
    })
});
const PARTS: &[Component] = &[BASE, NEEDS, BROKEN, OTHER, SAVER];

/// The build's next one keeps something for each part, and for one that this build does not have.
const ASKED: [&str; 5] = ["base", "needs", "broken", "other", "elsewhere"];
const ALL_BUT_BROKEN: [&str; 4] = ["base", "needs", "other", "elsewhere"];

fn rows(ids: &[&str]) -> Vec<Keeps> {
    ids.iter().map(|&id| Keeps { component: id.into(), version: 1 }).collect()
}

fn names(keeps: &[Keeps]) -> Vec<String> {
    keeps.iter().map(|kept| kept.component.clone()).collect()
}

/// A window with a folder, whose user's home is the test's.
fn window(at_launch: &Choices, cx: &mut TestAppContext) -> (tempfile::TempDir, tempfile::TempDir, Fixture) {
    let home = tempfile::tempdir().unwrap();
    let (guard, folder) = dir();
    let variables = [("HOME", home.path().as_os_str())];
    let size = size(px(1280.), px(800.));
    let app = open_launched(cx, size, PARTS, at_launch, &variables, "/bin/sh", ProjectsSetup::none(), Some(&folder));
    (home, guard, app)
}

fn app_home(home: &Path) -> std::path::PathBuf {
    home.join(".simple-ide")
}

fn look(app: &Fixture, cx: &mut TestAppContext) -> RestartFacts {
    let restart = app.window_restart(cx);
    let task = cx.update(|cx| restart.facts(&rows(&ASKED), cx));
    settle_with(task, Duration::from_secs(3), cx, |_| {}).expect("facts answers")
}

fn begin(app: &Fixture, facts: &RestartFacts, cx: &mut TestAppContext) {
    let restart = app.window_restart(cx);
    let task = cx.update(|cx| restart.begin(facts, cx));
    settle_with(task, Duration::from_secs(3), cx, |_| {}).expect("begin answers").expect("a hand-over starts");
}

// Breaks (bug): a row for a part that the next launch leaves off, by itself or with what it needs; a row dropped that
// this build does not know.
#[gpui_kit::test]
fn the_look_leaves_out_the_parts_the_next_launch_does_not_run(cx: &mut TestAppContext) {
    let (home, _guard, app) = window(&Choices::all_on(), cx);
    assert_eq!(names(&look(&app, cx).keeps), ALL_BUT_BROKEN, "a part that cannot run");

    let off = [("base", false), ("not-a-part", false)];
    choices::switch(&app_home(home.path()), &off).unwrap();

    assert_eq!(names(&look(&app, cx).keeps), ["other", "elsewhere"]);
}

// Breaks (bug): the launch's own choices taken for the next launch's, which reads the file.
#[gpui_kit::test]
fn a_part_off_in_this_launch_and_on_in_the_file_keeps_its_row(cx: &mut TestAppContext) {
    let (_home, _guard, app) = window(&Choices::off(&["other"]), cx);

    assert_eq!(names(&look(&app, cx).keeps), ALL_BUT_BROKEN);
}

// Breaks (bug): every program ends because the file cannot be read, though the next launch starts everything then.
#[gpui_kit::test]
fn choices_that_cannot_be_read_leave_every_part_on(cx: &mut TestAppContext) {
    let (home, _guard, app) = window(&Choices::off(&["base"]), cx);
    std::fs::create_dir_all(app_home(home.path()).join("components")).unwrap();

    assert_eq!(names(&look(&app, cx).keeps), ALL_BUT_BROKEN);
}

/// A click on `other`'s switch whose write waits for the file's lock, which the caller holds.
fn switch_other_behind_the_lock(cx: &mut TestAppContext) -> (tempfile::TempDir, tempfile::TempDir, Fixture, File) {
    let (guard, folder) = dir();
    let (home, app) = page_of(cx, PARTS, Some(&folder));
    let lock = File::create(file_in(home.path()).with_file_name("components.lock")).unwrap();
    lock.lock().unwrap();
    click(&app, "other", cx);
    (home, guard, app, lock)
}

// Breaks (bug, shells are offered to a launch that cannot take them): the look reads the file before the switch
// clicked before it is written.
#[gpui_kit::test(iterations = 20)]
fn the_look_waits_for_the_switches_clicked_before_it(cx: &mut TestAppContext) {
    let (_home, _guard, app, lock) = switch_other_behind_the_lock(cx);
    let restart = app.window_restart(cx);
    let task = cx.update(|cx| restart.facts(&rows(&ASKED), cx));
    drop(lock);
    let facts = settle_with(task, Duration::from_secs(3), cx, |_| {}).expect("facts answers");
    assert_eq!(names(&facts.keeps), ["base", "needs", "elsewhere"]);
}

// Breaks (bug): the look that is waited for owns the write, so the switch is lost with it when its asker goes.
#[gpui_kit::test(iterations = 20)]
fn a_look_that_is_dropped_cancels_no_write(cx: &mut TestAppContext) {
    let (home, _guard, app, lock) = switch_other_behind_the_lock(cx);
    let restart = app.window_restart(cx);
    drop(cx.update(|cx| restart.facts(&rows(&ASKED), cx)));
    drop(lock);
    cx.run_until_parked();
    assert_eq!(std::fs::read_to_string(file_in(home.path())).unwrap(), "format = 1\nother = off\n");
}

// Breaks (bug): a lock that is never let go holds the look, and with it the restart.
#[gpui_kit::test]
fn the_look_answers_although_the_lock_is_never_let_go(cx: &mut TestAppContext) {
    let (_home, _guard, app, _lock) = switch_other_behind_the_lock(cx);

    assert_eq!(names(&look(&app, cx).keeps), ALL_BUT_BROKEN);
}

// Breaks (bug, the choice is lost in silence): a switch clicked between the look and the hand-over's close goes with
// the process.
#[gpui_kit::test(iterations = 20)]
fn a_hand_overs_close_waits_for_the_switch_clicked_after_the_look(cx: &mut TestAppContext) {
    let (guard, folder) = dir();
    let (home, app) = page_of(cx, PARTS, Some(&folder));
    let file = file_in(home.path());
    let at_close = Rc::new(RefCell::new(None));
    let (seen, read) = (at_close.clone(), file.clone());
    cx.update(|cx| cx.on_window_closed(move |_, _| *seen.borrow_mut() = Some(std::fs::read_to_string(&read).ok())).detach());
    let shown = look(&app, cx);
    let restart = app.window_restart(cx);
    let task = cx.update(|cx| restart.begin(&shown, cx));
    let handing = settle_with(task, Duration::from_secs(3), cx, |_| {}).expect("begin answers").expect("a hand-over starts");
    let lock = File::create(file.with_file_name("components.lock")).unwrap();
    lock.lock().unwrap();
    click(&app, "other", cx);

    let done = cx.update(|cx| handing.done(cx));
    drop(lock);
    assert_eq!(settle_with(done, Duration::from_secs(3), cx, |_| {}), Some(Done::Closed));
    app.wait_closed(cx);

    assert_eq!(at_close.take(), Some(Some("format = 1\nother = off\n".to_string())));
    drop(guard);
}

// Breaks (bug): a write that hangs on the disk holds the window for good, or does not hold it at all.
#[gpui_kit::test]
fn a_hung_write_holds_a_hand_overs_close_until_the_bound(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let (_home, app) = page_of(cx, PARTS, Some(&folder));
    let restart = app.window_restart(cx);
    let task = cx.update(|cx| restart.begin(&Default::default(), cx));
    let handing = settle_with(task, Duration::from_secs(3), cx, |_| {}).expect("begin answers").expect("a hand-over starts");
    cx.update(hang_saved_choices);
    click(&app, "other", cx);

    let done = cx.update(|cx| handing.done(cx));
    cx.run_until_parked();
    assert!(cx.update_window(app.window.into(), |_, _, _| ()).is_ok(), "the switch is waited for");

    cx.executor().advance_clock(SAVING_LIMIT);
    assert_eq!(settle_with(done, Duration::from_secs(3), cx, |_| {}), Some(Done::Closed));
    assert!(cx.update_window(app.window.into(), |_, _, _| ()).is_err(), "the window is closed");
}

// Breaks (bug): a write that hangs on the disk holds the look, and with it the restart, for good.
#[gpui_kit::test]
fn a_hung_write_holds_the_look_until_the_bound(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let (_home, app) = page_of(cx, PARTS, Some(&folder));
    cx.update(hang_saved_choices);
    click(&app, "other", cx);
    let restart = app.window_restart(cx);
    let slot = Rc::new(RefCell::new(None));
    let put = slot.clone();
    let task = cx.update(|cx| restart.facts(&rows(&ASKED), cx));
    cx.update(|cx| cx.spawn(async move |_| *put.borrow_mut() = Some(task.await)).detach());
    cx.run_until_parked();
    assert!(slot.borrow().is_none(), "the switch is waited for");

    cx.executor().advance_clock(SAVING_LIMIT);
    cx.run_until_parked();

    assert!(slot.borrow().is_some(), "the look answers");
}

// Breaks (bug, running programs end unasked): the rows filtered again at `begin`, by choices that changed after the look.
#[gpui_kit::test]
fn begin_saves_by_the_rows_of_the_look(cx: &mut TestAppContext) {
    let (home, _guard, app) = window(&Choices::all_on(), cx);
    let shown = look(&app, cx);
    choices::switch(&app_home(home.path()), &[("base", false)]).unwrap();

    begin(&app, &shown, cx);

    assert_eq!(SAVED_WITH.take(), [ALL_BUT_BROKEN]);
}

// Breaks (bug): a restart that fails because a part saved for a folder that is gone.
#[gpui_kit::test]
fn a_look_without_a_folder_has_no_row(cx: &mut TestAppContext) {
    let (_home, _guard, app) = window(&Choices::all_on(), cx);
    report_gone(&app, cx);

    assert_eq!(look(&app, cx).keeps, []);
}

const IMPACT: Component = part("zimpact", |start| {
    start.contribute::<RestartImpact>(RestartImpactPart { kind: "tkind", impact: |_, _, _| Impact::Ends })
});

/// A look that had `kept` programs kept and no row, a hand-over with nothing to save, then a program begins before
/// the new window is up.
fn a_program_begun_after_a_look(kept: usize, cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let size = size(px(1280.), px(800.));
    let parts = &[TKIND, IMPACT];
    let app = open_launched(cx, size, parts, &Choices::all_on(), &[], "/bin/sh", ProjectsSetup::none(), Some(&folder));
    app.add_items(1, cx);
    let shown = RestartFacts { kept, ..look(&app, cx) };
    assert!(shown.rows.is_empty(), "the item is still opening");
    let restart = app.window_restart(cx);
    let task = cx.update(|cx| restart.begin(&shown, cx));
    let handing = settle_with(task, Duration::from_secs(3), cx, |_| {}).expect("begin answers").expect("a hand-over starts");
    let item = opened_items().pop().expect("an item is open");
    item.running.replace(Some(Running::Front(None)));

    let done = cx.update(|cx| handing.done(cx));

    assert_eq!(settle_with(done, Duration::from_secs(3), cx, |_| {}), Some(Done::Stayed { knows: false }));
    assert!(cx.update_window(app.window.into(), |_, _, _| ()).is_ok(), "the window is open");
    assert_eq!(item.closes.get(), 0);
}

// Breaks (bug, running programs end unasked): a program that began after a look without rows goes with the window.
#[gpui_kit::test]
fn a_program_begun_after_a_look_without_rows_keeps_the_window(cx: &mut TestAppContext) {
    a_program_begun_after_a_look(0, cx);
}

// Breaks (bug, running programs end unasked): the kept programs of the look end before the save, and one begun during
// the start goes with the window.
#[gpui_kit::test]
fn a_program_begun_after_the_kept_ones_ended_keeps_the_window(cx: &mut TestAppContext) {
    a_program_begun_after_a_look(1, cx);
}
