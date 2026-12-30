//! The window's close, and a host that stops answering.

use std::io::Write;
use std::os::unix::net::UnixStream;
use std::process::Command;

use ::terminal::Size;
use ::terminal::protocol::{Message, encode};

use super::host_failures::Broken;
use super::host_gone::{shell_pids, two_shells};
use super::hosted::releasing;
use super::starting::{Gate, advance};
use super::*;
use crate::frame::process_init::window_only;

/// The link's limit on a write and the window close's wait for the shells.
const WRITE_LIMIT: Duration = Duration::from_millis(500);
const CLOSE_WAIT: Duration = Duration::from_millis(1500);
const QUESTION_LIMIT: Duration = Duration::from_secs(1);
const MARGIN: Duration = Duration::from_millis(700);
/// A close still out after this waits for the host: well above the 2.6 s a loaded machine took over a sound one.
const WAITS_FOR_THE_HOST: Duration = Duration::from_secs(10);

/// The test's own host under SIGSTOP; it goes on when this is dropped, also by a failed test.
pub(super) struct Stopped(u32);

impl Stopped {
    pub(super) fn pid(host: u32) -> Self {
        signal("-STOP", host);
        Self(host)
    }

    fn host(broken: &Broken) -> Self {
        // What the app has sent so far is read.
        std::thread::sleep(Duration::from_millis(200));
        let hosts = broken.user.hosts();
        let [host] = hosts[..] else { panic!("one host: {hosts:?}") };
        signal("-STOP", host);
        Self(host)
    }

    /// Runs `act` and says if it returned with the host still stopped. An act that waits for the host gets it back
    /// after `WAITS_FOR_THE_HOST`, so that the test fails and does not hang.
    fn outlasts(&self, act: impl FnOnce()) -> bool {
        let (returned, waiting) = std::sync::mpsc::channel::<()>();
        let host = self.0;
        let waker = std::thread::spawn(move || {
            let stuck = waiting.recv_timeout(WAITS_FOR_THE_HOST).is_err();
            if stuck {
                signal("-CONT", host);
            }
            !stuck
        });
        act();
        // The waker is gone when it has already woken the host.
        let _ = returned.send(());
        waker.join().unwrap()
    }
}

impl Drop for Stopped {
    fn drop(&mut self) {
        // The window may have ended the host itself by now.
        let _ = Command::new("kill").args(["-CONT", &self.0.to_string()]).status();
    }
}

pub(super) fn signal(name: &str, pid: u32) {
    let sent = Command::new("kill").args([name, &pid.to_string()]).status();
    assert!(sent.is_ok_and(|status| status.success()) || std::thread::panicking(), "kill {name} {pid}");
}

/// Closes `tab`, for which the host does not say what runs in it, and returns how long the confirmed close held the
/// window.
fn close_unanswered(app: &Fixture, tab: &str, cx: &mut TestAppContext) -> Duration {
    app.close_tab(tab, cx);
    app.wait_tab_question(cx);
    let confirmed = Instant::now();
    app.click("close-confirm-accept", cx);
    confirmed.elapsed()
}

/// How many small frames a socket nobody reads takes before a write waits.
fn frames_that_fit() -> usize {
    let (mut writer, _reader) = UnixStream::pair().unwrap();
    writer.set_nonblocking(true).unwrap();
    let size = Size { cols: 80, lines: 24, cell_width: 8, cell_height: 17 };
    let frame = encode(&Message::Resize { session: 1, size }).unwrap();
    std::iter::from_fn(|| writer.write_all(&frame).ok()).count()
}

/// Sends the stopped host `frames` resizes of the active tab's terminal: one for each new window width.
fn fill_with_resizes(app: &Fixture, frames: usize, cx: &mut TestAppContext) {
    for step in 0..frames {
        app.resize(if step % 2 == 0 { 900. } else { 1100. }, 700., cx);
    }
    // The terminal's own thread writes them.
    std::thread::sleep(Duration::from_millis(300));
}

