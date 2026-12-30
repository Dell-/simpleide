//! The update popover, Install Update and Restart: each test has its own temporary install
//! folder `D`; the fake builds are shell scripts, so the steps run for real. Unix only (real shells, real scripts).
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;

use super::update_pill::{
    RUNNING_PROGRAM, install_running_program, install_version, installed, manifest, publish, running,
};
use super::*;
use ::terminal::protocol::PROTOCOL;
use update::{Install, Manifest, RestartRequest};

pub(crate) fn write_script(path: &Path, body: &str) {
    std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

pub(crate) fn says(version: &str) -> String {
    format!("echo 'simple-ide {version}'")
}

/// A complete build in `D/updates` that is a script: `on_version` runs for `--version`, `otherwise` for any other
/// start. The manifest comes last, as `--publish` writes it.
pub(crate) fn publish_fake(install: &Install, version: &str, on_version: &str, otherwise: &str) {
    let name = format!("simple-ide-{version}");
    std::fs::create_dir_all(install.updates()).unwrap();
    let path = install.updates().join(&name);
    write_script(&path, &format!("if [ \"$1\" = \"--version\" ]; then\n{on_version}\nexit 0\nfi\n{otherwise}"));
    let size = std::fs::metadata(&path).unwrap().len();
    std::fs::write(install.updates().join(format!("{name}.manifest")), manifest(version, &name, size)).unwrap();
}

/// What the new window does first: it records how it was started, takes the restart file as a started window does
/// and, once `D/watch` names a shell, notes whether that shell was still alive then. `pause` is shell code.
pub(crate) fn answers_up(pause: &str) -> String {
    format!(
        "d=$(dirname \"$0\")\necho \"$@\" > \"$d/args\"\necho $$ > \"$d/fakepid\"\ncp \"$2\" \"$d/restart-copy\"\n{pause}\n\
         if kill -0 $(cat \"$d/watch\") 2>/dev/null; then echo alive > \"$d/evidence\"; else echo gone > \"$d/evidence\"; fi\n\
         rm \"$2\"\nexec sleep 30"
    )
}

pub(crate) fn kill(pid: u32) {
    let _ = std::process::Command::new("kill").arg(pid.to_string()).status();
}

pub(crate) fn shell_pid(app: &Fixture, cx: &mut TestAppContext) -> u32 {
    let file = app.folder(cx).unwrap().join("shellpid");
    app.run("echo $$ > shellpid", cx);
    app.wait_until("the shell's pid", cx, |_, _| std::fs::read_to_string(&file).is_ok_and(|s| s.ends_with('\n')));
    std::fs::read_to_string(&file).unwrap().trim().parse().unwrap()
}

impl Fixture {
    /// The active tab's shell is a child of the terminals' helper, not of the window's process.
    pub(crate) fn assert_shell_in_the_helper(&self, cx: &mut TestAppContext) {
        let file = self.folder(cx).unwrap().join("shellparent");
        self.run("echo $PPID > shellparent", cx);
        self.wait_until("the shell's parent", cx, |_, _| std::fs::read_to_string(&file).is_ok_and(|s| s.ends_with('\n')));
        let parent: u32 = std::fs::read_to_string(&file).unwrap().trim().parse().unwrap();
        assert_ne!(parent, std::process::id(), "the shell runs in the window");
    }

    pub(crate) fn popover(&self, cx: &mut TestAppContext) -> Option<Vec<String>> {
        cx.update(|cx| updates_component::test_support::popover(self.app.read(cx).parts(), cx))
    }

    pub(crate) fn popover_buttons(&self, cx: &mut TestAppContext) -> Vec<(String, bool)> {
        cx.update(|cx| updates_component::test_support::popover_buttons(self.app.read(cx).parts(), cx))
    }

    pub(crate) fn popover_focus(&self, cx: &mut TestAppContext) -> Option<String> {
        cx.update_window(self.window.into(), |_, window, cx| updates_component::test_support::popover_focus(self.app.read(cx).parts(), window, cx))
            .unwrap()
    }

    pub(crate) fn popover_warning(&self, cx: &mut TestAppContext) -> bool {
        cx.update(|cx| updates_component::test_support::popover_warning(self.app.read(cx).parts(), cx))
    }

    pub(crate) fn pill_focused(&self, cx: &mut TestAppContext) -> bool {
        cx.update_window(self.window.into(), |_, window, cx| updates_component::test_support::pill_focused(self.app.read(cx).parts(), window, cx)).unwrap()
    }

    fn probe_reads(&self, cx: &mut TestAppContext) -> usize {
        cx.update(|cx| updates_component::test_support::probe_reads(self.app.read(cx).parts(), cx))
    }

    /// The pill while it offers Install: its popover is there at once. For Restart, which asks `facts` off the UI
    /// thread first, use `open_popover_when_answered`.
    pub(crate) fn open_popover(&self, cx: &mut TestAppContext) {
        self.click("update-pill", cx);
        self.frame(cx);
        assert!(self.popover(cx).is_some(), "the click on the pill opens the popover");
    }

    /// Clicks the pill and waits (bounded) for the popover, which is shown once `facts` has answered.
    pub(crate) fn open_popover_when_answered(&self, cx: &mut TestAppContext) {
        self.click("update-pill", cx);
        self.wait_within(Duration::from_secs(3), "the popover", cx, |this, cx| this.popover(cx).is_some());
    }

    pub(crate) fn wait_for_notice(&self, within: Duration, cx: &mut TestAppContext) -> Vec<String> {
        self.wait_within(within, "a notice", cx, |this, cx| !this.notices(cx).is_empty());
        self.notices(cx)
    }
}

/// Window of 0.3.0 with a build 0.3.1 waiting (its `--version` is quick).
fn waiting(cx: &mut TestAppContext) -> (tempfile::TempDir, Install, tempfile::TempDir, Fixture) {
    let (d, install) = installed();
    publish(&install, "0.3.1");
    let (f, app) = running(cx, &install);
    app.wait_for_pill("Update to 0.3.1", cx);
    (d, install, f, app)
}

/// Window of 0.3.0 with 0.3.1 installed (by the installer or another window); `binary` is the installed program.
fn restart_waiting(cx: &mut TestAppContext, binary: &str) -> (tempfile::TempDir, Install, tempfile::TempDir, Fixture) {
    let (d, install) = installed();
    install_version(&install, "0.3.1");
    write_script(&install.binary(), binary);
    let (f, app) = running(cx, &install);
    app.wait_for_pill("Restart to Update", cx);
    (d, install, f, app)
}

const OLD_BYTES: &[u8] = b"the running program";

#[gpui_kit::test]
fn a_click_on_the_pill_opens_the_popover_under_it_with_install_update_focused(cx: &mut TestAppContext) {
    let (_d, _install, _f, app) = waiting(cx);
    app.open_popover(cx);
    assert_eq!(
        app.popover(cx).unwrap(),
        [
            "Update to 0.3.1?",
            "You have 0.3.0. Published 2026-12-11 14:05, commit 0123456.",
            "What changed",
            "A note.",
            "Installing ends no terminal. 0.3.1 starts after Restart to Update or the next time you open simple-ide."
        ]
    );
    assert_eq!(app.popover_buttons(cx), [("Install Update".to_string(), true), ("Cancel".to_string(), true)]);
    assert_eq!(app.popover_focus(cx).as_deref(), Some("Install Update"));
    assert!(!app.popover_warning(cx), "installing ends nothing: no warning row");
    let (pill, popover) = (app.rect("update-pill", cx), app.rect("update-popover", cx));
    assert_eq!(popover.2, 360.);
    assert!((popover.1 - 34.).abs() < 0.5, "4 px under the bar: {popover:?}");
    assert!((popover.0 + popover.2 - (pill.0 + pill.2)).abs() < 1.5, "right edges meet: {popover:?} {pill:?}");
}

#[gpui_kit::test]
fn enter_and_space_on_the_focused_pill_open_it_and_closing_returns_the_focus_to_the_pill(cx: &mut TestAppContext) {
    let (_d, _install, _f, app) = waiting(cx);
    app.blur(cx);
    app.keys("tab tab tab", cx);
    app.frame(cx);
    assert!(app.pill_focused(cx), "the pill is the next tab stop after Open Project…");
    assert!(app.shows("focus-update-pill", cx), "the pill shows the focus outline");
    app.press_enter(cx);
    app.frame(cx);
    assert!(app.popover(cx).is_some(), "Enter opens it");
    app.keys("escape", cx);
    app.frame(cx);
    assert_eq!(app.popover(cx), None);
    assert!(app.pill_focused(cx), "the keyboard opened it: the focus goes back to the pill");
    app.press_key("space", cx);
    app.frame(cx);
    assert!(app.popover(cx).is_some(), "Space opens it");
}

#[gpui_kit::test]
fn a_popover_opened_with_the_mouse_gives_the_focus_back_to_the_terminal(cx: &mut TestAppContext) {
    let (_d, _install, _f, app) = waiting(cx);
    assert!(app.terminal_focused(cx));
    app.open_popover(cx);
    app.keys("escape", cx);
    // Breaks (bug): the focus handed back while the title bar is drawn leaves the parts drawn before it as they were.
    assert!(app.drawn_with_focus(cx));
    app.frame(cx);
    assert!(app.terminal_focused(cx));
}

// Breaks (bug): the popover stays over the window while a window key takes the focus away, or the keyboard goes back
// to where it was before the popover and not where the key puts it.
#[gpui_kit::test]
fn a_window_key_closes_the_popover_and_keeps_the_focus_where_it_puts_it(cx: &mut TestAppContext) {
    let (_d, _install, _f, app) = waiting(cx);
    app.open_popover(cx);
    app.keys("ctrl-~", cx);
    app.wait_for_shells(cx);
    app.frame(cx);
    app.frame(cx);
    assert_eq!(app.popover(cx), None);
    assert_eq!((app.tabs(cx), app.active_tab(cx)), (vec!["sh 1".into(), "sh 2".into()], Some("sh 2".into())));
    assert!(app.terminal_focused(cx), "the new terminal keeps the keyboard");
    app.run("echo typed > from-sh", cx);
    let file = app.folder(cx).unwrap().join("from-sh");
    app.wait_until("the new shell to get the keys", cx, |_, _| file.exists());

    app.open_popover(cx);
    app.keys("ctrl-`", cx);
    app.frame(cx);
    assert_eq!(app.popover(cx), None);
    assert!(app.shown_panels(cx).is_empty(), "as after Escape: the terminal had the keyboard and is hidden");
}

/// Opens the popover, closes it the way `close` says and checks that nothing else happened.
fn closes_without_change(cx: &mut TestAppContext, way: &str, close: fn(&Fixture, &mut TestAppContext)) {
    let (_d, install, _f, app) = waiting(cx);
    // The headless window starts without being the platform's active one.
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    let pid = shell_pid(&app, cx);
    app.open_popover(cx);
    close(&app, cx);
    app.frame(cx);
    assert_eq!(app.popover(cx), None, "{way}");
    assert_eq!(app.pill(cx).as_deref(), Some("Update to 0.3.1"), "{way}");
    assert!(!process_gone(pid), "{way}: the shell goes on");
    assert!(!cx.did_prompt_for_paths(), "{way}: a click outside does nothing else");
    assert!(!app.popup_open(cx), "{way}: the click on the Open Project button only closes the update popover");
    assert!(app.launched.borrow().is_empty() && app.notices(cx).is_empty(), "{way}");
    assert_eq!(std::fs::read(install.binary()).unwrap(), OLD_BYTES, "{way}");
    assert!(!install.manifest().exists(), "{way}");
}

#[gpui_kit::test]
fn every_way_of_closing_the_update_popover_changes_nothing(cx: &mut TestAppContext) {
    closes_without_change(cx, "cancel", |app, cx| app.click("update-cancel", cx));
    closes_without_change(cx, "escape", |app, cx| app.keys("escape", cx));
    closes_without_change(cx, "a click outside", |app, cx| app.click("open-project", cx));
    closes_without_change(cx, "the pill again", |app, cx| app.click("update-pill", cx));
    closes_without_change(cx, "resize", |app, cx| app.resize(1000., 700., cx));
    closes_without_change(cx, "the window loses the focus", |app, cx| {
        VisualTestContext::from_window(app.window.into(), cx).deactivate_window();
    });
}

#[gpui_kit::test]
fn tab_and_shift_tab_stay_inside_the_popover(cx: &mut TestAppContext) {
    let (_d, _install, _f, app) = waiting(cx);
    app.open_popover(cx);
    let focus = |app: &Fixture, cx: &mut TestAppContext| app.popover_focus(cx).unwrap();
    assert_eq!(focus(&app, cx), "Install Update");
    app.keys("tab", cx);
    assert_eq!(focus(&app, cx), "Cancel");
    app.keys("tab", cx);
    assert_eq!(focus(&app, cx), "Install Update", "the cycle stays inside");
    app.keys("shift-tab", cx);
    assert_eq!(focus(&app, cx), "Cancel");
}

#[gpui_kit::test]
fn a_newer_build_published_while_the_popover_is_open_closes_it(cx: &mut TestAppContext) {
    let (_d, install, _f, app) = waiting(cx);
    app.open_popover(cx);
    publish(&install, "0.3.2");
    app.wait_for_pill("Update to 0.3.2", cx);
    assert_eq!(app.popover(cx), None);
}

#[gpui_kit::test]
fn install_update_shows_installing_ignores_escape_and_ends_in_restart_to_update_with_nothing_started(
    cx: &mut TestAppContext,
) {
    let (_d, install) = installed();
    install_running_program(&install);
    publish_fake(&install, "0.3.1", &format!("sleep 1\n{}", says("0.3.1")), "touch \"$(dirname \"$0\")/ran\"");
    let (_f, app) = running(cx, &install);
    app.wait_for_pill("Update to 0.3.1", cx);
    let pid = shell_pid(&app, cx);
    app.open_popover(cx);
    app.press_enter(cx); // Install Update has the focus, so Enter installs
    app.frame(cx);
    assert_eq!(app.pill(cx).as_deref(), Some("Installing…"));
    assert_eq!(app.pill_opacity(cx), 0.5, "the pill is dimmed while the step runs");
    assert_eq!(app.popover_buttons(cx), [("Installing…".to_string(), false), ("Cancel".to_string(), false)]);
    app.keys("escape", cx);
    assert!(app.popover(cx).is_some(), "Escape is ignored while installing");
    app.click("open-project", cx);
    assert!(app.popover(cx).is_some(), "a click outside does not close it while installing");
    assert!(app.popup_open(cx), "the rest of the window keeps working: no backdrop takes the click");
    app.keys("ctrl-~", cx);
    app.wait_for_shells(cx);
    app.frame(cx);
    assert!(app.popover(cx).is_some(), "a window key does not close it while installing");
    assert_eq!(app.tabs(cx), ["sh 1", "sh 2"], "and the key acts");
    app.wait_within(Duration::from_secs(5), "Restart to Update", cx, |this, cx| {
        this.pill(cx).as_deref() == Some("Restart to Update")
    });
    assert_eq!(app.popover(cx), None, "the popover closes by itself; no toast");
    assert!(app.notices(cx).is_empty());
    assert_eq!(
        std::fs::read(install.binary()).unwrap(),
        std::fs::read(install.updates().join("simple-ide-0.3.1")).unwrap()
    );
    assert_eq!(std::fs::read(install.previous()).unwrap(), RUNNING_PROGRAM, "the replaced program is kept");
    assert!(!install.dir().join("ran").exists(), "the new build only answered --version: nothing started");
    assert!(!process_gone(pid), "the same shell");
    assert!(app.launched.borrow().is_empty());
    assert!(app.terminal_focused(cx), "the focus is back where it was");
    assert_eq!(app.pill_opacity(cx), 1., "the pill is at full strength again");
}

#[gpui_kit::test]
fn the_restart_popover_opens_with_cancel_focused_and_enter_cancels(cx: &mut TestAppContext) {
    let (_d, install, _f, app) = restart_waiting(cx, "exit 0");
    let mut described = Manifest::parse(&manifest("0.3.1", "simple-ide", 1)).unwrap();
    described.keeps = vec![("terminal".into(), PROTOCOL + 1), ("terminal-host".into(), PROTOCOL + 1)];
    std::fs::write(install.manifest(), described.write()).unwrap();
    let pid = shell_pid(&app, cx);
    app.assert_shell_in_the_helper(cx);
    app.open_popover_when_answered(cx);
    // The terminals are asked off the UI thread: the rows follow the sentences.
    app.wait_within(Duration::from_secs(3), "the rows", cx, |this, cx| {
        this.popover(cx).is_some_and(|lines| lines.len() == 4)
    });
    assert_eq!(
        app.popover(cx).unwrap(),
        [
            "Restart to update?",
            "0.3.1 is installed; this window still runs 0.3.0.",
            "This update changes the terminal host, so the terminals restart:",
            "No program is running in sh 1. Restart closes it. proj opens again with its tabs; each terminal starts a new shell."
        ]
    );
    assert_eq!(app.popover_buttons(cx), [("Restart".to_string(), true), ("Cancel".to_string(), true)]);
    assert_eq!(app.popover_focus(cx).as_deref(), Some("Cancel"));
    assert!(app.popover_warning(cx));
    app.press_enter(cx);
    app.frame(cx);
    assert_eq!(app.popover(cx), None);
    assert_eq!(app.pill(cx).as_deref(), Some("Restart to Update"));
    assert!(!process_gone(pid));
}

#[gpui_kit::test]
fn a_program_in_front_is_marked_busy_and_the_rows_follow_it_within_one_and_a_half_seconds(cx: &mut TestAppContext) {
    let (_d, _install, _f, app) = restart_waiting(cx, "exit 0");
    let folder = app.folder(cx).unwrap();
    std::fs::write(folder.join("go"), FOREVER).unwrap();
    let program = start_program(&app, &folder, "a", cx);
    app.open_popover_when_answered(cx);
    app.wait_within(Duration::from_secs(3), "the program named", cx, |this, cx| {
        this.popover(cx).unwrap().iter().any(|line| line == "sleep is running in sh 1.")
    });
    assert!(app.popover_warning(cx));
    let lines = app.popover(cx).unwrap();
    assert!(lines.contains(&"Restart ends it. proj opens again with its tabs; each terminal starts a new shell.".to_string()), "{lines:?}");
    kill(program);
    app.wait_within(Duration::from_millis(1500), "the rows to follow the program", cx, |this, cx| {
        this.popover(cx).unwrap().iter().any(|line| line.starts_with("No program is running in sh 1."))
    });
}

#[gpui_kit::test]
fn the_popover_is_not_shown_until_facts_answers_and_its_first_frame_has_the_busy_rows(cx: &mut TestAppContext) {
    let (_d, _install, _f, app) = restart_waiting(cx, "exit 0");
    let folder = app.folder(cx).unwrap();
    std::fs::write(folder.join("go"), FOREVER).unwrap();
    let program = start_program(&app, &folder, "a", cx);
    app.wait_until("the script to become sleep", cx, |_, _| {
        process_command_line(program).starts_with("sleep")
    });
    // The click and nothing else: no parked task has run yet, so `facts` has not answered (the popover
    // is not shown until it does, so it never opens empty and shifts its buttons).
    cx.update_window(app.window.into(), |_, window, cx| window.click("update-pill", cx)).unwrap();
    assert!(app.popover(cx).is_none(), "nothing is shown while facts is pending");
    // The first frame that shows it already has the busy row.
    let mut first = None;
    app.wait_until("the popover to be shown", cx, |this, cx| {
        first = this.popover(cx);
        first.is_some()
    });
    let first = first.unwrap();
    assert!(first.contains(&"sleep is running in sh 1.".to_string()), "the busy row is in the first frame: {first:?}");
    assert!(app.popover_warning(cx));
    app.quiet(Duration::from_millis(1300), cx);
    assert_eq!(app.popover(cx).unwrap(), first, "the lines, so the height, do not change after the first frame");
    kill(program);
}

#[gpui_kit::test]
fn nothing_is_read_while_the_popover_is_closed_and_it_is_read_every_second_while_open(cx: &mut TestAppContext) {
    let (_d, _install, _f, app) = restart_waiting(cx, "exit 0");
    app.quiet(Duration::from_millis(1300), cx);
    assert_eq!(app.probe_reads(cx), 0, "nothing is polled while it is closed");
    app.open_popover_when_answered(cx);
    let opened = app.probe_reads(cx);
    assert!(opened >= 1, "read when it opens");
    app.quiet(Duration::from_millis(2300), cx);
    assert!(app.probe_reads(cx) >= opened + 2, "once a second while it is open");
    app.keys("escape", cx);
    app.frame(cx);
    let closed = app.probe_reads(cx);
    app.quiet(Duration::from_millis(1300), cx);
    assert_eq!(app.probe_reads(cx), closed, "the timer stops with the popover");
}

#[gpui_kit::test]
fn restart_starts_the_new_build_with_the_folder_and_size_and_ends_the_old_shells_only_once_it_is_up(
    cx: &mut TestAppContext,
) {
    // The new build answers only when told: the old window must outlive the checks made while it restarts.
    let answers_when_told = "for i in $(seq 100); do [ -e \"$d/go\" ] && break; sleep 0.05; done";
    let (_d, install, _f, app) = restart_waiting(cx, &answers_up(answers_when_told));
    let folder = app.folder(cx).unwrap();
    let pid = shell_pid(&app, cx);
    std::fs::write(install.dir().join("watch"), pid.to_string()).unwrap();
    app.open_popover_when_answered(cx);
    app.click("update-restart", cx);
    app.frame(cx);
    assert_eq!(app.pill(cx).as_deref(), Some("Restarting…"));
    assert_eq!(app.pill_opacity(cx), 0.5, "the pill is dimmed while the step runs");
    assert_eq!(app.popover_buttons(cx), [("Restarting…".to_string(), false), ("Cancel".to_string(), false)]);
    app.keys("escape", cx);
    assert!(app.popover(cx).is_some(), "Escape is ignored while restarting");
    app.click("open-project", cx);
    assert!(app.popover(cx).is_some(), "a click outside does not close it while restarting");
    assert!(app.popup_open(cx), "the rest of the window keeps working: no backdrop takes the click");
    assert!(!process_gone(pid), "the old shells run until the new window is up");
    std::fs::write(install.dir().join("go"), "").unwrap();

    let started = Instant::now();
    while cx.update_window(app.window.into(), |_, _, _| ()).is_ok() {
        cx.run_until_parked();
        assert!(started.elapsed() < Duration::from_secs(8), "the old window should close once the new one is up");
        std::thread::sleep(Duration::from_millis(10));
    }
    wait_until_gone(pid, Duration::from_secs(4));
    let read = |name: &str| std::fs::read_to_string(install.dir().join(name)).unwrap_or_default();
    assert_eq!(read("evidence").trim(), "alive", "the old shell lived until the restart file was taken");
    let args = read("args");
    let restart_file = args.trim().strip_prefix("--restart-file ").expect("started with --restart-file").to_string();
    assert!(args.trim().ends_with(&format!(" {}", folder.display())), "and with the folder: {args}");
    assert!(restart_file.starts_with(install.restarts().to_str().unwrap()));
    assert!(!Path::new(restart_file.split(' ').next().unwrap()).exists(), "the restart file is gone");
    let request = RestartRequest::read(&install.dir().join("restart-copy")).unwrap();
    assert_eq!(request, RestartRequest { size: Some((1280., 800.)), maximized: false, record: None });
    kill(read("fakepid").trim().parse().unwrap());
}
