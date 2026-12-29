//! Each other reason for which a terminal does not start has its own words, and a button only where a second
//! try can help.

use std::os::unix::fs::PermissionsExt;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use ::frame::registry::ExecutableLaunchFacts;
use contract::{LaunchFacts, RuntimeFault, RuntimeProblem};

use super::host_failures::{Broken, HOST, Toast, no_tab_has_a_shell, press, settle};
use super::hosted::releasing;
use super::start_failed::AGAIN;
use super::starting::{Gate, advance};
use super::*;
use crate::frame::process_init::window_only;
use crate::warnings::warnings;

fn toast(title: &str, detail: &str, button: bool) -> Toast {
    let actions = if button { vec!["Try Again".into()] } else { Vec::new() };
    (title.into(), detail.into(), actions)
}

/// The launch facts of a user whose runtime folder turns out otherwise after the launch.
struct Turned {
    facts: ExecutableLaunchFacts,
    runtime: Arc<Mutex<Option<Result<PathBuf, RuntimeProblem>>>>,
    panics_once: Arc<AtomicBool>,
}

impl LaunchFacts for Turned {
    fn helper(&self, name: &str) -> PathBuf {
        self.facts.helper(name)
    }

    fn var(&self, name: &str) -> Option<std::ffi::OsString> {
        self.facts.var(name)
    }

    fn app_home(&self) -> Result<PathBuf, String> {
        self.facts.app_home()
    }

    fn runtime(&self) -> Result<PathBuf, RuntimeProblem> {
        assert!(!self.panics_once.swap(false, Ordering::Relaxed), "a panic under a host's start");
        self.runtime.lock().unwrap().clone().unwrap_or_else(|| self.facts.runtime())
    }
}

/// Presses New Terminal, expects `expected` as the one notice and no helper started, and closes the tab again.
fn refused(broken: &Broken, app: &Fixture, expected: Toast, cx: &mut TestAppContext) {
    let started = broken.pids().len();
    app.click("new-terminal-empty", cx);
    assert_eq!(app.toasts(cx), [expected]);
    let tab = app.tabs(cx).pop().unwrap();
    no_tab_has_a_shell(app, &[&tab], cx);
    assert_eq!(broken.pids().len(), started, "{:?}", app.toasts(cx));
    broken.nothing_is_left(cx);
    app.close_tab(&tab, cx);
    assert!(app.toasts(cx).is_empty());
}

// Breaks (bug): "ended with exit status 1" and "install simple-ide again" for a fault the user can repair; a button
// that sends the user in a circle.
#[gpui_kit::test]
fn a_runtime_folder_that_became_unusable_is_named_with_what_to_do(cx: &mut TestAppContext) {
    let broken = Broken::new();
    broken.script_helper(&format!("exec '{HOST}' \"$@\""));
    let turned = Arc::new(Mutex::new(None));
    let facts = Turned { facts: broken.facts(), runtime: turned.clone(), panics_once: Arc::default() };
    broken.user.launch(Arc::new(facts), &Choices::all_on(), cx);
    let (_guard, folder) = dir();
    let app = window_only(cx, Some(&folder));
    app.close_tab("sh 1", cx);
    broken.nothing_is_left(cx);
    let (run, runtime) = (broken.user.root.join("run"), broken.runtime());
    let named = runtime.display();

    std::fs::remove_dir_all(&runtime).unwrap();
    app.click("new-terminal-empty", cx);
    app.wait_until("the shell", cx, |app, cx| cx.update(|cx| app.shell(cx).is_some()));
    assert!(app.toasts(cx).is_empty());
    let tab = app.tabs(cx).pop().unwrap();
    app.close_tab(&tab, cx);
    broken.nothing_is_left(cx);

    let delete = format!("Delete or rename {named}, then try again.");
    std::fs::remove_dir_all(&runtime).unwrap();
    std::os::unix::fs::symlink(&run, &runtime).unwrap();
    let title = format!("Cannot start a terminal: {named} is not a folder.");
    refused(&broken, &app, toast(&title, &delete, true), cx);
    std::fs::remove_file(&runtime).unwrap();

    let turn = |to: Result<PathBuf, RuntimeProblem>| *turned.lock().unwrap() = Some(to);
    turn(Err(RuntimeProblem::Unusable { folder: runtime.clone(), fault: RuntimeFault::AnotherUsers }));
    let title = format!("Cannot start a terminal: {named} belongs to another user.");
    refused(&broken, &app, toast(&title, &delete, true), cx);

    // The folder passes the launch facts and the link refuses it.
    std::fs::create_dir(&runtime).unwrap();
    std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o755)).unwrap();
    turn(Ok(runtime.clone()));
    let write = format!("Check that you can write to {named}, then try again.");
    let title = format!("Cannot start a terminal: cannot use {named} (can be entered by others).");
    refused(&broken, &app, toast(&title, &write, true), cx);
    std::fs::remove_dir(&runtime).unwrap();

    let long = broken.user.root.join("x".repeat(100));
    turn(Ok(long.clone()));
    let title = format!("Cannot start a terminal: the path {} is too long.", long.display());
    let detail = "Set XDG_RUNTIME_DIR to a folder with a shorter path, then restart simple-ide.";
    refused(&broken, &app, toast(&title, detail, false), cx);

    turn(Err(RuntimeProblem::NoPlace));
    let title = "Cannot start a terminal: the home folder is unknown.";
    let detail = "Set the HOME variable to your home folder, then restart simple-ide.";
    refused(&broken, &app, toast(title, detail, false), cx);

    *turned.lock().unwrap() = None;
    std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o500)).unwrap();
    if std::fs::create_dir(&runtime).is_ok() {
        eprintln!("SKIPPED: the user ignores file modes (root): no parent that refuses");
        return;
    }
    let title = format!("Cannot start a terminal: cannot use {named} (permission denied).");
    refused(&broken, &app, toast(&title, &write, true), cx);
    std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o700)).unwrap();
}

