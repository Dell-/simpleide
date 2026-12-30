//! A window that closes, or hands its terminals over, keeps no host that a take still brings, and ends only what its
//! question spoke of.

use ::terminal::{HostLink, LinkError, host};

use super::super::deliberate_end::{GONE, Kept, gone_within, kept, lives};
use super::late::take_host;
use super::pressed::{through, waiting};
use super::slow::{Relay, close_waiting, session_of, wait_for_names};
use super::stuck::line_of;
use super::words::{after_the_first_second, click};
use contract::Over;

use super::*;

const TAKE_WAIT: Duration = Duration::from_secs(10);

fn runtime_of(kept: &Kept) -> PathBuf {
    let run = kept.user.root.join("run");
    crate::frame::test_facts(&[("XDG_RUNTIME_DIR", run.as_os_str())]).runtime().unwrap()
}

/// A new window whose `Take` the host has obeyed, with the answer on its way to it while its tab waits.
pub(super) fn window_without_the_answer(kept: &Kept, cx: &mut TestAppContext) -> (Fixture, Task<()>, Relay) {
    let line = line_of(kept, cx);
    let relay = Relay::new(&kept.user, &line);
    relay.hold_answer();
    let new = window_only(cx, None);
    let take = adopt(&new, adopted(&relay.line.encode(), &[std::process::id()], TAKE_WAIT), cx);
    open_folder(&new, &kept.folder, cx);
    wait_for_names(&new, &[&relay.line.sessions[0].label], cx);
    kept.app.wait_until("the take to be obeyed", cx, |_, cx| taken(&kept.app, cx));
    (new, take, relay)
}

/// `Fixture::click` waits for every terminal's shell, so the click here is made without it.
fn close_while_it_waits(app: &Fixture, cx: &mut TestAppContext) {
    app.system_close(cx);
    app.wait_until("the close's question", cx, |app, cx| app.window_lines(cx).is_some());
    press(app, "close-dialog-accept", cx);
    app.wait_closed(cx);
}

// Breaks (bug): a program that exits and leaves a host with every shell, though the user closed the window.
#[gpui_kit::test]
fn a_take_answered_after_the_close_ends_the_shells(cx: &mut TestAppContext) {
    let kept = kept(cx);
    let (new, _take, relay) = window_without_the_answer(&kept, cx);
    close_while_it_waits(&new, cx);
    assert!(lives(kept.host) && lives(kept.sleep), "the host did not keep its shells");
    relay.release_answer_after(Duration::ZERO);
    gone_within(&[kept.sleep, kept.host], GONE, cx);
}

// Breaks (bug): the same for an answer that comes while the window closes.
#[gpui_kit::test]
fn a_take_answered_within_the_close_ends_the_shells(cx: &mut TestAppContext) {
    let kept = kept(cx);
    let (new, _take, relay) = window_without_the_answer(&kept, cx);
    relay.release_answer_after(Duration::from_millis(300));
    close_while_it_waits(&new, cx);
    gone_within(&[kept.sleep, kept.host], GONE, cx);
}

// Breaks (bug): shells that end, or that nobody can take, because a taker was gone before its answer.
#[gpui_kit::test]
fn a_taker_gone_before_its_answer_leaves_the_shells_to_be_taken_again(cx: &mut TestAppContext) {
    let kept = kept(cx);
    let line = line_of(&kept, cx);
    let relay = Relay::new(&kept.user, &line);
    relay.drop_answer();
    let runtime = runtime_of(&kept);
    let until = Instant::now() + TAKE_WAIT;
    let cut = HostLink::adopt(&runtime, &relay.line.socket, relay.line.host_pid, until, &|| true);
    assert_eq!(cut.err(), Some(LinkError::Gone));
    kept.app.wait_until("the mark", cx, |_, _| host::marked(&runtime).unwrap() == [kept.host]);
    assert!(lives(kept.host) && lives(kept.sleep), "the host did not keep its shells");

    let other = take_host(&kept.user, &line);
    other.end_all();
    gone_within(&[kept.sleep, kept.host], GONE, cx);
}

// Breaks (bug): a close that asked about nothing and ends the programs of terminals the new window still lists.
#[gpui_kit::test]
fn a_close_with_no_waiting_tab_ends_only_the_shells_of_the_closed_tabs(cx: &mut TestAppContext) {
    let kept = kept(cx);
    kept.app.click("new-terminal", cx);
    kept.app.wait_for_shells(cx);
    let line = line_of(&kept, cx);
    let relay = Relay::new(&kept.user, &line);
    relay.hold_answer();
    // No tab of the new window is named after the first session, so that one never has a tab there.
    let mut renamed = relay.line.clone();
    renamed.sessions[0].label = "elsewhere".into();
    let [first, label] = [0, 1].map(|at| line.sessions[at].label.clone());
    let shell = session_of(&line, &label).1;
    let new = window_only(cx, None);
    let _take = adopt(&new, adopted(&renamed.encode(), &[std::process::id()], TAKE_WAIT), cx);
    open_folder(&new, &kept.folder, cx);
    wait_for_names(&new, &[&first, &label], cx);
    kept.app.wait_until("the take to be obeyed", cx, |_, cx| taken(&kept.app, cx));
    close_waiting(&new, &label, cx);

    relay.release_answer_after(Duration::from_millis(300));
    new.system_close(cx);
    new.wait_closed(cx);
    gone_within(&[shell], GONE, cx);
    let runtime = runtime_of(&kept);
    kept.app.wait_until("the mark", cx, |_, _| host::marked(&runtime).unwrap() == [kept.host]);
    assert!(lives(kept.host) && lives(kept.sleep), "the programs of a terminal nobody closed ended");
}

// Breaks (bug): a window that takes a host back while it hands its terminals to the next one.
#[gpui_kit::test]
fn try_again_during_a_hand_over_takes_nothing(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let relay = Relay::new(&user, &line);
    let (new, _added) = waiting(&old, through(&relay), cx, |_, _| {});
    cx.update(|cx| (WINDOW_STATE.save)(&keeps(), new.app.read(cx).parts(), cx));
    let press_again = |cx: &mut TestAppContext| {
        new.select_tab("sh 1", cx);
        after_the_first_second(&new, cx);
        click(&new, "terminal-try-again", cx);
        new.wait_for_shells(cx);
    };

    press_again(cx);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(relay.takes(), 0);

    cx.update(|cx| new.app.update(cx, |window, cx| (WINDOW_STATE.over)(window.parts(), Over::Ended, cx)));
    press_again(cx);
    new.wait_until("the take", cx, |_, _| relay.takes() == 1);
}
