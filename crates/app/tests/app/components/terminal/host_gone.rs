//! A tab whose shell went with its host, or was taken over, stays and says so.

use ::terminal::HostLink;
use contract::TerminalError;
use gpui_kit::Focusable as _;

use super::host_failures::{Broken, HOST, host_toast};
use super::host_hangs::signal;
use super::starting::advance;
use super::*;
use crate::frame::process_init::window_only;

const TABS: [&str; 2] = ["sh 1", "sh 2"];
const LOST: &str =
    "Its programs have ended. Restart Terminal starts a new shell in this tab; Close Terminal closes it.";

fn lost(tab: &str) -> [String; 2] {
    [format!("{tab} ended because the terminal host stopped."), LOST.into()]
}

fn taken(tab: &str) -> [String; 2] {
    let ways = "Its programs keep running there. Restart Terminal starts a new shell in this tab; Close Terminal \
                closes it.";
    [format!("{tab} was taken over by another program."), ways.into()]
}

/// A window with two terminals in one host, whose pid the helper records.
pub(super) fn two_shells(folder: &Path, cx: &mut TestAppContext) -> (Broken, Fixture) {
    let broken = Broken::new();
    broken.init(cx);
    broken.script_helper(&format!("exec '{HOST}' \"$@\""));
    let app = window_only(cx, Some(folder));
    app.click("new-terminal", cx);
    (broken, app)
}

pub(super) fn shell_pids(app: &Fixture, folder: &Path, cx: &mut TestAppContext) -> Vec<u32> {
    let pid = |tab: &str| {
        app.select_tab(tab, cx);
        let file = folder.join(tab.replace(' ', ""));
        app.run(&format!("echo $$ > {}", tab.replace(' ', "")), cx);
        app.wait_until(tab, cx, |_, _| std::fs::read_to_string(&file).is_ok_and(|pid| pid.ends_with('\n')));
        std::fs::read_to_string(file).unwrap().trim().parse().unwrap()
    };
    TABS.into_iter().map(pid).collect()
}

fn alive(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| !stat.contains(") Z "))
}

/// Kills the test's own host. The link removes the dead host's socket, but gives up soon on a busy PC: what it left
/// goes here.
fn kill_host(broken: &Broken, cx: &mut TestAppContext) {
    end_host(broken, &["-KILL"], cx);
}

/// Sends `signals` to the test's own host, the last of which ends it.
fn end_host(broken: &Broken, signals: &[&str], cx: &mut TestAppContext) {
    let hosts = broken.user.hosts();
    let [host] = hosts[..] else { panic!("one host: {hosts:?}") };
    let socket = socket_of(broken, host);
    signals.iter().for_each(|name| signal(name, host));
    let started = Instant::now();
    while alive(host) {
        assert!(started.elapsed() < Duration::from_secs(5), "the host is still there");
        advance(cx, 10);
    }
    let _ = std::fs::remove_file(broken.runtime().join(socket));
}

fn socket_of(broken: &Broken, host: u32) -> String {
    let prefix = format!("terminal-host-{host}-");
    let entries = std::fs::read_dir(broken.runtime()).unwrap();
    let mut names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    names.find(|name| name.starts_with(&prefix)).expect("the host's socket")
}

fn wait_for_lines(app: &Fixture, tab: &str, lines: [String; 2], cx: &mut TestAppContext) {
    app.select_tab(tab, cx);
    app.wait_until(tab, cx, |app, cx| app.not_started(cx).as_ref() == Some(&lines));
}

fn focused(app: &Fixture, cx: &mut TestAppContext) -> bool {
    cx.update_window(app.window.into(), |_, window, cx| {
        let tab = app.app.read(cx).active_view(cx).unwrap().downcast::<TerminalTab>().unwrap();
        tab.focus_handle(cx).is_focused(window)
    })
    .unwrap()
}

// Breaks (bug): tabs vanishing with the user's context; a question about programs that are already gone; a session,
// and with it the dead link, kept by the tab; an agent told of a terminal that has no shell.
#[gpui_kit::test]
fn a_killed_host_leaves_its_tabs_until_the_user_restarts_or_closes_them(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let (broken, app) = two_shells(&folder, cx);
    let shells = shell_pids(&app, &folder, cx);
    let views = TABS.map(|tab| {
        app.select_tab(tab, cx);
        cx.update(|cx| app.shell(cx)).unwrap().downgrade()
    });
    let terminals = app.ports(cx).terminals;
    let targets: Vec<_> = cx.update(|cx| terminals.list(cx).unwrap()).into_iter().map(|row| row.target).collect();
    assert_eq!(targets.len(), 2);

    kill_host(&broken, cx);
    for tab in TABS {
        wait_for_lines(&app, tab, lost(tab), cx);
        assert!(focused(&app, cx), "{tab}");
        app.keys("a enter", cx);
        assert_eq!(app.not_started(cx), Some(lost(tab)));
        let area = app.rect("terminal-not-started", cx);
        app.right_click((area.0 + area.2 / 2., area.1 + area.3 / 2.), cx);
        assert!(!app.shows("terminal-menu", cx), "{tab}: no Copy and no Paste");
    }
    assert_eq!(app.tabs(cx), TABS);
    assert!(app.toasts(cx).is_empty(), "{:?}", app.toasts(cx));
    assert!(views.iter().all(|view| view.upgrade().is_none()), "a session is kept");
    assert!(cx.update(|cx| terminals.list(cx).unwrap()).is_empty());
    for target in &targets {
        cx.update(|cx| assert_eq!(terminals.read(target, 10, cx).err(), Some(TerminalError::Gone)));
    }
    advance(cx, 5000);
    assert_eq!((broken.pids().len(), broken.user.hosts()), (1, Vec::new()), "a host started by itself");
    assert!(shells.iter().all(|pid| !alive(*pid)), "{shells:?}");

    app.select_tab("sh 1", cx);
    app.click("restart-terminal", cx);
    app.wait_until("the new shell", cx, |app, cx| cx.update(|cx| app.shell(cx).is_some()));
    app.run("echo back", cx);
    app.wait_for_line("back", cx);
    assert_eq!(broken.pids().len(), 2);
    app.select_tab("sh 2", cx);
    assert_eq!(app.not_started(cx), Some(lost("sh 2")));
    app.close_tab("sh 2", cx);
    app.wait_until("the close", cx, |app, cx| app.tabs(cx) == ["sh 1"]);

    kill_host(&broken, cx);
    wait_for_lines(&app, "sh 1", lost("sh 1"), cx);
    app.system_close(cx);
    app.wait_closed(cx);
    broken.nothing_is_left(cx);
}