// Breaks (bug): every later terminal of the window refused, with the shell blamed, after one panic in a host's start.
#[gpui_kit::test]
fn a_panic_during_a_hosts_start_leaves_the_next_start_working(cx: &mut TestAppContext) {
    let broken = Broken::new();
    let panics_once = Arc::new(AtomicBool::new(false));
    let facts = Turned { facts: broken.facts(), runtime: Arc::default(), panics_once: panics_once.clone() };
    broken.user.launch(Arc::new(facts), &Choices::all_on(), cx);
    let (_guard, folder) = dir();
    let app = window_only(cx, Some(&folder));
    app.close_tab("sh 1", cx);
    broken.nothing_is_left(cx);

    panics_once.store(true, Ordering::Relaxed);
    app.click("new-terminal-empty", cx);
    let [(title, ..)] = &app.toasts(cx)[..] else { panic!("one notice: {:?}", app.toasts(cx)) };
    assert!(!panics_once.load(Ordering::Relaxed), "{title}");
    app.try_again(title, cx);
    app.wait_until("the shell", cx, |app, cx| cx.update(|cx| app.shell(cx).is_some()));
    assert!(app.toasts(cx).is_empty());
}

// Breaks (bug): a notice that names a fix that does not help, in the ordinary state after an update.
#[gpui_kit::test]
fn a_host_of_another_version_is_told_without_a_button(cx: &mut TestAppContext) {
    let broken = Broken::new();
    broken.init(cx);
    let (_guard, folder) = dir();
    let app = window_only(cx, Some(&folder));
    app.close_tab("sh 1", cx);
    broken.nothing_is_left(cx);

    broken.stand_in("other-version");
    app.click("new-terminal-empty", cx);
    let title = "Cannot start a terminal: another version of simple-ide was installed after this window opened.";
    let detail = "Use Restart to Update in the title bar, or close this window and open simple-ide again. If it \
                  happens again, install simple-ide again.";
    assert_eq!(app.toasts(cx), [toast(title, detail, false)]);
    let tab = app.tabs(cx).pop().unwrap();
    no_tab_has_a_shell(&app, &[&tab], cx);
    assert_eq!(broken.pids().len(), 1);
    broken.nothing_is_left(cx);
}

fn children(parent: u32) -> usize {
    let tasks = std::fs::read_dir(format!("/proc/{parent}/task")).unwrap();
    let listed = tasks.map(|task| std::fs::read_to_string(task.unwrap().path().join("children")).unwrap_or_default());
    listed.map(|children| children.split_whitespace().count()).sum()
}

/// Lets the window's timer and the host run until `done`.
fn run_until(what: &str, cx: &mut TestAppContext, mut done: impl FnMut(&mut TestAppContext) -> bool) {
    let started = Instant::now();
    while !done(cx) {
        assert!(started.elapsed() < Duration::from_secs(10), "{what}");
        advance(cx, 100);
        std::thread::sleep(Duration::from_millis(10));
    }
}