/// The fixture holds the app, and with it every tab's shell; the product's app goes with its window.
fn drop_app(app: Fixture, cx: &mut TestAppContext) {
    drop(app);
    cx.update(|_| {});
}

fn a_new_terminal_has_a_new_host(broken: &Broken, app: &Fixture, button: &'static str, cx: &mut TestAppContext) {
    app.click(button, cx);
    app.wait_for_shell_view(cx);
    app.run("echo back", cx);
    app.wait_for_line("back", cx);
    assert_eq!(broken.pids().len(), 2, "no new host");
}

fn the_stopped_host_goes_on_and_ends(stopped: Stopped, shells: &[u32]) {
    let host = stopped.0;
    drop(stopped);
    for pid in shells.iter().chain([&host]) {
        wait_until_gone(*pid, Duration::from_secs(5));
    }
}

// Breaks (bug): a timer that never stops; a link held for ever, so no new terminal until the window is closed.
#[gpui_kit::test]
fn closed_shells_of_a_stopped_host_are_let_go_and_the_next_terminal_has_a_new_host(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let (broken, app) = two_shells(&folder, cx);
    let shells = shell_pids(&app, &folder, cx);
    let stopped = Stopped::host(&broken);
    for (tab, held) in [("sh 2", 2), ("sh 1", 1)] {
        let took = close_unanswered(&app, tab, cx);
        assert!(took < WRITE_LIMIT, "{tab}: the close took {took:?}");
        (0..39).for_each(|_| advance(cx, 100));
        assert_eq!((app.wb_views_at_close(cx), releasing(&app, cx)), (held, true), "{tab}: let go too soon");
        (0..3).for_each(|_| advance(cx, 100));
        assert_eq!((app.wb_views_at_close(cx), releasing(&app, cx)), (held - 1, false), "{tab}: still held");
    }
    // The last close's question what runs there waits in real time, not on the test clock, and holds the link until
    // then.
    std::thread::sleep(QUESTION_LIMIT);
    a_new_terminal_has_a_new_host(&broken, &app, "kind-terminal", cx);
    the_stopped_host_goes_on_and_ends(stopped, &shells);
    app.system_close(cx);
    app.wait_closed(cx);
    drop_app(app, cx);
    broken.nothing_is_left(cx);
}

// Breaks (bug): a window that freezes on a tab's close while its host hangs.
#[gpui_kit::test]
fn a_tab_close_whose_write_waits_returns_and_the_next_terminal_has_a_new_host(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let (broken, app) = two_shells(&folder, cx);
    let shells = shell_pids(&app, &folder, cx);
    let stopped = Stopped::host(&broken);
    // The close's question what runs there takes the last place but one: the `End` finds none.
    fill_with_resizes(&app, frames_that_fit() - 1, cx);
    let mut took = Duration::ZERO;
    let returned_alone = stopped.outlasts(|| took = close_unanswered(&app, "sh 2", cx));
    assert!(returned_alone, "the close waited for the host: {took:?}");
    assert!(took >= WRITE_LIMIT - Duration::from_millis(100), "the write did not wait: {took:?}");
    a_new_terminal_has_a_new_host(&broken, &app, "new-terminal", cx);
    the_stopped_host_goes_on_and_ends(stopped, &shells);
    app.system_close(cx);
    app.wait_closed(cx);
    drop_app(app, cx);
    broken.nothing_is_left(cx);
}

