//! The restart port over `Running`: `facts` is a task answered off the UI thread, `folder` is a
//! plain read, `save_all` saves what `unsaved` lists. The items are the test kind's.

use contract::points::{ImpactRow, Running};
use contract::{Saved, Unsaved};
use gpui_kit::Task;

use super::*;

/// Waits (bounded, progress required: the window draws and the executor runs each round) for the task's value.
fn settle<T: 'static>(app: &Fixture, task: Task<T>, within: Duration, cx: &mut TestAppContext) -> Option<T> {
    settle_with(task, within, cx, |cx| app.frame(cx))
}

/// `settle` for a window that draws nothing (`tick` is what the loop does besides running the executor).
fn settle_with<T: 'static>(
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
    let task = cx.update(|cx| restart.facts(cx));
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
    let task = cx.update(|cx| restart.facts(cx));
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
    let task = cx.update(|cx| restart.facts(cx));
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
    let task = cx.update(|cx| restart.facts(cx));
    let facts = settle_with(task, Duration::from_secs(1), cx, |_| {}).expect("a ready answer");
    assert_eq!((facts.folder, facts.rows, facts.unsaved), (None, vec![], vec![]));
    let saved = cx.update(|cx| restart.save_all(cx));
    assert_eq!(settle_with(saved, Duration::from_secs(1), cx, |_| {}), Some(Saved::Done));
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
    let task = cx.update(|cx| restart.facts(cx));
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
}