// Breaks (bug): a shell that runs on with no tab and no row in the close question; a Try Again that keeps asking the
// dead link.
#[gpui_kit::test]
fn a_host_whose_socket_is_gone_is_told_until_its_last_terminal_closes(cx: &mut TestAppContext) {
    let broken = Broken::new();
    broken.init(cx);
    let (_guard, folder) = dir();
    let app = window_only(cx, Some(&folder));
    app.run("echo before", cx);
    app.wait_for_line("before", cx);
    let [host] = broken.user.hosts()[..] else { panic!("one host: {:?}", broken.user.hosts()) };
    for entry in std::fs::read_dir(broken.runtime()).unwrap() {
        std::fs::remove_file(entry.unwrap().path()).unwrap();
    }

    let title = "Cannot start a terminal: the terminal host of this window takes no new terminals.";
    let expected = toast(title, "The open terminals keep working. Close them all, then try again.", true);
    app.click("new-terminal", cx);
    assert_eq!(app.toasts(cx), std::slice::from_ref(&expected));
    no_tab_has_a_shell(&app, &["sh 2"], cx);
    // No other test takes a socket away, so the line is this one's.
    let line = "terminal host: a terminal did not open (NotFound)";
    // Copied out: a failed assert that locked the list again would poison it for every other test.
    let warned = warnings().lock().unwrap().clone();
    assert_eq!(warned.iter().filter(|warned| *warned == line).count(), 1, "{warned:?}");
    run_until("the refused shell stays", cx, |_| children(host) == 1);
    app.try_again(title, cx);
    app.wait_for_shells(cx);
    assert_eq!(app.toasts(cx), [expected]);
    no_tab_has_a_shell(&app, &["sh 2"], cx);
    run_until("the refused shell stays", cx, |_| children(host) == 1);
    app.select_tab("sh 1", cx);
    app.run("echo after", cx);
    app.wait_for_line("after", cx);

    app.close_tab("sh 1", cx);
    run_until("the closed shell stays", cx, |cx| !releasing(&app, cx));
    // The close's question what runs there may hold the link a moment longer, and Try Again would ask the old host.
    run_until("the old host stays", cx, |_| !Path::new(&format!("/proc/{host}")).exists());
    app.try_again(title, cx);
    app.wait_until("the shell", cx, |app, cx| cx.update(|cx| app.shell(cx).is_some()));
    assert!(app.toasts(cx).is_empty());
    assert_eq!(app.tabs(cx), ["sh 2"]);
    let hosts = broken.user.hosts();
    assert!(hosts.len() == 1 && hosts[0] != host, "{hosts:?}");
}

// Breaks (bug): "too many terminals" shown as an unknown fault, or answering for requests it does not concern.
#[gpui_kit::test]
fn a_full_host_is_told_and_the_terminals_behind_are_still_tried(cx: &mut TestAppContext) {
    let broken = Broken::new();
    broken.init(cx);
    broken.stand_in("fill");
    let gate = Gate::install(cx);
    gate.release(1);
    let (_guard, folder) = dir();
    let app = window_only(cx, Some(&folder));
    app.wait_for_text("ready", cx);
    for _ in 0..3 {
        press(&app, "new-terminal", cx);
    }
    gate.release(usize::MAX);
    settle(&app, cx, |_| {});
    no_tab_has_a_shell(&app, &["sh 2", "sh 3", "sh 4"], cx);
    let full = toast(
        "Cannot start a terminal: this window has 128 terminals already.",
        "Close another terminal, then try again.",
        true,
    );
    let denied = toast("Cannot start the shell /bin/sh: permission denied.", AGAIN, true);
    assert_eq!(app.toasts(cx), [full, denied]);
    assert_eq!(broken.pids().len(), 1);
}

// Breaks (bug): a host's failure that blames the SHELL variable, or the reverse.
#[gpui_kit::test]
fn a_shell_without_the_execute_bit_is_the_shells_failure(cx: &mut TestAppContext) {
    let broken = Broken::new();
    broken.init(cx);
    let (_guard, folder) = dir();
    let app = window_only(cx, Some(&folder));
    let shell = broken.user.root.join("plain");
    std::fs::write(&shell, "#!/bin/sh\n").unwrap();
    app.change_shell(shell.to_str().unwrap(), cx);
    app.click("new-terminal", cx);
    let title = format!("Cannot start the shell {}: permission denied.", shell.display());
    assert_eq!(app.toasts(cx), [toast(&title, AGAIN, true)]);
}
