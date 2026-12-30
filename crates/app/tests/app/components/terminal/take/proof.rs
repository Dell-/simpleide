//! A take proves the host's process first, and a second adoption starts clean.

use super::giving_up::press_try_again;
use super::pressed::through;
use super::slow::{Relay, assert_attached, close_waiting, session_of, wait_for_names};
use super::waits::in_old_window;
use super::*;

const TABS: [&str; 2] = ["sh 1", "sh 2"];

fn of_another_process(mut given: Adopted) -> Adopted {
    given.alive[0].start += 1;
    given
}

// Breaks (bug): a take from another process that has the host's pid.
#[gpui_kit::test]
fn the_first_take_when_the_hosts_pid_is_another_process_says_the_host_is_gone(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let relay = Relay::new(&user, &line);
    let new = window_only(cx, None);

    let take = adopt(&new, of_another_process(through(&relay)), cx);
    open_folder(&new, &old.folder, cx);
    finish(&new, take, cx);

    assert_both_tabs_lost(&new, cx);
    assert_eq!(relay.takes(), 0);
    assert!(!taken(&old.app, cx));
}

// Breaks (bug): a living host called gone because the one before it was; terminals that cannot be taken then.
#[gpui_kit::test]
fn an_adoption_after_one_of_a_gone_host_says_nothing_of_that_host(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let new = window_only(cx, None);
    let gone = of_another_process(adopted(&line.encode(), &[old.host], Duration::from_secs(20)));
    let take = adopt(&new, gone, cx);
    finish(&new, take, cx);

    let stopped = Stopped::pid(old.host);
    let given = adopted(&line.encode(), &[old.host], Duration::from_millis(500));
    let until = given.until;
    let take = adopt(&new, given, cx);
    open_folder(&new, &old.folder, cx);
    wait_for_names(&new, &TABS, cx);
    std::thread::sleep(until.saturating_duration_since(Instant::now()));
    finish(&new, take, cx);
    new.wait_for_shells(cx);
    drop(stopped);

    for tab in TABS {
        new.select_tab(tab, cx);
        assert_eq!(new.not_started(cx), Some(in_old_window(tab)));
    }
    let both = "2 terminals are still in the old window: the terminals' background process did not answer.";
    press_try_again(&new, both, cx);
    assert_attached(&new, &old, &line, &TABS, cx);
}

// Breaks (bug): a program that lives on after its tab was closed, because the take before this one did not list it.
#[gpui_kit::test]
fn a_tab_closed_before_a_second_take_has_answered_ends_its_shell(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let run = user.root.join("run");
    let runtime = crate::frame::test_facts(&[("XDG_RUNTIME_DIR", run.as_os_str())]).runtime().unwrap();
    let env = crate::temp_home::temp_home_env(&user.root);
    let empty = HostLink::start(&runtime, || ::terminal::host::spawn(Path::new(HOST), &runtime, &env), &|| true)
        .expect("a host");
    let socket = empty.socket_name().expect("a socket").to_string();
    let first = StateLine { protocol: PROTOCOL, host_pid: empty.host_pid(), socket, sessions: Vec::new() }.encode();
    let new = window_only(cx, None);
    let take = adopt(&new, adopted(&first, &[empty.host_pid()], Duration::from_secs(10)), cx);
    finish(&new, take, cx);

    let relay = Relay::new(&user, &line);
    relay.hold_take(true);
    let take = adopt(&new, through(&relay), cx);
    open_folder(&new, &old.folder, cx);
    wait_for_names(&new, &TABS, cx);
    close_waiting(&new, "sh 1", cx);
    relay.hold_take(false);
    finish(&new, take, cx);

    wait_until_gone(session_of(&line, "sh 1").1, Duration::from_secs(5));
}
