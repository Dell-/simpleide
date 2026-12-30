//! A terminal's tab before its shell: the wait, what is typed meanwhile, close and a failed start.

use std::sync::{Arc, Condvar, Mutex};

use contract::TerminalError;

use super::*;

/// Holds the starts of the terminals: each takes one permit before it begins.
pub(crate) struct Gate(Arc<(Mutex<Permits>, Condvar)>);

#[derive(Default)]
struct Permits {
    free: usize,
    asked: usize,
}

impl Gate {
    pub(crate) fn install(cx: &mut TestAppContext) -> Self {
        let shared: Arc<(Mutex<Permits>, Condvar)> = Arc::default();
        let held = shared.clone();
        cx.update(|cx| {
            terminal_component::test_support::before_start(cx, move |_| {
                let (permits, freed) = &*held;
                let mut permits = permits.lock().unwrap();
                permits.asked += 1;
                while permits.free == 0 {
                    permits = freed.wait(permits).unwrap();
                }
                permits.free -= 1;
            });
        });
        Self(shared)
    }

    pub(crate) fn release(&self, count: usize) {
        let (permits, freed) = &*self.0;
        let mut permits = permits.lock().unwrap();
        permits.free = permits.free.saturating_add(count);
        freed.notify_all();
    }

    /// How many starts have begun.
    pub(super) fn begun(&self) -> usize {
        self.0.0.lock().unwrap().asked
    }
}

impl Drop for Gate {
    fn drop(&mut self) {
        self.release(usize::MAX);
    }
}

/// A shell that says nothing until the file `go` is there, then writes every byte it gets to `got`.
pub(crate) fn silent_shell(folder: &Path) -> String {
    use std::os::unix::fs::PermissionsExt as _;
    let (path, at) = (folder.join("silent"), folder.display());
    let script = format!(
        "#!/bin/sh\necho $$ >> {at}/pids\nwhile [ ! -e {at}/go ]; do sleep 0.01; done\nstty raw -echo\n\
         printf READY\nexec cat >> {at}/got\n"
    );
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path.to_string_lossy().into_owned()
}

pub(super) fn advance(cx: &mut TestAppContext, millis: u64) {
    cx.executor().advance_clock(Duration::from_millis(millis));
    cx.run_until_parked();
}

impl Fixture {
    pub(super) fn wait_for_shell_view(&self, cx: &mut TestAppContext) {
        self.wait_until("the shell", cx, |this, cx| cx.update(|cx| this.shell(cx).is_some()));
    }

    fn paste_keys(&self, text: &str, cx: &mut TestAppContext) {
        cx.write_to_clipboard(ClipboardItem::new_string(text.into()));
        self.keys("ctrl-shift-v", cx);
    }