fn every_tab_says_that_the_host_stopped(app: Fixture, broken: &Broken, cx: &mut TestAppContext) {
    for tab in TABS {
        wait_for_lines(&app, tab, lost(tab), cx);
    }
    assert_eq!(app.tabs(cx), TABS);
    app.system_close(cx);
    app.wait_closed(cx);
    broken.nothing_is_left(cx);
}

// Breaks (bug): a frozen tab that says nothing: the connection of a host that died over unread keys answers with an
// error where that of an idle one answers with its end.
#[gpui_kit::test]
fn a_host_killed_over_keys_it_never_read_leaves_its_tabs_saying_so(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let (broken, app) = two_shells(&folder, cx);
    shell_pids(&app, &folder, cx);
    // What the app has sent so far is read.
    std::thread::sleep(Duration::from_millis(200));
    let [host] = broken.user.hosts()[..] else { panic!("one host") };
    signal("-STOP", host);
    for tab in TABS {
        app.select_tab(tab, cx);
        app.keys("a b c", cx);
    }
    // The terminal's own thread writes the keys.
    std::thread::sleep(Duration::from_millis(200));
    kill_host(&broken, cx);
    every_tab_says_that_the_host_stopped(app, &broken, cx);
}

// Breaks (bug): tabs that close one by one, as if the user had left their shells, when the host is asked to stop.
#[gpui_kit::test]
fn a_host_that_is_asked_to_stop_leaves_its_tabs_saying_so(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::write(folder.join("go"), format!("trap '' HUP\n{FOREVER}")).unwrap();
    let (broken, app) = two_shells(&folder, cx);
    shell_pids(&app, &folder, cx);
    // The first shell goes at once, this one when the host kills it.
    start_program(&app, &folder, "1", cx);
    end_host(&broken, &["-TERM"], cx);
    every_tab_says_that_the_host_stopped(app, &broken, cx);
}

// Breaks (bug): the user's kept place closed by a failed restart; "the host stopped" shown for a start that failed.
#[gpui_kit::test]
fn a_restart_that_fails_after_a_killed_host_says_that_the_terminal_did_not_start(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let (broken, app) = two_shells(&folder, cx);
    app.wait_for_shells(cx);
    kill_host(&broken, cx);
    for tab in TABS {
        wait_for_lines(&app, tab, lost(tab), cx);
    }
    broken.script_helper("exit 3");

    app.select_tab("sh 1", cx);
    app.click("restart-terminal", cx);
    let ways = "Restart Terminal tries again and says why if it fails; Close Terminal closes this tab.";
    wait_for_lines(&app, "sh 1", ["sh 1 did not start.".into(), ways.into()], cx);
    assert_eq!(app.toasts(cx), [host_toast("Cannot start the terminal host: it ended at once (exit status: 3).")]);
    assert_eq!(app.tabs(cx), TABS);
    broken.nothing_is_left(cx);
}

// Breaks (bug): terminals frozen without a word.
#[gpui_kit::test]
fn a_second_link_that_takes_the_shells_leaves_the_tabs_saying_so(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let (broken, app) = two_shells(&folder, cx);
    let mut shells = shell_pids(&app, &folder, cx);
    let typed = folder.join("typed");
    app.run("cat > typed", cx);
    app.wait_until("cat", cx, |_, _| typed.exists());
    let hosts = broken.user.hosts();
    let [host] = hosts[..] else { panic!("one host: {hosts:?}") };
    let deadline = Instant::now() + Duration::from_secs(5);
    let (link, sessions) = HostLink::adopt(&broken.runtime(), &socket_of(&broken, host), host, deadline).unwrap();
    let mut held: Vec<u32> = sessions.iter().map(|session| session.shell_pid).collect();
    held.sort_unstable();
    shells.sort_unstable();
    assert_eq!(held, shells);

    for tab in TABS {
        wait_for_lines(&app, tab, taken(tab), cx);
        app.keys("x enter", cx);
    }
    advance(cx, 500);
    assert!(app.toasts(cx).is_empty(), "{:?}", app.toasts(cx));
    assert_eq!(app.tabs(cx), TABS);
    assert!(shells.iter().all(|pid| alive(*pid)), "a shell ended: {shells:?}");
    assert_eq!(std::fs::read_to_string(&typed).unwrap(), "", "a key reached a shell");
    assert_eq!(broken.pids().len(), 1);

    drop(link);
    broken.nothing_is_left(cx);
}
