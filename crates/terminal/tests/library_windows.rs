//! A planted `conpty.dll` is never loaded, on a real Windows. Each case is a new process: the rule holds for a
//! process's whole life.
#![cfg(all(windows, feature = "test-support"))]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

mod windows_common;

use alacritty_terminal::event::WindowSize;
use alacritty_terminal::tty;
use terminal::{StartError, set_test_library_rule_fails};
use windows_common::{cmd, enter, start, try_start, wait_for_text};

/// The folder of the case; without it a helper is a test that does nothing.
const CASE: &str = "TERMINAL_LIBRARY_CASE";

fn case_folder() -> Option<PathBuf> {
    std::env::var_os(CASE).map(PathBuf::from)
}

/// The positive control: what the library that opens our pseudoconsoles does when nothing restricts it.
#[test]
fn helper_opens_a_pseudoconsole_without_the_rule() {
    if case_folder().is_none() {
        return;
    }
    let options = tty::Options {
        shell: Some(tty::Shell::new(cmd(), vec!["/d".into(), "/c".into(), "exit".into()])),
        ..tty::Options::default()
    };
    let size = WindowSize { num_lines: 24, num_cols: 80, cell_width: 8, cell_height: 17 };

    let opened = std::panic::catch_unwind(|| drop(tty::new(&options, size, 0)));

    assert!(opened.is_err(), "the planted library's refusal is what ends the start");
}

#[test]
fn helper_opens_a_terminal() {
    let Some(folder) = case_folder() else {
        return;
    };
    let (session, _events) = start(&cmd(), &["/d"], &folder);
    enter(&session, "echo ma^rk");
    wait_for_text(&session, "mark");
}

#[test]
fn helper_is_refused_the_rule() {
    let Some(folder) = case_folder() else {
        return;
    };
    for refused in [true, false] {
        set_test_library_rule_fails(refused);
        let started = try_start(&cmd(), vec!["/d".into()], &folder);
        assert!(matches!(started, Err(StartError::Shell { .. })), "the call refused: {refused}");
    }
}

/// Where the library is planted, below the case's folder, and the entry of `Path` that leads there.
struct Place {
    name: &'static str,
    library: &'static str,
    path_entry: fn(&Path) -> Option<PathBuf>,
}

const PLACES: [Place; 3] = [
    Place { name: "the current folder", library: "current", path_entry: |_| None },
    Place { name: "a folder of Path", library: "listed", path_entry: |dir| Some(dir.join("listed")) },
    Place { name: "a relative folder of Path", library: r"current\relative", path_entry: |_| Some("relative".into()) },
];

/// Runs `helper` in a process of its own with the library planted at `place`, and tells whether it was loaded.
fn loads(helper: &str, place: &Place) -> bool {
    let dir = tempfile::tempdir().unwrap();
    let current = dir.path().join("current");
    let library = dir.path().join(place.library);
    std::fs::create_dir_all(&current).unwrap();
    std::fs::create_dir_all(&library).unwrap();
    let program = std::env::current_exe().unwrap();
    std::fs::copy(program.with_file_name("marker_conpty.dll"), library.join("conpty.dll")).unwrap();
    let note = dir.path().join("note");
    let inherited = std::env::var_os("Path").unwrap();
    let path = std::env::join_paths((place.path_entry)(dir.path()).into_iter().chain(std::env::split_paths(&inherited)));

    let ran = Command::new(program)
        .args(["--exact", helper])
        .current_dir(current)
        .env(CASE, dir.path())
        .env("CONPTY_NOTE", &note)
        .env("Path", path.unwrap())
        .stdin(Stdio::null())
        .output()
        .unwrap();

    let said = String::from_utf8_lossy(&ran.stdout);
    assert!(ran.status.success() && said.contains("1 passed"), "{}: {said}", place.name);
    note.exists()
}

#[test]
fn without_the_rule_a_planted_library_is_loaded() {
    for place in &PLACES {
        assert!(loads("helper_opens_a_pseudoconsole_without_the_rule", place), "{}", place.name);
    }
}

#[test]
fn a_terminal_loads_no_planted_library() {
    for place in &PLACES {
        assert!(!loads("helper_opens_a_terminal", place), "{}", place.name);
    }
}

#[test]
fn a_refused_rule_means_no_pseudoconsole_at_any_start() {
    assert!(!loads("helper_is_refused_the_rule", &PLACES[0]));
}