    /// Lets the silent shell speak and waits until it got exactly `bytes`.
    pub(super) fn wait_for_got(&self, folder: &Path, bytes: &str, cx: &mut TestAppContext) {
        std::fs::write(folder.join("go"), "").unwrap();
        let got = || std::fs::read_to_string(folder.join("got")).unwrap_or_default();
        let started = Instant::now();
        while got() != bytes {
            assert!(started.elapsed() < Duration::from_secs(5), "the shell got {:?}", got());
            cx.run_until_parked();
            self.frame(cx);
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// Closes the window's one terminal. The close first asks on another thread what runs in it, and then the user when the
/// script's own `sleep` runs at that moment or the answer is not known.
fn close_the_last(app: &Fixture, cx: &mut TestAppContext) {
    app.close_tab("silent 1", cx);
    app.wait_until("the close or its question", cx, |this, cx| {
        this.tabs(cx).is_empty() || this.tab_lines(cx).is_some()
    });
    if !app.tabs(cx).is_empty() {
        app.click("close-confirm-accept", cx);
        app.wait_until("the close", cx, |this, cx| this.tabs(cx).is_empty());
    }
}

/// Closes the last terminal; then no silent shell may run, the one of a terminal given up while it waited included.
pub(super) fn close_the_last_and_expect_no_shell(app: &Fixture, folder: &Path, cx: &mut TestAppContext) {
    close_the_last(app, cx);
    let pids = std::fs::read_to_string(folder.join("pids")).unwrap();
    assert!(!pids.is_empty());
    #[cfg(unix)]
    for pid in pids.lines() {
        wait_until_gone(pid.parse().unwrap(), Duration::from_secs(5));
    }
}

/// The window's one terminal, held before its start.
pub(super) fn held(cx: &mut TestAppContext, shell: &str, folder: &Path) -> (Gate, Fixture) {
    let gate = Gate::install(cx);
    let app = open_with(cx, Some(folder), shell, None);
    (gate, app)
}

// Breaks: a frozen window, a flash at every open, a spinner off the centre or left behind, a Restart Terminal that
// starts a second shell, a tab that jumps when its shell comes.
#[gpui_kit::test]
fn a_tab_stands_at_once_and_spins_after_200_ms_until_its_shell(cx: &mut TestAppContext) {
    for window_size in [size(px(1280.), px(800.)), size(px(640.), px(400.))] {
        let (_guard, folder) = dir();
        let gate = Gate::install(cx);
        let app = open_sized(cx, window_size, Some(&folder), "/bin/sh", None);
        assert_eq!(app.tabs(cx), ["sh 1"]);
        assert!(app.terminal_focused(cx));
        let tab = app.rect(app.numbered("tab", "sh 1", cx), cx);
        advance(cx, 199);
        app.frame(cx);
        assert!(!app.shows("terminal-spinner", cx));
        assert!(!app.first_strip(cx).actions[0].disabled);
        advance(cx, 1);
        app.frame(cx);
        let (area, spinner) = (app.rect("terminal-waiting", cx), app.rect("terminal-spinner", cx));
        assert_eq!((spinner.2, spinner.3), (24., 24.));
        assert!((spinner.0 + 12. - area.0 - area.2 / 2.).abs() <= 1., "{spinner:?} in {area:?}");
        assert!((spinner.1 + 12. - area.1 - area.3 / 2.).abs() <= 1., "{spinner:?} in {area:?}");
        let restart = app.first_strip(cx).actions.into_iter().next().unwrap();
        assert!(restart.disabled);
        assert_eq!(restart.tooltip, "Restart Terminal: the terminal is starting");
        app.click("restart-terminal", cx);
        assert_eq!(app.restart_confirm(cx), None);

        gate.release(1);
        app.wait_for_shell_view(cx);
        app.frame(cx);
        assert!(!app.shows("terminal-spinner", cx) && !app.shows("terminal-waiting", cx));
        assert!(!app.first_strip(cx).actions[0].disabled);
        assert_eq!(app.rect(app.numbered("tab", "sh 1", cx), cx), tab);
        assert!(app.terminal_focused(cx));
        assert_eq!(gate.begun(), 1, "the press on Restart started nothing");
        app.run("echo here", cx);
        app.wait_for_line("here", cx);
    }
}

// Breaks: a + that waits for the shell before it, a second tab whose shell starts before the first one's.
#[gpui_kit::test]
fn plus_stays_while_a_terminal_waits_and_the_shells_start_in_the_order_pressed(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let (gate, app) = held(cx, "/bin/sh", &folder);
    advance(cx, 200);
    app.frame(cx);
    app.click("new-terminal", cx);
    assert_eq!(app.tabs(cx), ["sh 1", "sh 2"]);

    gate.release(1);
    app.select_tab("sh 1", cx);
    app.wait_for_shell_view(cx);
    assert_eq!(cx.update(|cx| terminal_component::test_support::starting(app.app.read(cx).parts(), cx)), 1);
    app.select_tab("sh 2", cx);
    assert!(cx.update(|cx| app.shell(cx)).is_none(), "the second shell is still behind the first");
}

// Breaks: a button that blinks at each New Terminal, a spinner for a shell that was there in time.
#[gpui_kit::test]
fn a_shell_there_within_200_ms_never_shows_a_spinner(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let (gate, app) = held(cx, "/bin/sh", &folder);
    advance(cx, 50);
    gate.release(1);
    app.wait_for_shell_view(cx);
    advance(cx, 300);
    app.frame(cx);
    assert!(!app.shows("terminal-spinner", cx));
    assert!(!app.first_strip(cx).actions[0].disabled);
}

// Breaks: lost first keys; "sl" for "ls", keys typed after the shell's arrival overtaking those held from before it;
// Enter running ahead of a held paste.
#[gpui_kit::test]
fn what_is_typed_before_the_first_output_reaches_the_shell_once_and_in_order(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let shell = silent_shell(&folder);
    let (gate, app) = held(cx, &shell, &folder);
    app.keys("l tab", cx);
    assert!(app.terminal_focused(cx), "Tab goes to the terminal, not to the next control");
    gate.release(1);
    app.wait_for_shell_view(cx);
    app.keys("s", cx);
    app.paste_keys("XY", cx);
    app.keys("enter", cx);
    let terminals = app.ports(cx).terminals;
    cx.update(|cx| {
        let target = terminals.list(cx).unwrap().remove(0).target;
        terminals.paste(&target, "Z", cx).unwrap();
        terminals.enter(&target, cx).unwrap();
    });
    app.wait_for_got(&folder, "l\tsXY\rZ\r", cx);
    app.keys("k", cx);
    app.wait_for_got(&folder, "l\tsXY\rZ\rk", cx);
}

// Breaks: a command changed by a hole in its middle; a lone Enter that runs what the user typed; a key that runs
// ahead of the 256 held ones.
#[gpui_kit::test]
fn nothing_is_taken_after_the_first_key_that_does_not_fit(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let shell = silent_shell(&folder);
    let (gate, app) = held(cx, &shell, &folder);
    for _ in 0..256 {
        app.keys("a", cx);
    }
    app.keys("b enter", cx);
    gate.release(1);
    app.wait_for_shell_view(cx);
    app.keys("c enter", cx);
    let terminals = app.ports(cx).terminals;
    cx.update(|cx| {
        let target = terminals.list(cx).unwrap().remove(0).target;
        assert!(matches!(terminals.enter(&target, cx), Err(TerminalError::Refused(_))));
        assert!(matches!(terminals.paste(&target, "d", cx), Err(TerminalError::Refused(_))));
    });
    let held = "a".repeat(256);
    app.wait_for_got(&folder, &held, cx);
    app.keys("e", cx);
    app.wait_for_got(&folder, &format!("{held}e"), cx);
}

// Breaks: part of a paste that is too large is run, or the Enter behind it.
#[gpui_kit::test]
fn a_paste_above_one_megabyte_is_not_held_at_all(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let shell = silent_shell(&folder);
    let (gate, app) = held(cx, &shell, &folder);
    let terminals = app.ports(cx).terminals;
    cx.update(|cx| {
        let target = terminals.list(cx).unwrap().remove(0).target;
        let large = "x".repeat((1 << 20) + 1);
        assert!(matches!(terminals.paste(&target, &large, cx), Err(TerminalError::Refused(_))));
        assert!(matches!(terminals.enter(&target, cx), Err(TerminalError::Refused(_))));
    });
    app.keys("enter", cx);
    gate.release(1);
    app.wait_for_shell_view(cx);
    app.wait_until("the script", cx, |_, _| folder.join("pids").exists());
    app.wait_for_got(&folder, "", cx);
    // A paste is taken again only once the queue is sent.
    let terminals = app.ports(cx).terminals;
    app.wait_until("the first output", cx, |_, cx| {
        cx.update(|cx| {
            let target = terminals.list(cx).unwrap().remove(0).target;
            terminals.paste(&target, "p", cx).is_ok()
        })
    });
    app.keys("f", cx);
    app.wait_for_got(&folder, "pf", cx);
}

// Breaks: a copied text that runs at once because it was encoded before the shell was ready.
#[gpui_kit::test]
fn a_held_paste_is_encoded_for_the_shell_that_takes_it(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;
    let (_guard, folder) = dir();
    let shell = folder.join("interactive");
    std::fs::write(&shell, "#!/bin/sh\nexec bash --noprofile --norc -i\n").unwrap();
    std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(0o755)).unwrap();
    let (gate, app) = held(cx, shell.to_str().unwrap(), &folder);
    app.paste_keys("echo one >> ran\necho two >> ran", cx);
    gate.release(1);
    app.wait_for_shell_view(cx);
    app.wait_for_text("echo two", cx);
    std::thread::sleep(Duration::from_millis(300));
    assert!(!folder.join("ran").exists(), "nothing runs before Enter");
    app.keys("enter", cx);
    app.wait_until("both commands", cx, |_, _| {
        std::fs::read_to_string(folder.join("ran")).is_ok_and(|text| text == "one\ntwo\n")
    });
}

// Breaks: a shell that runs with no tab; typed text delivered to another terminal of the same name.
#[gpui_kit::test]
fn a_tab_closed_while_it_waits_takes_its_shell_and_its_keys_with_it(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let shell = silent_shell(&folder);
    let (gate, app) = held(cx, &shell, &folder);
    app.wait_until("the start under way", cx, |_, _| gate.begun() == 1);
    app.keys("s e c r e t", cx);
    app.close_tab("silent 1", cx);
    assert!(app.tabs(cx).is_empty());
    assert_eq!(app.restart_confirm(cx), None);
    app.click("new-terminal-empty", cx);
    assert_eq!(app.tabs(cx), ["silent 1"], "the name is free at once");
    gate.release(2);
    app.wait_for_shell_view(cx);
    app.keys("n", cx);
    app.wait_for_got(&folder, "n", cx);
    assert_eq!(app.tabs(cx), ["silent 1"]);
    assert!(app.notices(cx).is_empty());
    close_the_last_and_expect_no_shell(&app, &folder, cx);
}

// Breaks (bug): what was held for a shell typed into the shell that replaces it, or into the next tab's.
#[gpui_kit::test]
fn what_is_held_for_a_shell_never_reaches_the_one_after_it(cx: &mut TestAppContext) {
    for restart in [true, false] {
        let (_guard, folder) = dir();
        let shell = silent_shell(&folder);
        let (gate, app) = held(cx, &shell, &folder);
        app.keys("o l d", cx);
        gate.release(1);
        app.wait_for_shell_view(cx);
        if restart {
            app.restart(cx);
        } else {
            close_the_last(&app, cx);
            app.click("new-terminal-empty", cx);
        }
        gate.release(1);
        app.wait_for_shell_view(cx);
        app.keys("n", cx);
        // Past the time the first shell's view waits for its output.
        advance(cx, 1000);
        app.wait_for_got(&folder, "n", cx);
    }
}

// Breaks (bug): a copy key sent as Ctrl+C, which drops the line typed ahead or interrupts a start file.
#[gpui_kit::test]
fn copy_does_nothing_while_the_terminal_waits(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let shell = silent_shell(&folder);
    let (gate, app) = held(cx, &shell, &folder);
    app.keys("l ctrl-shift-c s", cx);
    gate.release(1);
    app.wait_for_shell_view(cx);
    app.wait_for_got(&folder, "ls", cx);
}

// Breaks: the old folder's shell shows in the window of the new one, or the new folder's request never starts.
#[gpui_kit::test]
fn a_folder_change_while_a_terminal_waits_drops_it(cx: &mut TestAppContext) {
    let ((_guard, folder), (_other_guard, other)) = (dir(), dir());
    let (gate, app) = held(cx, "/bin/sh", &folder);
    app.wait_until("the start under way", cx, |_, _| gate.begun() == 1);
    app.keys("x", cx);
    std::fs::remove_dir(&folder).unwrap();
    app.wait_for_files("gone", cx, |app, cx| app.is_gone(cx));
    app.click("open-folder-gone", cx);
    app.choose(&other, cx);
    assert_eq!(app.tabs(cx), ["sh 1"]);
    gate.release(2);
    app.wait_for_shell_view(cx);
    app.run("pwd", cx);
    app.wait_for_line(other.to_str().unwrap(), cx);
    assert!(!app.terminal_text(cx).contains("xpwd"));
    assert_eq!(app.wb_views_at_close(cx), 1);
}

#[cfg(unix)]
pub(super) fn close_takes(app: &Fixture, cx: &mut TestAppContext) -> Duration {
    let closed = Instant::now();
    cx.update_window(app.window.into(), |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();
    closed.elapsed()
}

// Breaks: a window that waits for ever for a start; running programs killed at once, or not told to end, because a
// stalled start used up the bound.
#[cfg(unix)]
#[gpui_kit::test]
fn the_window_closes_within_its_bound_over_a_start_that_never_returns(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let script = "trap 'echo hup > ended; exit' HUP\necho $$ > pid1\nwhile :; do sleep 0.05; done\n";
    std::fs::write(folder.join("go"), script).unwrap();
    let gate = Gate::install(cx);
    gate.release(1);
    let app = open(cx, Some(&folder));
    app.wait_for_shell_view(cx);
    let program = start_program(&app, &folder, "1", cx);
    app.click("new-terminal", cx);
    app.wait_until("the held start", cx, |_, _| gate.begun() == 2);
    assert!(close_takes(&app, cx) < Duration::from_secs(3));
    wait_until_gone(program, Duration::from_millis(500));
    assert!(folder.join("ended").exists(), "it was told to end and ended by itself, not by the kill");
}

// Breaks: a question whose Restart does nothing; a row that names a shell which does not exist.
#[cfg(unix)]
#[gpui_kit::test]
fn a_waiting_terminal_is_in_no_question(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::write(folder.join("go"), FOREVER).unwrap();
    let gate = Gate::install(cx);
    gate.release(1);
    let app = open(cx, Some(&folder));
    app.wait_for_shell_view(cx);
    start_program(&app, &folder, "1", cx);
    app.click("new-terminal", cx);
    app.click("restart-terminal", cx);
    assert_eq!(app.restart_confirm(cx), None);
    assert!(!app.system_close(cx));
    let question = app.wait_window_question(cx);
    assert_eq!(question.iter().filter(|line| line.contains("sh 1")).count(), 1, "{question:?}");
    assert!(!question.iter().any(|line| line.contains("sh 2")), "{question:?}");
}

const NO_SHELL: &str = "Restart Terminal tries again and says why if it fails; Close Terminal closes this tab.";

/// A shell that is there for the window's first terminals and can be taken away.
fn removable_shell() -> (tempfile::TempDir, PathBuf) {
    use std::os::unix::fs::PermissionsExt as _;
    let (guard, dir) = dir();
    let shell = dir.join("fish");
    std::fs::write(&shell, "#!/bin/sh\nexec /bin/sh\n").unwrap();
    std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(0o755)).unwrap();
    (guard, shell)
}

// Breaks: a lost place, a dead tab that looks alive, the rest of a typed line run by a neighbour's shell, a
// password sent or written down, a reason that cannot be had back.
#[gpui_kit::test]
fn a_start_that_fails_keeps_its_tab_and_the_keys_go_nowhere(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let (_shell_guard, shell) = removable_shell();
    let app = open_with(cx, Some(&folder), shell.to_str().unwrap(), None);
    // A shell opens its script only once it runs: removed before that, it ends and takes its tab.
    let script_is_read = |cx: &mut TestAppContext| {
        app.run("echo up", cx);
        app.wait_for_line("up", cx);
    };
    script_is_read(cx);
    app.click("new-terminal", cx);
    script_is_read(cx);
    std::fs::remove_file(&shell).unwrap();
    app.click("new-terminal", cx);
    assert_eq!(app.tabs(cx), ["fish 1", "fish 2", "fish 3"]);
    assert_eq!(app.active_tab(cx).as_deref(), Some("fish 3"));
    assert_eq!(app.not_started(cx), Some(["fish 3 did not start.".to_string(), NO_SHELL.to_string()]));
    assert!(app.terminal_focused(cx));
    let title = format!("Cannot start the shell {}: no such file.", shell.display());
    assert_eq!(app.notices(cx), [title]);
    app.keys("s e c r e t enter", cx);
    assert!(app.first_strip(cx).actions[0].tooltip == "Restart Terminal" && !app.first_strip(cx).actions[0].disabled);
    for tab in ["fish 1", "fish 2"] {
        app.select_tab(tab, cx);
        app.run("echo mine", cx);
        app.wait_for_line("mine", cx);
        assert!(!app.terminal_text(cx).contains("secret"));
    }
    app.select_tab("fish 3", cx);
    app.click("restart-terminal", cx);
    assert_eq!(app.restart_confirm(cx), None, "nothing to end, so no question");
    app.wait_for_shells(cx);
    assert!(app.not_started(cx).is_some());
    std::fs::write(&shell, "#!/bin/sh\nexec /bin/sh\n").unwrap();
    std::fs::set_permissions(&shell, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    app.click("restart-terminal", cx);
    app.wait_for_shell_view(cx);
    app.run("echo again", cx);
    app.wait_for_line("again", cx);
    assert!(!app.terminal_text(cx).contains("secret"));
}

// Breaks: a panic in one start kills the opener's thread, and every later terminal waits for ever.
#[gpui_kit::test]
fn a_start_that_panics_is_a_failed_start_and_the_next_one_gets_its_shell(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let first = std::sync::atomic::AtomicBool::new(true);
    cx.update(|cx| {
        terminal_component::test_support::before_start(cx, move |_| {
            assert!(!first.swap(false, std::sync::atomic::Ordering::SeqCst), "the test's panic");
        });
    });
    let app = open(cx, Some(&folder));
    app.wait_until("the failure", cx, |this, cx| this.not_started(cx).is_some());
    assert_eq!(app.notices(cx).len(), 1);
    app.click("new-terminal", cx);
    app.wait_for_shell_view(cx);
}
