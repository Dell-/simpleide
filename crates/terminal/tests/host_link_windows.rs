//! A window's `HostLink` against a host on a real Windows.
#![cfg(all(windows, feature = "test-support"))]

mod host_common;
mod windows_common;

use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

use host_common::{Host, LIMIT, pid_alive};
use terminal::{HostLink, Session, SessionConfig, SessionEvent, Size};
use windows_common::{cmd, config, enter, palette, powershell, temp_home_env, wait_for_exit, wait_for_text, wait_until};

fn open(host: &Host, shell: &str, folder: &Path, link: &Arc<HostLink>) -> (Session, Receiver<SessionEvent>) {
    let (tx, events) = channel();
    let config = SessionConfig { host: Some(link.clone()), env: temp_home_env(folder), ..config(shell, folder) };
    let session = Session::start(config, move |event| {
        let _ = tx.send(event);
    })
    .expect("the shell starts in the host");
    host.track(session.shell_pid().expect("the host told the pid"));
    (session, events)
}

/// A host whose shells are PowerShell that leaves the history of the PC's user alone.
fn powershell_host(folder: &Path) -> Host {
    let history = folder.join("history.txt");
    Host::start_with(|config| config.shell_arguments = powershell::arguments(&history))
}

fn powershell_path() -> String {
    powershell::windows_powershell().to_str().expect("the system folder is text").into()
}

// Bugs: a window on Windows that reaches no host, shows nothing, types nowhere or keeps the old width; a hosted
// PowerShell that writes a test's lines into the history of the PC's user.
#[test]
fn a_shell_in_a_host_answers_what_is_typed_and_takes_the_new_size() {
    let folder = tempfile::tempdir().unwrap();
    let host = powershell_host(folder.path());
    let link = host.link();
    let (session, _events) = open(&host, &powershell_path(), folder.path(), &link);

    enter(&session, "\"style=\" + (Get-PSReadLineOption).HistorySaveStyle");
    wait_for_text(&session, "style=SaveNothing");

    session.resize(Size { cols: 132, lines: 40, cell_width: 8, cell_height: 17 });
    enter(&session, "while ([Console]::WindowWidth -ne 132) { sleep -m 50 }; \"wi\" + \"de\"");
    wait_for_text(&session, "wide");
}

// Bug: a restart loses the terminals: the old window's end takes the shells with it, or the new one shows them empty
// or cannot type into them.
#[test]
fn a_second_window_takes_the_shells_with_their_screens() {
    let folder = tempfile::tempdir().unwrap();
    let host = powershell_host(folder.path());
    let old_link = host.link();
    let (old, _events) = open(&host, &powershell_path(), folder.path(), &old_link);
    let pid = old.shell_pid().unwrap();
    enter(&old, "\"be\" + \"fore\"");
    wait_for_text(&old, "before");
    let name = old_link.socket_name().unwrap().to_string();

    let (link, listed) =
        HostLink::adopt(host.runtime.path(), &name, std::process::id(), Instant::now() + LIMIT, &|| true).expect("adopt");
    wait_until("the old window to be told", || old.taken());
    drop(old);
    drop(old_link);

    let [info] = &listed[..] else { panic!("{listed:?}") };
    assert_eq!(info.shell_pid, pid);
    let session = Session::attach(&link, info.id, palette(), Instant::now() + LIMIT, |_| {}).expect("attach");
    wait_for_text(&session, "before");
    enter(&session, "\"af\" + \"ter $PID\"");
    wait_for_text(&session, &format!("after {pid}"));
}

// Bugs: an ended shell's tab stays as if it ran; a host, a shell or a socket left behind on the PC after the window.
#[test]
fn a_shells_end_is_told_and_after_the_window_the_host_ends_with_its_shells() {
    let folder = tempfile::tempdir().unwrap();
    let host = Host::start_with(|config| config.shell_arguments = vec!["/d".into()]);
    let link = host.link();
    let socket = host.socket();
    let (first, events) = open(&host, &cmd(), folder.path(), &link);
    let (second, _events) = open(&host, &cmd(), folder.path(), &link);
    let second_shell = second.shell_pid().unwrap();

    enter(&first, "exit 7");
    wait_for_exit(&events);
    assert!(link.has_exited(first.hosted().expect("a shell of the host").0), "the host did not tell");
    assert!(host.still_running_after(std::time::Duration::from_millis(300)), "the other shell keeps the host");

    drop((first, second, link));

    assert!(host.finished_within(LIMIT), "the host stays");
    assert!(!pid_alive(second_shell), "the shell is left behind");
    assert!(!socket.exists(), "the socket is left");
}
