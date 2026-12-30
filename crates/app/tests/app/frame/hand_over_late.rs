//! What the old window does when the new one knows the parts' state and takes it after `done` gave up.

use contract::Done;
use contract::points::Running;

use super::hand_over::{
    Handed, answer, handed, overs, own_record_name, part_is_taken, part_saves, pass, tell_late, watch,
};
use super::*;

/// Past the wait for the take; `gone` is done to the record while the old window still waits.
fn stay(window: &Handed, gone: impl FnOnce(&Path), cx: &mut TestAppContext) -> Option<Done> {
    part_saves("one", Vec::new());
    let handing = window.begin(cx).expect("a hand-over starts");
    let done = cx.update(|cx| handing.done(cx));
    let done = watch(done, cx);
    pass(cx, Duration::from_millis(100));
    gone(&window.records().join(own_record_name()));
    for _ in 0..101 {
        pass(cx, Duration::from_millis(50));
    }
    answer(&done, cx)
}

/// A window that stayed with `plans` as tabs, told by the new one that it knows their state.
fn stayed_knowing(plans: Vec<ItemPlan>, cx: &mut TestAppContext) -> Handed {
    let window = handed(cx);
    let count = plans.len();
    plan_items(plans);
    window.app.add_items(count, cx);
    let done = stay(&window, |record| std::fs::remove_file(record).unwrap(), cx);
    assert_eq!(done, Some(Done::Stayed { knows: true }));
    assert_eq!(overs(), ["waits"]);
    window
}

/// Long enough for a close that was asked to have shown its question or closed the window.
fn nothing_asked(window: &Handed, cx: &mut TestAppContext) {
    window.app.advance(Duration::from_millis(1500), cx);
    assert!(window.app.alive(cx) && window.app.window_lines(cx).is_none(), "{:?}", window.app.window_lines(cx));
}

fn saves() -> u32 {
    opened_items().iter().map(|item| item.saves.get()).sum()
}

fn busy(name: &str) -> ItemPlan {
    ItemPlan::named(name).running(Running::Front(Some("sleep".into())))
}

// Breaks (bug): a failed removal read as "the new window has the state".
#[gpui_kit::test]
fn a_record_that_cannot_be_removed_does_not_say_the_new_window_knows(cx: &mut TestAppContext) {
    let window = handed(cx);
    let in_the_way = |record: &Path| {
        std::fs::remove_file(record).unwrap();
        std::fs::create_dir_all(record.join("kept")).unwrap();
    };
    assert_eq!(stay(&window, in_the_way, cx), Some(Done::Stayed { knows: false }));
    assert_eq!(overs(), ["ended"]);
}

// Breaks (bug): an old window left open for ever, or one that goes while a part's state is not taken.
#[gpui_kit::test]
fn a_late_take_closes_the_window_once_every_part_is_taken(cx: &mut TestAppContext) {
    let window = stayed_knowing(Vec::new(), cx);
    nothing_asked(&window, cx);
    tell_late(cx);
    nothing_asked(&window, cx);
    part_is_taken();
    tell_late(cx);
    window.app.wait_closed(cx);
}

// Breaks (bug, data loss): a window that goes by itself with text that only its tab still has, a question asked again
// and again, or a later close that is silent about that text.
#[gpui_kit::test]
fn a_late_take_asks_for_a_kept_unsaved_file_once_and_so_do_the_later_closes(cx: &mut TestAppContext) {
    let window = stayed_knowing(vec![ItemPlan::named("t1").kept()], cx);
    part_is_taken();
    tell_late(cx);
    let asked = window.app.wait_window_question(cx);
    assert_eq!(asked[..2], ["Save changes to t1?", "/proj/t1"]);
    window.app.click("close-dialog-cancel", cx);
    tell_late(cx);
    nothing_asked(&window, cx);

    assert!(!window.app.system_close(cx));
    assert_eq!(window.app.wait_window_question(cx), asked);
    window.app.click("close-dialog-cancel", cx);
    window.app.title_bar_close(cx);
    assert_eq!(window.app.wait_window_question(cx), asked);
    window.app.frame(cx);
    window.app.click("close-dialog-accept", cx);
    window.app.wait_closed(cx);
    assert_eq!(saves(), 1);
}

// Breaks (bug, data loss): the close of the restart's port leaves a kept text in a window that goes.
#[gpui_kit::test]
fn close_window_asks_about_a_busy_terminal_and_a_kept_unsaved_file(cx: &mut TestAppContext) {
    let window = handed(cx);
    plan_items(vec![ItemPlan::named("t1").kept(), busy("job")]);
    window.app.add_items(2, cx);
    let restart = window.app.window_restart(cx);
    cx.update(|cx| restart.close_window(cx));
    let lines = window.app.wait_window_question(cx);
    for line in ["/proj/t1", "sleep is running in job."] {
        assert!(lines.contains(&line.to_string()), "{line}: {lines:?}");
    }
    window.app.click("close-dialog-cancel", cx);
    assert!(window.app.alive(cx));
    assert_eq!(saves(), 0);
}

// Breaks (bug): a late take that is lost behind the question that was open.
#[gpui_kit::test]
fn a_late_take_during_a_question_is_asked_when_the_window_stays_as_it_was(cx: &mut TestAppContext) {
    let window = stayed_knowing(vec![busy("job")], cx);
    part_is_taken();
    assert!(!window.app.system_close(cx));
    let open = window.app.wait_window_question(cx);
    tell_late(cx);
    window.app.advance(Duration::from_millis(1500), cx);
    assert_eq!(window.app.window_lines(cx), Some(open.clone()));
    window.app.click("close-dialog-cancel", cx);
    // The window looks again on a timer, which only the test's clock runs.
    window.app.advance(Duration::from_millis(500), cx);
    assert_eq!(window.app.wait_window_question(cx), open);
    window.app.click("close-dialog-cancel", cx);
    nothing_asked(&window, cx);
}

// Breaks (bug): a late take that asks to close a window in which the user has opened another folder meanwhile.
#[gpui_kit::test]
fn a_late_take_is_dropped_when_the_question_opened_another_folder(cx: &mut TestAppContext) {
    let window = stayed_knowing(vec![busy("job")], cx);
    part_is_taken();
    let (_guard, other) = dir();
    window.choose_other(&other, cx);
    window.app.wait_window_question(cx);
    tell_late(cx);
    window.app.frame(cx);
    window.app.click("close-dialog-accept", cx);
    window.app.wait_until("the other folder", cx, |app, cx| app.folder(cx).as_ref() == Some(&other));
    nothing_asked(&window, cx);
}

// Breaks (bug): an earlier hand-over's take closing a window that has begun another.
#[gpui_kit::test]
fn a_take_told_after_a_later_begin_closes_nothing(cx: &mut TestAppContext) {
    let window = stayed_knowing(Vec::new(), cx);
    let later = window.begin(cx).expect("a second hand-over");
    part_is_taken();
    tell_late(cx);
    cx.update(|cx| later.failed(cx));
    cx.run_until_parked();
    tell_late(cx);
    nothing_asked(&window, cx);
}
