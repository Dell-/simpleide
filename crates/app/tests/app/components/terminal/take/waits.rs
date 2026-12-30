//! A take that fails before the host obeyed: the kept tabs of the new window wait for the old one.

use contract::{TerminalError, Tone};

use super::pressed::{through, waiting};
use super::slow::Relay;
use super::words::after_the_first_second;
use super::*;

pub(super) fn in_old_window(tab: &str) -> [String; 2] {
    [format!("{tab} is still in the old window."), "Its programs keep running there.".into()]
}

/// The line with a socket that is no socket: the take fails at once, and not as for a host that is gone.
pub(super) fn unreachable_line(user: &User, old: &Old, line: &StateLine) -> String {
    let socket = format!("terminal-host-{}-999", old.host);
    std::fs::write(user.root.join("run").join("simple-ide").join(&socket), "").unwrap();
    StateLine { socket, ..line.clone() }.encode()
}

fn assert_both_tabs_wait_for_the_old_window(new: &Fixture, cx: &mut TestAppContext) {
    new.wait_until("the kept tabs", cx, |new, cx| new.tabs(cx) == ["sh 1", "sh 2"]);
    new.wait_for_shells(cx);
    for tab in ["sh 1", "sh 2"] {
        new.select_tab(tab, cx);
        assert_eq!(new.not_started(cx), Some(in_old_window(tab)));
    }
    let titles: Vec<_> = new.toasts(cx).into_iter().map(|(title, ..)| title).collect();
    let both = "2 terminals are still in the old window: the terminals' background process did not answer.";
    assert_eq!(titles, [both]);
    assert_info(new, cx);
}

pub(super) fn assert_info(app: &Fixture, cx: &mut TestAppContext) {
    let tones: Vec<_> = app.shown_notices(cx).iter().map(|notice| notice.tone).collect();
    let icons: Vec<_> = app.drawn(cx).iter().map(|notice| notice.icon).collect();
    assert!(tones == [Tone::Info] && icons == [0x6089ef], "not an info notice: {tones:?} {icons:x?}");
}

// Breaks (bug): a second, empty shell under the name of a terminal that lives; a closed tab ending a program of the
// other window; a question about programs this window does not hold.
#[gpui_kit::test]
fn the_kept_tabs_of_a_failed_take_wait_for_the_old_window_and_cost_nothing(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let (new, take) = given_alive(&old, &unreachable_line(&user, &old, &line), &[old.host], cx);
    finish(&new, take, cx);
    assert_both_tabs_wait_for_the_old_window(&new, cx);

    let strip = new.first_strip(cx);
    assert_eq!(strip.actions[0].tooltip, "Restart Terminal: the terminal is starting");
    new.click("restart-terminal", cx);
    advance(cx, 500);
    assert_eq!(new.not_started(cx), Some(in_old_window("sh 2")), "Restart Terminal is disabled");
    new.close_tab("sh 1", cx);
    assert!(new.window_lines(cx).is_none(), "a question for a tab without a shell");
    assert_eq!(new.tabs(cx), ["sh 2"]);
    assert!(looking(&new, cx), "no look while a tab waits");
    assert_eq!(user.hosts(), [old.host]);
    assert!(!taken(&old.app, cx));
    shell_of_tab(&old.app, &old.folder, "still", cx);
    assert_eq!(sessions(&line_of(&old.app, cx)), sessions(&line));

    new.close_tab("sh 2", cx);
    assert!(!looking(&new, cx), "a look without a waiting tab");

    // Last: the close of one window of this process closes the parts of every other one too.
    new.system_close(cx);
    new.wait_closed(cx);
}

// Breaks (bug): a take after the old window said that the shells stay; an old command kept for a shell the user works
// in elsewhere; a window without new terminals while it waits.
#[gpui_kit::test]
fn a_take_with_no_answer_in_time_drops_what_was_held_and_new_terminals_get_their_own_host(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let new = window_only(cx, None);
    let stopped = Stopped::pid(old.host);
    let take = adopt(&new, adopted(&line.encode(), &[old.host], Duration::from_secs(4)), cx);
    open_folder(&new, &old.folder, cx);
    new.wait_until("the kept tabs", cx, |new, cx| new.tabs(cx) == ["sh 1", "sh 2"]);
    assert_eq!(starting(&new, cx), 2);
    press(&new, "terminal-waiting", cx);
    new.run("touch typed", cx);
    let terminals = new.ports(cx).terminals;
    let targets: Vec<_> = cx.update(|cx| terminals.list(cx).unwrap()).into_iter().map(|row| row.target).collect();
    assert_eq!(targets.len(), 2);
    cx.update(|cx| terminals.paste(&targets[0], "touch pasted\n", cx)).unwrap();

    finish(&new, take, cx);
    assert_both_tabs_wait_for_the_old_window(&new, cx);
    cx.update(|cx| {
        for target in &targets {
            assert_eq!(terminals.paste(target, "old", cx), Err(TerminalError::Gone));
            assert_eq!(terminals.enter(target, cx), Err(TerminalError::Gone));
            assert_eq!(terminals.read(target, 10, cx).err(), Some(TerminalError::Gone));
            assert!(terminals.running(target, cx).is_err());
            assert_eq!(terminals.close(target, cx), Err(TerminalError::Gone));
        }
        assert_eq!(terminals.list(cx).unwrap().len(), 0);
    });

    advance(cx, 60_000);
    drop(stopped);
    std::thread::sleep(Duration::from_millis(200));
    assert!(!taken(&old.app, cx), "a Take after the time for it");
    shell_of_tab(&old.app, &old.folder, "still", cx);
    assert_eq!(sessions(&line_of(&old.app, cx)), sessions(&line));
    assert!(!old.folder.join("typed").exists() && !old.folder.join("pasted").exists());

    assert_eq!(user.hosts(), [old.host]);
    new.click("new-terminal", cx);
    assert_ne!(host_of_shell(&new, &old.folder, "own", cx), old.host);
}

