//! End to end: real shells in the Terminal component (a temporary HOME through the fixture, MC-17) and
//! real `sleep` processes. The same pid lives after every way of cancelling and is gone within 2 s after a confirm;
//! the Restart popover reads a background-only terminal as running.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;

use super::*;
use super::close_support::Way;
use crate::components::updates::update_pill::{install_version, installed, setup};
use crate::components::updates::update_popover::write_script;

/// A folder with the script `go` (the program is `sleep 1000` in front, its pid in `pid<tag>`).
fn folder_with_go() -> (tempfile::TempDir, PathBuf) {
    let (guard, folder) = dir();
    std::fs::write(folder.join("go"), FOREVER).unwrap();
    (guard, folder)
}

/// Lets the frame run for a while (wall time, bounded) and checks the process is still there.
fn stays_alive(pid: u32, app: &Fixture, cx: &mut TestAppContext) {
    for _ in 0..20 {
        cx.run_until_parked();
        app.frame(cx);
        std::thread::sleep(Duration::from_millis(10));
        assert!(!process_gone(pid), "the program {pid} was ended");
    }
}

// Breaks: a way of cancelling that still ends the shell's process group (the close still happens, then the popover
// is only decoration). A bug. After each way the same `sleep` pid is alive, and the question names the
// real program: "sleep is running in sh 1."
#[gpui_kit::test]
fn the_same_sleep_lives_after_every_way_of_cancelling(cx: &mut TestAppContext) {
    let (_guard, folder) = folder_with_go();
    let app = open(cx, Some(&folder));
    let pid = start_program(&app, &folder, "a", cx);
    let ways: [Way; 4] = [
        ("Cancel", |app, cx| app.click("close-confirm-cancel", cx)),
        ("Escape", |app, cx| app.keys("escape", cx)),
        ("an outside click", |app, cx| app.click("field", cx)),
        ("a second click on the x", |app, cx| app.click(app.numbered("close", "sh 1", cx), cx)),
    ];
    for (name, cancel) in ways {
        app.close_tab("sh 1", cx);
        let lines = app.wait_tab_question(cx);
        assert_eq!(lines[1], "sleep is running in sh 1.", "{name}");
        cancel(&app, cx);
        assert!(app.tab_lines(cx).is_none(), "{name}");
        stays_alive(pid, &app, cx);
        assert_eq!(app.tabs(cx), ["sh 1"], "{name}");
    }
}

// Breaks: typed letters reach the shell while the popover is open (the keyboard is not the popover's), Enter right
// after opening does not cancel, or Space on Close Terminal does not end the group within 2 s and close the tab. A
// bug.
#[gpui_kit::test]
fn keys_stay_in_the_popover_enter_cancels_and_space_on_close_terminal_ends_the_group(cx: &mut TestAppContext) {
    let (_guard, folder) = folder_with_go();
    let app = open(cx, Some(&folder));
    let pid = start_program(&app, &folder, "a", cx);
    app.close_tab("sh 1", cx);
    app.wait_tab_question(cx);
    app.keys("x y z", cx);
    app.press_enter(cx);
    assert!(app.tab_lines(cx).is_none(), "Enter straight after opening = Cancel");
    stays_alive(pid, &app, cx);
    assert!(!app.terminal_text(cx).contains("xyz"), "the typed letters reached the PTY: {:?}", app.terminal_text(cx));

    app.close_tab("sh 1", cx);
    app.wait_tab_question(cx);
    app.press_key("tab", cx);
    app.press_key("space", cx);
    wait_until_gone(pid, Duration::from_secs(2));
    app.wait_until("the tab to close", cx, |this, cx| this.tabs(cx).is_empty());
}

// Breaks: the hook is missed, the question does not list both real terminals, a way of cancelling ends a shell, or
// Close Window leaves a process group behind. A bug. Expected: Cancel, Escape and the
// overlay keep both pids; Close Window leaves no process group within 2 s. The title bar's button is the way in for the confirm.
#[gpui_kit::test]
fn the_windows_question_keeps_both_sleeps_until_close_window_ends_them_within_two_seconds(cx: &mut TestAppContext) {
    let (_guard, folder) = folder_with_go();
    let app = open(cx, Some(&folder));
    let first = start_program(&app, &folder, "a", cx);
    app.click("new-terminal", cx);
    let second = start_program(&app, &folder, "b", cx);
    assert!(!app.system_close(cx));
    let lines = app.wait_window_question(cx);
    assert_eq!(
        lines,
        [
            "Close window?",
            "sleep is running in sh 1.",
            "sleep is running in sh 2.",
            "Closing the window ends them.",
            "Close Window",
            "Cancel",
        ]
    );
    let ways: [Way; 3] = [
        ("Cancel", |app, cx| app.click("close-dialog-cancel", cx)),
        ("Escape", |app, cx| app.keys("escape", cx)),
        ("the overlay", |app, cx| app.click_overlay(cx)),
    ];
    for (name, cancel) in ways {
        cancel(&app, cx);
        assert!(app.window_lines(cx).is_none(), "{name}");
        assert!(app.alive(cx), "{name}");
        stays_alive(first, &app, cx);
        stays_alive(second, &app, cx);
        app.title_bar_close(cx);
        app.wait_window_question(cx);
    }
    app.click("close-dialog-accept", cx);
    wait_until_gone(first, Duration::from_secs(2));
    wait_until_gone(second, Duration::from_secs(2));
    app.wait_closed(cx);
}

