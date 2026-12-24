//! `SessionConfig.env`: more variables for the shell, applied after the terminal's own, on both paths
//! (direct, and over an in-process host through a `HostLink`). The shell's HOME and the four `XDG_*_HOME` are the test's
//! own temporary folders: nothing a test starts touches the user's HOME. Linux.
#![cfg(unix)]

mod host_common;
mod temp_home;

use std::path::Path;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use host_common::Host;
use temp_home::temp_home_env;
use terminal::{Palette, Rgb, Session, SessionConfig, Size};

const LIMIT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug)]
enum Mode {
    Direct,
    Hosted,
}

/// A started shell (`/bin/sh`) with `env`; the session ends before the host does.
struct Rig {
    session: Session,
    _host: Option<Host>,
}

fn start(mode: Mode, folder: &Path, env: Vec<(String, String)>) -> Rig {
    let host = match mode {
        Mode::Direct => None,
        Mode::Hosted => Some(Host::start()),
    };
    let link = host.as_ref().map(Host::link);
    let grey = Rgb(0x80, 0x80, 0x80);
    let config = SessionConfig {
        shell: "/bin/sh".into(),
        folder: folder.into(),
        size: Size { cols: 100, lines: 24, cell_width: 8, cell_height: 17 },
        palette: Palette { ansi: [grey; 16], foreground: grey, background: Rgb(0, 0, 0) },
        host: link,
        env,
        deadline: None,
    };
    let (tx, _rx) = channel();
    let session = Session::start(config, move |event| {
        let _ = tx.send(event);
    })
    .expect("sh starts");
    Rig { session, _host: host }
}

fn screen_text(session: &Session) -> String {
    session.frame().text.iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join("\n")
}

fn wait_for_text(session: &Session, needle: &str) {
    let started = Instant::now();
    while !screen_text(session).contains(needle) {
        assert!(started.elapsed() < LIMIT, "timed out waiting for {needle:?}; the screen shows:\n{}", screen_text(session));
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn run(session: &Session, command: &str) {
    session.write(format!("{command}\n").into_bytes());
}

/// Each scenario is a function of the mode; both modes are tests of their own.
macro_rules! both_modes {
    ($($name:ident => $scenario:ident),* $(,)?) => {
        mod direct { $( #[test] fn $name() { super::$scenario(super::Mode::Direct) } )* }
        mod hosted { $( #[test] fn $name() { super::$scenario(super::Mode::Hosted) } )* }
    };
}

both_modes! {
    the_shell_sees_the_temporary_home_and_the_four_xdg_folders => temporary_home,
    env_wins_over_the_terminals_own_variables => env_wins,
    an_empty_env_leaves_the_shell_with_the_terminals_own_variables_and_the_processs_home => empty_env,
}

// Breaks: `env` is dropped on one path (the direct `open_pty(.., HashMap::new(), ..)`, or the hosted `Spawn { env:
// Vec::new() }`): the shell gets the process's HOME, here the user's. A bug. The shell prints each of the five
// variables; the expected values are the helper's pairs, and the HOME differs from the
// test process's, so the test is not met by an inherited value.
fn temporary_home(mode: Mode) {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().canonicalize().unwrap();
    let env = temp_home_env(&folder.join("temp"));
    let names = ["HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME"];
    assert_eq!(env.len(), 5, "the helper gives the five variables: {env:?}");
    let process_home = std::env::var("HOME").unwrap_or_default();
    assert_ne!(env.iter().find(|(n, _)| n == "HOME").map(|(_, v)| v.as_str()), Some(process_home.as_str()), "HOME is a temporary one");
    let rig = start(mode, &folder, env.clone());
    for name in names {
        run(&rig.session, &format!("echo \"V:{name}=${name}\""));
    }
    for (name, value) in &env {
        wait_for_text(&rig.session, &format!("V:{name}={value}"));
    }
}

// Breaks: `env` is applied before the terminal's own variables (TERM is then reset to `xterm-256color`), or merged
// into a copy that is not used. A bug ("applied after the terminal's own").
fn env_wins(mode: Mode) {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().canonicalize().unwrap();
    let rig = start(mode, &folder, vec![("TERM".into(), "dumb".into())]);
    run(&rig.session, "echo \"T:TERM=$TERM\"");
    wait_for_text(&rig.session, "T:TERM=dumb");
}

// Breaks: an empty `env` changes the shell's variables (HOME blanked, the terminal's TERM lost). A bug: production
// passes none and must change nothing: the terminal's own TERM and the process's own HOME.
fn empty_env(mode: Mode) {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().canonicalize().unwrap();
    let process_home = std::env::var("HOME").expect("the test process has a HOME");
    let rig = start(mode, &folder, Vec::new());
    run(&rig.session, "echo \"E:TERM=$TERM\"; echo \"E:HOME=$HOME\"");
    wait_for_text(&rig.session, "E:TERM=xterm-256color");
    wait_for_text(&rig.session, &format!("E:HOME={process_home}"));
}
