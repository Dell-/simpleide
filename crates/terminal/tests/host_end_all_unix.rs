//! `HostLink::end_all` and the watch of a link's host, on a host that keeps its shells without an owner.
#![cfg(unix)]

mod host_common;
mod temp_home;

use std::sync::Arc;
use std::time::{Duration, Instant};

use host_common::{Host, pid_alive, wait_dead};
use temp_home::temp_home_env;
use terminal::{HostLink, Palette, Rgb, Session, SessionConfig, Size};

/// Far past every wait of these tests: the shells end because they were told to.
const BOUND: Duration = Duration::from_secs(600);
const CLOSE: Duration = Duration::from_secs(2);

struct Owned {
    host: Host,
    link: Arc<HostLink>,
    session: Session,
    pid: u32,
    _folder: tempfile::TempDir,
}

fn owned() -> Owned {
    let host = Host::start_with(|config| config.orphan = Some(BOUND));
    let folder = tempfile::tempdir().unwrap();
    let link = host.link();
    let grey = Rgb(0x80, 0x80, 0x80);
    let config = SessionConfig {
        shell: "/bin/sh".into(),
        folder: folder.path().into(),
        size: Size { cols: 80, lines: 24, cell_width: 8, cell_height: 17 },
        palette: Palette { ansi: [grey; 16], foreground: grey, background: grey },
        host: Some(link.clone()),
        env: temp_home_env(folder.path()),
        deadline: None,
    };
    let session = Session::start(config, |_| {}).expect("a shell");
    let pid = session.shell_pid().expect("its pid");
    host.track(pid);
    Owned { host, link, session, pid, _folder: folder }
}

fn soon() -> Instant {
    Instant::now() + CLOSE
}

// Break: no `EndAll`, or a connection the host never closes, so that a healthy host is taken for a hung one.
#[test]
fn end_all_ends_the_shells_and_the_host_which_closes_the_connection() {
    let owned = owned();
    let watch = owned.link.watch();
    owned.link.end_all();
    assert!(!watch.host_hangs(soon()), "a host that obeyed reads as hung");
    // With the session and the link still held: nothing but `end_all` has spoken.
    assert!(wait_dead(owned.pid, CLOSE), "the shell is still alive");
    assert!(owned.host.finished_within(CLOSE), "the host is still there");
}

// Break (guard): a drop that says `EndAll`, after which a panic of the window would end every shell.
#[test]
fn a_dropped_link_keeps_the_shells() {
    let owned = owned();
    // As while a panic unwinds: the session says no `End` of its own.
    std::mem::forget(owned.session);
    drop(owned.link);
    assert!(owned.host.still_running_after(Duration::from_millis(800)), "the host went");
    assert!(pid_alive(owned.pid), "the shell went");
    owned.host.stop.request();
}

// Break: a window that signals the host of shells another window has.
#[test]
fn a_link_whose_host_was_taken_is_not_hung_and_its_end_all_ends_nothing() {
    let owned = owned();
    let watch = owned.link.watch();
    let socket = owned.link.socket_name().unwrap().to_string();
    let adopted = HostLink::adopt(owned.host.runtime.path(), &socket, std::process::id(), soon(), &|| true).expect("a take");
    owned.link.end_all();
    assert!(!watch.host_hangs(soon()), "a taken link reads as hung");
    assert!(owned.host.still_running_after(Duration::from_millis(800)), "the host went");
    assert!(pid_alive(owned.pid), "the shell went");
    drop(adopted);
    owned.host.stop.request();
}
