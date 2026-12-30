//! The old window's session after `Taken`. Alone in its own binary: it counts the process's
//! terminal loop threads, so no other test may run one.
#![cfg(unix)]

mod host_common;
mod temp_home;

use std::sync::mpsc::channel;

use host_common::owner::*;
use host_common::{Control, Host, LIMIT, pid_alive};
use temp_home::temp_home_env;
use terminal::protocol::Role;
use terminal::{Palette, Rgb, Session, SessionConfig, SessionEvent, Size};

/// The threads of `alacritty_terminal`'s event loop.
/// Only Linux gives a process the names of its other threads without `unsafe`.
#[cfg(target_os = "linux")]
fn loops() -> usize {
    std::fs::read_dir("/proc/self/task")
        .unwrap()
        .flatten()
        .filter(|task| std::fs::read_to_string(task.path().join("comm")).is_ok_and(|name| name.trim() == "PTY reader"))
        .count()
}

// Bug: after `Taken` the old window reports "host lost", or keeps a loop thread per terminal (which would spin on the
// hung-up socket), or ends the shells as it closes its sessions.
#[test]
fn a_taken_session_exits_as_taken_its_loop_ends_and_its_drop_ends_no_shell() {
    let host = Host::start();
    let folder = Folder::new();
    let link = host.link();
    let grey = Rgb(0x80, 0x80, 0x80);
    let config = SessionConfig {
        shell: "/bin/sh".into(),
        folder: folder.path().into(),
        size: Size { cols: 80, lines: 24, cell_width: 8, cell_height: 17 },
        palette: Palette { ansi: [grey; 16], foreground: grey, background: Rgb(0, 0, 0) },
        host: Some(link.clone()),
        env: temp_home_env(folder.path()),
        deadline: None,
    };
    let (tell, exited) = channel();
    let seen = link.clone();
    let session = Session::start(config, move |event| {
        if event == SessionEvent::Exited {
            // What is true when the event is delivered.
            let _ = tell.send((seen.is_taken(), seen.is_lost()));
        }
    })
    .expect("sh starts");
    // A thread names itself, so its name can come after the start has returned.
    #[cfg(target_os = "linux")]
    wait_until("the loop's thread under its name, which this test counts by", || loops() == 1);

    let mut taker = Control::open(&host, Role::Attach);
    let list = taker.take(&host);
    let pid = list[0].shell_pid;
    host.track(pid);

    assert_eq!(exited.recv_timeout(LIMIT), Ok((true, false)), "(taken, lost) at the exit event");
    assert!(session.taken());
    assert!(!session.host_lost());
    #[cfg(target_os = "linux")]
    wait_until("the session's loop to end", || loops() == 0);
    drop(session);
    drop(link);
    assert_eq!(ids(&taker.sessions()), [1]);
    assert!(pid_alive(pid), "dropping a taken session ended its shell");
}