// Breaks (bug): a notice that terminals are not back yet, posted before the take was tried.
#[gpui_kit::test]
fn a_take_asked_after_the_time_to_give_up_says_nothing_before_it_is_answered(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let new = window_only(cx, None);
    let stopped = Stopped::pid(old.host);
    let mut given = adopted(&line.encode(), &[old.host], Duration::from_secs(4));
    given.give_up = Instant::now();
    let take = adopt(&new, given, cx);
    open_folder(&new, &old.folder, cx);
    new.wait_until("the kept tabs", cx, |new, cx| new.tabs(cx) == ["sh 1", "sh 2"]);
    new.frame(cx);
    assert_eq!(new.toasts(cx), []);

    finish(&new, take, cx);
    new.wait_until("the notice", cx, |new, cx| !new.toasts(cx).is_empty());
    assert_both_tabs_wait_for_the_old_window(&new, cx);
    drop(stopped);
}

// Breaks (bug): a terminal of one folder brought into another.
#[gpui_kit::test]
fn another_folder_drops_what_waits_for_the_old_window(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let new = window_only(cx, None);
    let take = adopt(&new, adopted(&unreachable_line(&user, &old, &line), &[old.host], Duration::from_secs(20)), cx);
    finish(&new, take, cx);
    // A folder with no layout: no tab of it asks for a kept session.
    let (_guard, first) = dir();
    open_folder(&new, &first, cx);
    new.wait_for_shells(cx);
    std::fs::remove_dir_all(&first).unwrap();
    new.wait_until("the folder to be gone", cx, |new, cx| new.is_gone(cx));

    new.click("open-folder-gone", cx);
    new.choose(&old.folder, cx);
    new.wait_until("the other folder's tabs", cx, |new, cx| new.tabs(cx) == ["sh 1", "sh 2"]);
    new.wait_for_shells(cx);
    for (tab, file) in [("sh 1", "one"), ("sh 2", "two")] {
        new.select_tab(tab, cx);
        assert_eq!(new.not_started(cx), None, "{tab}");
        assert_ne!(host_of_shell(&new, &old.folder, file, cx), old.host, "{tab}");
    }
    assert!(!taken(&old.app, cx));
}

/// A window of 640 x 400 whose tabs wait for the old window, with their notice; the tab `sh 2` is shown.
fn narrow(user: &User, cx: &mut TestAppContext) -> (Fixture, Relay) {
    let (old, line) = two_tabs(user, cx);
    let relay = Relay::new(user, &line);
    let (new, _added) = waiting(&old, through(&relay), cx, |_, _| {});
    new.resize(640., 400., cx);
    new.select_tab("sh 1", cx);
    new.select_tab("sh 2", cx);
    after_the_first_second(&new, cx);
    (new, relay)
}

// Breaks (bug): a button the keyboard cannot reach; a notice that takes the focus.
#[gpui_kit::test]
fn in_a_narrow_window_tab_reaches_the_waiting_tabs_button_past_the_notice(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (new, relay) = narrow(&user, cx);
    relay.hold_take(true);
    new.press_enter(cx);
    assert_eq!(new.not_started(cx), Some(in_old_window("sh 2")), "something had the focus by itself");
    new.keys("tab", cx);
    new.press_enter(cx);
    new.frame(cx);
    assert_eq!((starting(&new, cx), new.toasts(cx)), (2, vec![]), "Tab does not reach Try Again");
    relay.hold_take(false);
}

// Breaks (bug): a small window where the notice stands over the tab's lines and neither its own button nor its x can be
// reached: nothing would bring the terminals over.
#[gpui_kit::test]
fn in_a_narrow_window_the_notice_has_its_buttons_and_gives_the_tab_free(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (new, _relay) = narrow(&user, cx);
    let id = new.shown_notices(cx)[0].id as usize;
    let action = gpui_kit::SharedString::from(format!("toast-action-{id}-Try Again"));
    for at in [new.rect(action, cx), new.rect(("toast-close", id), cx)] {
        assert!(at.0 >= 0. && at.1 >= 0. && at.0 + at.2 <= 640. && at.1 + at.3 <= 400., "{at:?} outside the window");
    }
    cx.update_window(new.window.into(), |_, window, cx| window.click(("toast-close", id), cx)).unwrap();
    cx.run_until_parked();
    new.frame(cx);
    assert_eq!(new.toasts(cx), []);
    let button = new.rect("terminal-try-again", cx);
    assert!(button.1 + button.3 <= 400., "{button:?}");
}