// Breaks (bug): a window that freezes on its close, or waits the write limit once for each shell.
#[gpui_kit::test]
fn a_window_close_whose_write_waits_returns_within_the_limit_and_its_bound(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let (broken, app) = two_shells(&folder, cx);
    let shells = shell_pids(&app, &folder, cx);
    let stopped = Stopped::host(&broken);
    // Room for the two questions what runs there and the first `End`: the second waits.
    fill_with_resizes(&app, frames_that_fit() - 3, cx);
    app.system_close(cx);
    app.wait_window_question(cx);
    let confirmed = Instant::now();
    app.click("close-dialog-accept", cx);
    app.wait_closed(cx);
    let took = confirmed.elapsed();
    assert!(took >= WRITE_LIMIT - Duration::from_millis(100), "no write waited: {took:?}");
    assert!(took < WRITE_LIMIT + CLOSE_WAIT + MARGIN, "the close took {took:?}");
    // The window ends a host that is stuck: nobody else wakes it.
    for pid in shells.iter().chain([&stopped.0]) {
        wait_until_gone(*pid, Duration::from_secs(5));
    }
    drop(stopped);
    broken.nothing_is_left(cx);
}

// Breaks (bug): a link held for ever by a shell that came for a closed tab; every new terminal goes to the hung host.
#[gpui_kit::test]
fn a_shell_for_a_closed_tab_that_its_host_never_ends_is_let_go(cx: &mut TestAppContext) {
    let broken = Broken::new();
    broken.init(cx);
    broken.stand_in("deaf-to-end");
    let gate = Gate::install(cx);
    let (_guard, folder) = dir();
    let app = window_only(cx, Some(&folder));
    app.wait_until("the start", cx, |_, _| gate.begun() == 1);
    app.close_tab("sh 1", cx);
    let released = Instant::now();
    gate.release(usize::MAX);
    app.wait_until("the host", cx, |_, _| broken.pids().len() == 1);
    // The stand-in ends when the window drops its link.
    broken.nothing_is_left(cx);
    assert!(released.elapsed() >= Duration::from_secs(4), "let go after {:?}", released.elapsed());

    app.click("new-terminal-empty", cx);
    app.wait_for_text("ready", cx);
    assert_eq!(broken.pids().len(), 2, "no new host");
    app.close_tab("sh 1", cx);
    broken.nothing_is_left(cx);
}

/// Closes a window with two shells, one of which runs a program that ignores the hang-up.
fn close_a_window_over_a_program_that_ignores_the_hang_up(closed_before: usize, cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::write(folder.join("go"), format!("trap '' HUP\n{FOREVER}")).unwrap();
    let (broken, app) = two_shells(&folder, cx);
    let mut programs = shell_pids(&app, &folder, cx);
    programs.push(start_program(&app, &folder, "1", cx));
    for _ in 0..closed_before {
        app.click("new-terminal", cx);
        app.wait_for_shell_view(cx);
        app.close_tab("sh 3", cx);
        app.wait_until("the close", cx, |app, cx| app.tabs(cx).len() == 2);
    }
    app.wait_until("the closed shells to go", cx, |app, cx| app.wb_views_at_close(cx) == 2);
    let closed = Instant::now();
    cx.update_window(app.window.into(), |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();
    assert!(closed.elapsed() < CLOSE_WAIT + MARGIN, "the close took {:?}", closed.elapsed());
    for pid in programs {
        wait_until_gone(pid, Duration::from_secs(5));
    }
    drop_app(app, cx);
    broken.nothing_is_left(cx);
    // The host kills what ignores the hang-up 2 s after it.
    assert!(closed.elapsed() < Duration::from_secs(2) + MARGIN * 2, "took {:?}", closed.elapsed());
}

// Breaks (bug): the user's programs running on after the window is gone.
#[gpui_kit::test]
fn a_window_close_leaves_no_shell_and_no_host(cx: &mut TestAppContext) {
    close_a_window_over_a_program_that_ignores_the_hang_up(0, cx);
}

// Breaks (bug): a close that waits its full bound for tabs closed long ago.
#[gpui_kit::test]
fn a_window_close_after_three_closed_tabs_takes_no_longer(cx: &mut TestAppContext) {
    close_a_window_over_a_program_that_ignores_the_hang_up(3, cx);
}
