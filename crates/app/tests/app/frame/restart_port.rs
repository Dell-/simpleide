//! The restart port over `Running`: `facts` is a task answered off the UI thread, `folder` is a
//! plain read, `save_all` saves what `unsaved` lists. The items are the test kind's.

use contract::points::{ImpactRow, ItemKind, RestartImpact, Running};
use contract::{Component, Done, Handing, Impact, Keeps, RestartImpactPart, Saved, Unsaved, WindowParts, WindowRestart};
use gpui_kit::{App, Task};

use super::*;

/// Waits (bounded, progress required: the window draws and the executor runs each round) for the task's value.
fn settle<T: 'static>(app: &Fixture, task: Task<T>, within: Duration, cx: &mut TestAppContext) -> Option<T> {
    settle_with(task, within, cx, |cx| app.frame(cx))
}

/// `settle` for a window that draws nothing (`tick` is what the loop does besides running the executor).
pub(super) fn settle_with<T: 'static>(
    task: Task<T>,
    within: Duration,
    cx: &mut TestAppContext,
    mut tick: impl FnMut(&mut TestAppContext),
) -> Option<T> {
    let slot = Rc::new(RefCell::new(None));
    let put = slot.clone();
    cx.update(|cx| cx.spawn(async move |_| *put.borrow_mut() = Some(task.await)).detach());
    let started = Instant::now();
    while started.elapsed() < within {
        cx.run_until_parked();
        tick(cx);
        if let Some(value) = slot.borrow_mut().take() {
            return Some(value);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    None
}

/// The folder is reported gone, as a part that watches it does.
pub(super) fn report_gone(app: &Fixture, cx: &mut TestAppContext) {
    let ports = app.ports(cx);
    cx.update(|cx| ports.folder_gone.report(cx));
    cx.run_until_parked();
    assert!(app.is_gone(cx));
}

const SLACK: Duration = Duration::from_secs(3);

fn row(label: &str, running: Running) -> ImpactRow {
    ImpactRow { label: label.into(), running }
}

fn folder_window(cx: &mut TestAppContext, list: &'static [contract::Component]) -> (tempfile::TempDir, PathBuf, Fixture) {
    let (guard, folder) = dir();
    let app = open_list(cx, list, Some(&folder));
    cx.executor().allow_parking();
    (guard, folder, app)
}

// Breaks (bug): a copy of the title taken at add (the renamed tab keeps its old label), a row for an item with no
// probe, the rows in another order than the tabs', or the folder / unsaved lost.
#[gpui_kit::test]
fn facts_has_a_row_per_probed_item_with_the_label_read_at_the_check(cx: &mut TestAppContext) {
    let (_guard, folder, app) = folder_window(cx, TKIND_ALONE);
    plan_items(vec![
        ItemPlan::named("one").running(Running::Background(Some("sleep".into()))),
        ItemPlan::named("two").running(Running::Background(Some("sleep".into()))),
        ItemPlan::named("three"),
    ]);
    app.add_items(3, cx);
    *opened_items()[0].name.borrow_mut() = "renamed".into();
    let restart = app.window_restart(cx);
    let task = cx.update(|cx| restart.facts(&[], cx));
    let facts = settle(&app, task, SLACK, cx).expect("facts answers");
    assert_eq!(facts.folder, Some(folder));
    assert_eq!(
        facts.rows,
        [row("renamed", Running::Background(Some("sleep".into()))), row("two", Running::Background(Some("sleep".into())))]
    );
    assert!(facts.unsaved.is_empty());
}

// Breaks (bug): the window frozen by a probe that never returns: `facts`
// waits for the probe on the UI thread, or never gives the row `Unknown` after the limit.
#[gpui_kit::test]
fn a_probe_that_hangs_gives_unknown_within_the_limit_and_does_not_block_the_window(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = folder_window(cx, TKIND_ALONE);
    plan_items(vec![ItemPlan::named("fine").running(Running::Front(Some("vim".into()))), ItemPlan::named("stuck").hanging()]);
    app.add_items(2, cx);
    let restart = app.window_restart(cx);
    let asked = Instant::now();
    let task = cx.update(|cx| restart.facts(&[], cx));
    assert!(asked.elapsed() < Duration::from_millis(250), "asking returns at once: {:?}", asked.elapsed());
    let facts = settle(&app, task, SLACK, cx).expect("facts resolves within its limit plus slack");
    assert_eq!(facts.rows, [row("fine", Running::Front(Some("vim".into()))), row("stuck", Running::Unknown)]);
}

// Breaks (bug): a synchronous probe call in `facts` (the probe runs on the main thread).
#[gpui_kit::test]
fn no_probe_runs_on_the_ui_thread(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = folder_window(cx, TKIND_ALONE);
    plan_items((1..=3).map(|n| ItemPlan::named(&format!("p{n}")).running(Running::Idle)).collect());
    app.add_items(3, cx);
    let restart = app.window_restart(cx);
    let task = cx.update(|cx| restart.facts(&[], cx));
    settle(&app, task, SLACK, cx).expect("facts answers");
    let main = std::thread::current().id();
    for item in opened_items() {
        let threads = item.probe_threads.lock().unwrap().clone();
        assert_eq!(threads.len(), 1, "each probe ran once");
        assert!(!threads.contains(&main), "the probe ran on the UI thread");
    }
}

// Breaks (bug): a panic or a hang when the popover asks after the window closed; `save_all` of a gone window refusing.
// The window and every strong hold on it go (the fixture's too); the port keeps only a weak one.
#[gpui_kit::test]
fn a_window_that_is_gone_answers_an_empty_snapshot_and_done(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = folder_window(cx, TKIND_ALONE);
    app.add_items(1, cx);
    let restart = app.window_restart(cx);
    let Fixture { window, app: entity, .. } = app;
    cx.update_window(window.into(), |_, window, _| window.remove_window()).unwrap();
    drop(entity);
    cx.run_until_parked();
    let task = cx.update(|cx| restart.facts(&[], cx));
    let facts = settle_with(task, Duration::from_secs(1), cx, |_| {}).expect("a ready answer");
    assert_eq!((facts.folder, facts.rows, facts.unsaved), (None, vec![], vec![]));
    let saved = cx.update(|cx| restart.save_all(cx));
    assert_eq!(settle_with(saved, Duration::from_secs(1), cx, |_| {}), Some(Saved::Done));
}

/// The hand-over the port starts.
pub(super) fn begun(restart: &WindowRestart, cx: &mut TestAppContext) -> Handing {
    let task = cx.update(|cx| restart.begin(&Default::default(), cx));
    settle_with(task, Duration::from_secs(1), cx, |_| {}).expect("begin answers").expect("a hand-over starts")
}

// Breaks (bug): the launch gets no folder or another one (the new window opens nothing), or a record is named that was
// never written.
#[gpui_kit::test]
fn begin_gives_the_windows_folder_and_no_record(cx: &mut TestAppContext) {
    let (_guard, folder, app) = folder_window(cx, TKIND_ALONE);
    let handing = begun(&app.window_restart(cx), cx);
    assert_eq!((handing.folder(), handing.record()), (Some(folder.as_path()), None));
    let none = open_list(cx, TKIND_ALONE, None);
    assert_eq!(begun(&none.window_restart(cx), cx).folder(), None, "no folder open");
}

// Breaks (bug): a restart that failed closes the old window, or leaves it unable to restart again.
#[gpui_kit::test]
fn a_failed_or_dropped_handing_leaves_the_window_open_and_a_later_one_closes_it(cx: &mut TestAppContext) {
    let (_guard, folder, app) = folder_window(cx, TKIND_ALONE);
    let restart = app.window_restart(cx);
    let failed = begun(&restart, cx);
    cx.update(|cx| failed.failed(cx));
    let dropped = begun(&restart, cx);
    drop(dropped);
    cx.run_until_parked();
    assert!(cx.update_window(app.window.into(), |_, _, _| ()).is_ok(), "the window stays");
    let later = begun(&restart, cx);
    assert_eq!(later.folder(), Some(folder.as_path()));
    let done = cx.update(|cx| later.done(cx));
    assert_eq!(settle_with(done, Duration::from_secs(1), cx, |_| {}), Some(Done::Closed));
    assert!(cx.update_window(app.window.into(), |_, _, _| ()).is_err(), "the window is closed");
}

fn unsaved_of(name: &str) -> Unsaved {
    Unsaved { name: name.into(), path: format!("/proj/{name}").into(), deleted: false, can_save: true }
}

/// Two items with unsaved changes in two panels, the second panel hidden: "u1" of `ukind` is opened first, "t1" of
/// `tkind` second, but the strip (and so the panels) put `tkind` first.
pub(super) fn two_panels(cx: &mut TestAppContext, t1: ItemPlan, u1: ItemPlan) -> Fixture {
    let (guard, _folder, app) = folder_window(cx, TWO_TEST_KINDS);
    std::mem::forget(guard);
    plan_items(vec![u1, t1]);
    app.click("kind-ukind", cx);
    app.click("kind-tkind", cx);
    app.frame(cx);
    // Clicking `tkind` made it the focused panel, so `ukind` is only Shown: its icon first focuses it, then hides it.
    app.click("kind-ukind", cx);
    app.frame(cx);
    app.click("kind-ukind", cx);
    app.frame(cx);
    assert!(!app.shows(app.numbered("tab", "u1", cx), cx), "the setup: the ukind panel is hidden");
    app
}

// Breaks (bug): a hidden panel's file lost at a restart (`unsaved` lists only shown tabs), or the list not in the
// panels' tab order.
#[gpui_kit::test]
fn unsaved_lists_the_items_in_panel_order_hidden_ones_included(cx: &mut TestAppContext) {
    let app = two_panels(cx, ItemPlan::named("t1").unsaved(Saved::Done), ItemPlan::named("u1").unsaved(Saved::Done));
    let restart = app.window_restart(cx);
    let task = cx.update(|cx| restart.facts(&[], cx));
    let facts = settle(&app, task, SLACK, cx).expect("facts answers");
    assert_eq!(facts.unsaved, [unsaved_of("t1"), unsaved_of("u1")]);
}

// Breaks (bug): a `Done` that hides a refusal, a refusal that stops the other save (the other file stays unsaved), a
// save run twice, a save called on an item with nothing unsaved.
#[gpui_kit::test]
fn save_all_is_done_when_every_save_is_and_refused_when_one_refuses(cx: &mut TestAppContext) {
    let app = two_panels(cx, ItemPlan::named("t1").unsaved(Saved::Done), ItemPlan::named("u1").unsaved(Saved::Done));
    let restart = app.window_restart(cx);
    let task = cx.update(|cx| restart.save_all(cx));
    assert_eq!(settle(&app, task, SLACK, cx), Some(Saved::Done));
    let saves: Vec<u32> = opened_items().iter().map(|item| item.saves.get()).collect();
    assert_eq!(saves, [1, 1], "each save ran once");
}

#[gpui_kit::test]
fn a_refusing_item_makes_save_all_refused_and_the_others_are_still_saved(cx: &mut TestAppContext) {
    let app = two_panels(cx, ItemPlan::named("t1").unsaved(Saved::Refused), ItemPlan::named("u1").unsaved(Saved::Done));
    let restart = app.window_restart(cx);
    let task = cx.update(|cx| restart.save_all(cx));
    assert_eq!(settle(&app, task, SLACK, cx), Some(Saved::Refused));
    // `opened_items` is in opening order: u1 first.
    let saves: Vec<u32> = opened_items().iter().map(|item| item.saves.get()).collect();
    assert_eq!(saves, [1, 1], "the refusal does not stop the other save");
    assert!(app.shown_notices(&mut *cx).iter().any(|n| n.title == "Cannot save t1"), "the refusing item posted its toast");
}

#[gpui_kit::test]
fn save_all_with_nothing_unsaved_is_done_and_calls_no_save(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = folder_window(cx, TKIND_ALONE);
    app.add_items(2, cx);
    let restart = app.window_restart(cx);
    let task = cx.update(|cx| restart.save_all(cx));
    assert_eq!(settle(&app, task, SLACK, cx), Some(Saved::Done));
    assert!(opened_items().iter().all(|item| item.saves.get() == 0));
}

// Breaks (bug): the launch reads a stale folder (a copy taken at the start) or touches the disk: `folder` answers the
// window's folder at the call, and None once the folder is gone.
#[gpui_kit::test]
fn folder_answers_the_windows_folder_at_the_call(cx: &mut TestAppContext) {
    let (_guard, folder, app) = folder_window(cx, TKIND_ALONE);
    let restart = app.window_restart(cx);
    assert_eq!(cx.update(|cx| restart.folder(cx)), Some(folder.clone()));
    let none = open_list(cx, TKIND_ALONE, None);
    let none_restart = none.window_restart(cx);
    assert_eq!(cx.update(|cx| none_restart.folder(cx)), None, "no folder open");
    report_gone(&app, cx);
    assert_eq!(cx.update(|cx| restart.folder(cx)), None, "the folder is gone");
}

const REASON: &str = "Test programs end because the test says so.";

thread_local! {
    static KEPT_ASKED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Kept by a program that can take something, else ended.
fn kept_if_taken(keeps: &[Keeps], _: &WindowParts, _: &App) -> Impact {
    KEPT_ASKED.set(KEPT_ASKED.get() + 1);
    if keeps.is_empty() { Impact::Ends } else { Impact::Kept }
}

fn ends_because(_: &[Keeps], _: &WindowParts, _: &App) -> Impact {
    Impact::EndsBecause(REASON)
}

const VKIND: Component = part("vkind", |start| start.contribute::<ItemKind>(kind("vkind")));
/// Contributed in the reverse of the kinds' order, so that `impacts` cannot take the contributions' order.
const IMPACTS: Component = part("zimpacts", |start| {
    start.contribute::<RestartImpact>(RestartImpactPart { kind: "vkind", impact: ends_because });
    start.contribute::<RestartImpact>(RestartImpactPart { kind: "ukind", impact: kept_if_taken });
});
const THREE_KINDS_WITH_IMPACTS: &[Component] = &[TKIND, UKIND, VKIND, IMPACTS];

fn front(name: &str) -> ItemPlan {
    ItemPlan::named(name).running(Running::Front(None))
}

fn facts_of(app: &Fixture, keeps: &[Keeps], cx: &mut TestAppContext) -> contract::RestartFacts {
    let restart = app.window_restart(cx);
    let task = cx.update(|cx| restart.facts(keeps, cx));
    settle(app, task, SLACK, cx).expect("facts answers")
}

// Breaks (bug): a kind with no answer of its own (the editor) loses its rows; "kept" counted for a tab that holds no
// program; a row left for a kept item; the reason said per item; `keeps` not passed on.
#[gpui_kit::test]
fn facts_follow_what_each_kind_says_a_restart_does(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = folder_window(cx, THREE_KINDS_WITH_IMPACTS);
    plan_items(vec![front("t1"), front("u1"), ItemPlan::named("u2"), front("u3"), front("v1"), front("v2")]);
    app.add_items_of("tkind", 1, cx);
    app.add_items_of("ukind", 3, cx);
    app.add_items_of("vkind", 2, cx);
    let ran = |name| row(name, Running::Front(None));
    let keeps = [Keeps { component: "ukind".into(), version: 1 }];

    let facts = facts_of(&app, &keeps, cx);
    assert_eq!(facts.rows, [ran("t1"), ran("v1"), ran("v2")]);
    assert_eq!(facts.kept, 2);
    assert_eq!(facts.because, [REASON]);
    assert_eq!(facts.impacts, [("ukind", Impact::Kept), ("vkind", Impact::EndsBecause(REASON))]);
    assert_eq!(KEPT_ASKED.get(), 1, "a kind is asked once, however many items it holds");

    let facts = facts_of(&app, &[], cx);
    assert_eq!(facts.rows, [ran("t1"), ran("u1"), ran("u3"), ran("v1"), ran("v2")]);
    assert_eq!(facts.kept, 0);
    assert_eq!(facts.impacts, [("ukind", Impact::Ends), ("vkind", Impact::EndsBecause(REASON))]);
}

// Breaks (bug): a reason given for programs that are not there.
#[gpui_kit::test]
fn a_kind_that_holds_no_program_gives_no_reason(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = folder_window(cx, THREE_KINDS_WITH_IMPACTS);
    app.add_items_of("vkind", 1, cx);
    let facts = facts_of(&app, &[], cx);
    assert!(facts.because.is_empty(), "{:?}", facts.because);
    assert_eq!(facts.impacts, [("ukind", Impact::Ends), ("vkind", Impact::EndsBecause(REASON))]);
}

// Breaks (bug): a popover that says programs stay in a window that can take nothing over, so they end unannounced.
#[gpui_kit::test]
fn a_window_whose_folder_is_gone_keeps_nothing(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = folder_window(cx, THREE_KINDS_WITH_IMPACTS);
    plan_items(vec![front("u1")]);
    app.add_items_of("ukind", 1, cx);
    report_gone(&app, cx);

    let facts = facts_of(&app, &[Keeps { component: "ukind".into(), version: 1 }], cx);

    assert_eq!((facts.folder, facts.kept), (None, 0));
    assert_eq!(facts.rows, [row("u1", Running::Front(None))]);
    assert_eq!(facts.impacts[0], ("ukind", Impact::Ends));
}