/// A terminal whose only program runs in the background.
const BACKGROUND_ROW: &str = "sleep is running in the background in sh 1.";

// Breaks: the Restart popover reads a terminal with only `sleep 100 &` as idle ("No program is running"), or its
// words changed. A bug (expected: "sleep is running in the background in sh 1.", from the
// terminal's busy_probe through the frame's row builder).
#[gpui_kit::test]
fn the_restart_popover_reads_a_background_only_terminal_as_running(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (_install_dir, install) = installed();
    install_version(&install, "0.3.1");
    write_script(&install.binary(), "exit 0");
    let (_guard, parent) = dir();
    let folder = parent.join("proj");
    std::fs::create_dir(&folder).unwrap();
    let shell = parent.join("sh");
    std::fs::write(&shell, "#!/bin/sh\necho $PPID > \"$(dirname \"$0\")/shellparent\"\nset -m\nsleep 100 &\nread line\n").unwrap();
    std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(0o755)).unwrap();
    let app = open_updating(
        cx,
        size(px(1280.), px(800.)),
        Some(&folder),
        shell.to_str().unwrap(),
        None,
        setup(&install, install.binary()),
    );
    app.wait_for_pill("Restart to Update", cx);
    app.open_popover_when_answered(cx);
    app.wait_within(Duration::from_secs(3), "the background job's row", cx, |this, cx| {
        this.popover(cx).is_some_and(|lines| lines.get(2).map(String::as_str) == Some(BACKGROUND_ROW))
    });
    let host = std::fs::read_to_string(parent.join("shellparent")).unwrap();
    assert_ne!(host.trim(), std::process::id().to_string(), "the shell runs in the window");
    let lines = app.popover(cx).unwrap();
    assert_eq!(lines[0], "Restart to update?");
    assert_eq!(lines[1], "0.3.1 is installed; this window still runs 0.3.0.");
    assert_eq!(lines[2], BACKGROUND_ROW);
}

// Breaks: Close All asks tab by tab or not at all, a way of cancelling ends a shell, or Close Terminals leaves
// a program running.
#[gpui_kit::test]
fn close_all_asks_once_and_close_terminals_ends_every_program(cx: &mut TestAppContext) {
    let (_guard, folder) = folder_with_go();
    let app = open(cx, Some(&folder));
    let first = start_program(&app, &folder, "a", cx);
    app.click("new-terminal", cx);
    app.frame(cx);
    let second = start_program(&app, &folder, "b", cx);
    app.click("new-terminal", cx);
    app.frame(cx);
    let ways: [Way; 3] = [
        ("Cancel", |app, cx| app.click("close-dialog-cancel", cx)),
        ("Escape", |app, cx| app.keys("escape", cx)),
        ("the overlay", |app, cx| app.click_overlay(cx)),
    ];
    for (name, cancel) in ways {
        app.close_from("sh 1", "close-all", cx);
        assert_eq!(
            app.wait_window_question(cx),
            [
                "Close 3 terminals?",
                "sleep is running in sh 1.",
                "sleep is running in sh 2.",
                "Closing these terminals ends them.",
                "Close Terminals",
                "Cancel"
            ],
            "{name}"
        );
        assert_eq!(app.window_focus(cx).as_deref(), Some("Cancel"), "{name}");
        app.frame(cx);
        cancel(&app, cx);
        app.frame(cx);
        assert!(app.window_lines(cx).is_none(), "{name}");
        stays_alive(first, &app, cx);
        stays_alive(second, &app, cx);
        assert_eq!(app.tabs(cx).len(), 3, "{name}");
    }
    app.close_from("sh 1", "close-all", cx);
    app.wait_window_question(cx);
    app.frame(cx);
    app.click("close-dialog-accept", cx);
    wait_until_gone(first, Duration::from_secs(2));
    wait_until_gone(second, Duration::from_secs(2));
    app.wait_until("the tabs to close", cx, |app, cx| app.tabs(cx).is_empty());
}
