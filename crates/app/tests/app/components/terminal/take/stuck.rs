//! A window closes while one of its hosts does not read: the host another window has, or may still take, stays.

use contract::{Over, TakenLate};
use terminal_component::test_support::{StateLine, WINDOW_STATE};

use super::super::deliberate_end::{GONE, Kept, gone_within, kept, lives, run_into_the_write_limit};
use super::late::{stay_knowing, take_host};
use super::*;

pub(super) fn line_of(kept: &Kept, cx: &mut TestAppContext) -> StateLine {
    let saved = cx.update(|cx| (WINDOW_STATE.save)(&keeps(), kept.app.app.read(cx).parts(), cx));
    StateLine::decode(&saved.expect("a line").text).expect("a line")
}

// Breaks (bug): a window that ends every program of the window that took its terminals.
#[gpui_kit::test]
fn a_stuck_window_close_leaves_the_host_another_window_took(cx: &mut TestAppContext) {
    let kept = kept(cx);
    let line = line_of(&kept, cx);
    stay_knowing(&kept.app, cx);
    run_into_the_write_limit(&kept, cx);
    let other = take_host(&kept.user, &line);
    kept.app.system_close(cx);
    kept.app.wait_closed(cx);
    // Past the time a signalled host has to end.
    std::thread::sleep(GONE);
    assert!(lives(kept.host) && lives(kept.sleep), "the host was ended");
    assert!(!other.is_lost(), "the other window lost its link");
    other.end_all();
    gone_within(&[kept.sleep, kept.host], GONE, cx);
}

// Breaks (bug): a restart that leaves an older host which hangs running, with everything in it.
#[gpui_kit::test]
fn a_close_after_a_hand_over_ends_the_stuck_host_that_was_not_handed(cx: &mut TestAppContext) {
    let kept = kept(cx);
    run_into_the_write_limit(&kept, cx);
    kept.app.click("new-terminal", cx);
    kept.app.wait_for_shell_view(cx);
    let second = host_of_shell(&kept.app, &kept.folder, "second", cx);
    let line = line_of(&kept, cx);
    assert_eq!(line.host_pid, second);
    let other = take_host(&kept.user, &line);
    // Closing before the old link has read `Taken` asks about the handed shell, which this test does not answer.
    kept.app.wait_until("the old window told", cx, |app, cx| app.wb_views_at_close(cx) == 0);
    kept.app.system_close(cx);
    kept.app.wait_closed(cx);
    gone_within(&[kept.sleep, kept.host], GONE, cx);
    assert!(lives(second) && !other.is_lost(), "the handed host was ended");
    other.end_all();
    gone_within(&[second], GONE, cx);
}

fn given_and_cut(kept: &Kept, cx: &mut TestAppContext) -> StateLine {
    let line = line_of(kept, cx);
    stay_knowing(&kept.app, cx);
    run_into_the_write_limit(kept, cx);
    line
}

fn assert_close_leaves_the_first_host(kept: &Kept, line: &StateLine, cx: &mut TestAppContext) {
    let other = take_host(&kept.user, line);
    // Closing before the old link has read `Taken` asks about a shell that was handed over before.
    kept.app.wait_until("the old window told", cx, |app, cx| app.wb_views_at_close(cx) == 0);
    kept.app.system_close(cx);
    kept.app.wait_closed(cx);
    // Past the time a signalled host has to end.
    std::thread::sleep(GONE);
    assert!(lives(kept.host) && lives(kept.sleep), "the host was ended");
    other.end_all();
    gone_within(&[kept.sleep, kept.host], GONE, cx);
}

// Breaks (bug): a second restart, of a newer host, that lets the close end the host given away before it.
#[gpui_kit::test]
fn a_hand_over_of_another_host_does_not_forget_the_first_one_given_away(cx: &mut TestAppContext) {
    let kept = kept(cx);
    let first = given_and_cut(&kept, cx);
    kept.app.click("new-terminal", cx);
    kept.app.wait_for_shell_view(cx);
    let second = host_of_shell(&kept.app, &kept.folder, "second", cx);
    let line = line_of(&kept, cx);
    assert_eq!(line.host_pid, second);
    let other = take_host(&kept.user, &line);
    assert_close_leaves_the_first_host(&kept, &first, cx);
    assert!(!other.is_lost(), "the second host was ended");
    other.end_all();
    gone_within(&[second], GONE, cx);
}

// Breaks (bug): Restart pressed again after the window stayed, and the second try ending what the first one gave.
#[gpui_kit::test]
fn a_second_hand_over_of_the_same_host_that_fails_does_not_forget_it(cx: &mut TestAppContext) {
    let kept = kept(cx);
    let line = line_of(&kept, cx);
    stay_knowing(&kept.app, cx);
    line_of(&kept, cx);
    cx.update(|cx| kept.app.app.update(cx, |window, cx| (WINDOW_STATE.over)(window.parts(), Over::Ended, cx)));
    run_into_the_write_limit(&kept, cx);
    assert_close_leaves_the_first_host(&kept, &line, cx);
}

// Breaks (bug): a host left running after the close, because a later hand-over that saved nothing gave it away.
#[gpui_kit::test]
fn a_hand_over_that_saved_nothing_gives_no_earlier_host_away(cx: &mut TestAppContext) {
    let kept = kept(cx);
    line_of(&kept, cx);
    cx.update(|cx| kept.app.app.update(cx, |window, cx| (WINDOW_STATE.over)(window.parts(), Over::Ended, cx)));
    assert!(cx.update(|cx| (WINDOW_STATE.save)(&[], kept.app.app.read(cx).parts(), cx)).is_none());
    let waits = Over::Waits(TakenLate::new(|_| {}));
    cx.update(|cx| kept.app.app.update(cx, |window, cx| (WINDOW_STATE.over)(window.parts(), waits, cx)));
    run_into_the_write_limit(&kept, cx);
    kept.app.system_close(cx);
    kept.app.wait_closed(cx);
    gone_within(&[kept.sleep, kept.host], GONE, cx);
}

// Breaks (bug): a host that hangs left running, with its programs, because it was once given away.
#[gpui_kit::test]
fn a_close_ends_a_given_host_that_hangs_on_a_link_that_is_not_cut(cx: &mut TestAppContext) {
    let kept = kept(cx);
    stay_knowing(&kept.app, cx);
    // No `Stopped`: the host is gone when the test ends, and nothing is left to continue.
    signal("-STOP", kept.host);
    kept.app.system_close(cx);
    kept.app.wait_window_question(cx);
    kept.app.click("close-dialog-accept", cx);
    kept.app.wait_closed(cx);
    gone_within(&[kept.sleep, kept.host], GONE, cx);
}
