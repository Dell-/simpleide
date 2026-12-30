//! A terminal that its host does not start says so, once for one reason.

use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};

use ::frame::registry::ExecutableLaunchFacts;
use ::terminal::host::HELPER_NAME;
use ::terminal::protocol::{Message, NotStartedReason, PROTOCOL, decode, encode};

use super::hosted::User;
use super::starting::{Gate, advance, close_takes};
use super::*;
use crate::frame::process_init::window_only;
use crate::warnings::warnings;

pub(super) const HOST: &str = env!("CARGO_BIN_EXE_simple-ide-terminal-host");
/// Set in a stand-in host's process: the runtime folder it listens in.
const STAND_IN: &str = "SIMPLE_IDE_STAND_IN_RUNTIME";
/// What that host does with a `Spawn`.
const ON_SPAWN: &str = "SIMPLE_IDE_STAND_IN_ON_SPAWN";
const HOST_DETAIL: &str = "Try again. If it keeps failing, install simple-ide again.";
const NOT_STARTED: &str = "Cannot start a terminal: it did not start.";
pub(super) const KEPT: [&str; 3] = ["sh 1", "sh 2", "sh 3"];

pub(super) type Toast = (String, String, Vec<String>);

pub(super) fn host_toast(title: &str) -> Toast {
    (title.into(), HOST_DETAIL.into(), vec!["Try Again".into()])
}

pub(super) fn not_started_toast() -> Toast {
    (NOT_STARTED.into(), "Try again in a moment.".into(), vec!["Try Again".into()])
}

// Not a test of its own: without the variable it does nothing. With it, this binary is a terminal host that answers
// `Hello` and, by `ON_SPAWN`, never answers a `Spawn`, closes at it, or serves the first one with an echo. `fill`
// serves the first too, refuses the second for the limit and each later one for its shell's mode. `deaf-to-end`
// serves the first and never answers an `End`. `other-version` answers `Hello` with the next protocol.
#[test]
fn a_stand_in_host() {
    let Some(runtime) = std::env::var_os(STAND_IN).map(PathBuf::from) else { return };
    let on_spawn = std::env::var(ON_SPAWN).unwrap();
    let socket = runtime.join(format!("terminal-host-{}-0", std::process::id()));
    let listener = UnixListener::bind(&socket).unwrap();
    let (mut control, _) = listener.accept().unwrap();
    let (mut buffer, mut served, mut refused) = (Vec::new(), false, false);
    while let Some(message) = next(&mut control, &mut buffer) {
        match message {
            Message::Hello { .. } => {
                let protocol = PROTOCOL + u32::from(on_spawn == "other-version");
                send(&mut control, &Message::HostHello { protocol, connection: 1 });
            }
            Message::Spawn { .. } if on_spawn == "close" => break,
            Message::Spawn { session, size, .. }
                if ["serve-one", "fill", "deaf-to-end"].contains(&on_spawn.as_str()) && !served =>
            {
                served = true;
                send(&mut control, &Message::Spawned { session, shell_pid: std::process::id() });
                let (mut data, _) = listener.accept().unwrap();
                next(&mut data, &mut Vec::new()).unwrap();
                send(&mut data, &Message::Attached { session, log_cut: false, size, parts: Vec::new() });
                data.write_all(b"ready\r\n").unwrap();
                std::thread::spawn(move || std::io::copy(&mut data.try_clone().unwrap(), &mut data));
            }
            Message::Spawn { session, .. } if on_spawn == "fill" => {
                let reason = if refused { NotStartedReason::Denied } else { NotStartedReason::Limit };
                refused = true;
                send(&mut control, &Message::NotStarted { session, reason });
            }
            Message::AskRunning { session, question } => {
                let kind = ::terminal::Running::Idle;
                send(&mut control, &Message::Running { session, question, kind });
            }
            Message::End { session } if on_spawn != "deaf-to-end" => {
                send(&mut control, &Message::Exited { session, status: 0 });
            }
            _ => {}
        }
    }
    std::fs::remove_file(socket).unwrap();
}

fn next(stream: &mut UnixStream, buffer: &mut Vec<u8>) -> Option<Message> {
    loop {
        if let Ok((message, used)) = decode(buffer) {
            buffer.drain(..used);
            return Some(message);
        }
        let mut chunk = [0; 1024];
        let read = stream.read(&mut chunk).ok().filter(|read| *read > 0)?;
        buffer.extend_from_slice(&chunk[..read]);
    }
}

fn send(stream: &mut UnixStream, message: &Message) {
    // The other side may have closed already.
    let _ = stream.write_all(&encode(message).unwrap());
}

/// A user whose terminals' host is whatever the test puts in the helper's place.
pub(super) struct Broken {
    pub(super) user: User,
}

impl Broken {
    pub(super) fn new() -> Self {
        // Before the first start, so that no warning is lost.
        warnings();
        let user = User::new();
        std::fs::create_dir(user.root.join("helpers")).unwrap();
        let broken = Self { user };
        broken.real_helper();
        broken
    }

    fn helper(&self) -> PathBuf {
        self.user.root.join("helpers").join(HELPER_NAME)
    }

    pub(super) fn real_helper(&self) {
        let _ = std::fs::remove_file(self.helper());
        std::os::unix::fs::symlink(HOST, self.helper()).unwrap();
    }

    /// A helper that records its pid and goes on as `then`.
    pub(super) fn script_helper(&self, then: &str) {
        std::fs::remove_file(self.helper()).unwrap();
        let script = format!("#!/bin/sh\necho $$ >> '{}'\n{then}\n", self.user.root.join("pids").display());
        std::fs::write(self.helper(), script).unwrap();
        std::fs::set_permissions(self.helper(), std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    pub(super) fn stand_in(&self, on_spawn: &str) {
        self.stand_in_after("", on_spawn);
    }

    pub(super) fn stand_in_after(&self, first: &str, on_spawn: &str) {
        self.script_helper(&format!(
            "{first}exec env {STAND_IN}='{}' {ON_SPAWN}={on_spawn} '{}' --exact \
             components::terminal::host_failures::a_stand_in_host",
            self.runtime().display(),
            std::env::current_exe().unwrap().display(),
        ));
    }

    pub(super) fn runtime(&self) -> PathBuf {
        self.user.root.join("run").join("simple-ide")
    }

    pub(super) fn facts(&self) -> ExecutableLaunchFacts {
        let (run, state) = (self.user.root.join("run"), self.user.root.join("state"));
        let variables = [("XDG_RUNTIME_DIR", run.as_os_str()), ("XDG_STATE_HOME", state.as_os_str())];
        ExecutableLaunchFacts::injected(&self.user.root.join("helpers"), &variables).at_home(&self.user.root)
    }

    pub(super) fn init(&self, cx: &mut TestAppContext) {
        self.user.launch(Arc::new(self.facts()), &Choices::all_on(), cx);
    }

    pub(super) fn pids(&self) -> Vec<u32> {
        let pids = std::fs::read_to_string(self.user.root.join("pids")).unwrap_or_default();
        pids.lines().map(|pid| pid.parse().unwrap()).collect()
    }

    /// The pid of the `count`th helper, once it has recorded it.
    fn helper_pid(&self, count: usize) -> u32 {
        let started = Instant::now();
        loop {
            if let Some(pid) = self.pids().get(count - 1) {
                return *pid;
            }
            assert!(started.elapsed() < Duration::from_secs(5), "no helper");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Waits for every helper, host and socket to go; the window lets go of a closed shell on the test clock.
    pub(super) fn nothing_is_left(&self, cx: &mut TestAppContext) {
        let started = Instant::now();
        loop {
            // A zombie is left too.
            let helpers: Vec<u32> =
                self.pids().into_iter().filter(|pid| process_state(*pid).is_some()).collect();
            let (hosts, sockets) = (self.user.hosts(), self.user.sockets());
            if helpers.is_empty() && hosts.is_empty() && sockets == 0 {
                return;
            }
            let left = format!("left: helpers {helpers:?}, hosts {hosts:?}, {sockets} sockets");
            assert!(started.elapsed() < Duration::from_secs(10), "{left}");
            advance(cx, 100);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The warnings that name this user's folders.
    fn warned(&self) -> Vec<String> {
        let root = self.user.root.display().to_string();
        warnings().lock().unwrap().iter().filter(|line| line.contains(&root)).cloned().collect()
    }

    /// A window on a kept layout of three terminals, made with a working host. From now on the helper is as `spoil`
    /// leaves it; the starts wait at the gate.
    pub(super) fn kept_tabs(&self, folder: &Path, spoil: impl FnOnce(), cx: &mut TestAppContext) -> (Gate, Fixture) {
        self.init(cx);
        let first = window_only(cx, Some(folder));
        first.click("new-terminal", cx);
        first.click("new-terminal", cx);
        first.frame(cx);
        cx.run_until_parked();
        cx.update_window(first.window.into(), |_, window, _| window.remove_window()).unwrap();
        cx.run_until_parked();
        drop(first);
        cx.update(|_| {});
        self.nothing_is_left(cx);
        spoil();
        let gate = Gate::install(cx);
        let app = window_only(cx, Some(folder));
        assert_eq!((app.tabs(cx), starting(&app, cx)), (KEPT.map(String::from).to_vec(), 3));
        (gate, app)
    }
}

pub(super) fn starting(app: &Fixture, cx: &mut TestAppContext) -> usize {
    cx.update(|cx| terminal_component::test_support::starting(app.app.read(cx).parts(), cx))
}

/// A click that does not wait for the shell it asks for.
pub(super) fn press(app: &Fixture, id: &'static str, cx: &mut TestAppContext) {
    app.frame(cx);
    cx.update_window(app.window.into(), |_, window, cx| window.click(id, cx)).unwrap();
    cx.run_until_parked();
}

/// Lets the test clock run beside the real one, on which the host's link waits, until no terminal waits for a shell.
/// `meanwhile` is what the user does all the while. Returns how long it took.
pub(super) fn settle(
    app: &Fixture,
    cx: &mut TestAppContext,
    mut meanwhile: impl FnMut(&mut TestAppContext),
) -> Duration {
    let started = Instant::now();
    let mut last = started;
    while starting(app, cx) > 0 {
        meanwhile(cx);
        app.frame(cx);
        std::thread::sleep(Duration::from_millis(5));
        let now = Instant::now();
        advance(cx, (now - last).as_millis() as u64);
        last = now;
        assert!(started.elapsed() < Duration::from_secs(10), "a terminal still waits for its shell");
    }
    started.elapsed()
}

pub(super) fn no_tab_has_a_shell(app: &Fixture, tabs: &[&str], cx: &mut TestAppContext) {
    for tab in tabs {
        app.select_tab(tab, cx);
        assert!(app.not_started(cx).is_some(), "{tab}");
    }
}

// Breaks (bug): a zombie helper; a left-over socket; a button that starts no host.
#[gpui_kit::test]
fn a_helper_that_ends_at_once_is_told_and_try_again_starts_a_host(cx: &mut TestAppContext) {
    let broken = Broken::new();
    broken.init(cx);
    broken.script_helper("exit 3");
    let (_guard, folder) = dir();
    let app = window_only(cx, Some(&folder));
    let title = "Cannot start the terminal host: it ended at once (exit status: 3).";
    assert_eq!(app.toasts(cx), [host_toast(title)]);
    no_tab_has_a_shell(&app, &["sh 1"], cx);
    broken.nothing_is_left(cx);

    broken.real_helper();
    app.try_again(title, cx);
    app.wait_until("the shell", cx, |app, cx| cx.update(|cx| app.shell(cx).is_some()));
    app.run("echo back", cx);
    app.wait_for_line("back", cx);
    app.close_tab("sh 1", cx);
    broken.nothing_is_left(cx);
}

// Breaks (bug): a window frozen once per kept terminal; a notice each.
#[gpui_kit::test]
fn kept_tabs_share_one_wait_and_one_notice_for_a_helper_that_ends_late(cx: &mut TestAppContext) {
    let broken = Broken::new();
    let (_guard, folder) = dir();
    let (gate, app) = broken.kept_tabs(&folder, || broken.script_helper("sleep 3; exit 3"), cx);
    gate.release(usize::MAX);
    let mut next = KEPT.iter().cycle();
    let mut slowest = Duration::ZERO;
    let took = settle(&app, cx, |cx| {
        let clicked = Instant::now();
        let tab = next.next().unwrap();
        app.select_tab(tab, cx);
        assert_eq!(app.active_tab(cx).as_deref(), Some(*tab));
        slowest = slowest.max(clicked.elapsed());
    });
    assert!(took > Duration::from_secs(3) && took < Duration::from_secs(5), "{took:?}");
    assert!(slowest < Duration::from_secs(1), "a click {slowest:?}");
    no_tab_has_a_shell(&app, &KEPT, cx);
    let title = "Cannot start the terminal host: it ended at once (exit status: 3).";
    assert_eq!(app.toasts(cx), [host_toast(title)]);
    assert_eq!(broken.pids().len(), 1);
    assert_eq!(broken.warned().len(), 1, "{:?}", broken.warned());
    broken.nothing_is_left(cx);
}

// Breaks (bug): 2 s of spinner per kept tab.
#[gpui_kit::test]
fn kept_tabs_share_one_wait_for_a_host_that_never_answers_a_spawn(cx: &mut TestAppContext) {
    let broken = Broken::new();
    let (_guard, folder) = dir();
    let (gate, app) = broken.kept_tabs(&folder, || broken.stand_in("ignore"), cx);
    gate.release(usize::MAX);
    let took = settle(&app, cx, |_| {});
    assert!(took < Duration::from_secs(3), "{took:?}");
    no_tab_has_a_shell(&app, &KEPT, cx);
    assert_eq!(app.toasts(cx), [not_started_toast()]);
    assert_eq!(broken.pids().len(), 1);
    broken.nothing_is_left(cx);

    press(&app, "new-terminal", cx);
    settle(&app, cx, |_| {});
    assert_eq!(broken.pids().len(), 2, "a new host");
    broken.nothing_is_left(cx);
}

// Breaks (bug): another host for each terminal asked for a moment later, with the rest of its 2 s, and a second notice.
#[gpui_kit::test]
fn terminals_asked_for_one_after_another_share_a_host_that_never_answers(cx: &mut TestAppContext) {
    let broken = Broken::new();
    broken.init(cx);
    broken.stand_in("ignore");
    let gate = Gate::install(cx);
    let (_guard, folder) = dir();
    let app = window_only(cx, Some(&folder));
    for _ in 0..2 {
        std::thread::sleep(Duration::from_millis(50));
        press(&app, "new-terminal", cx);
    }
    gate.release(usize::MAX);
    settle(&app, cx, |_| {});
    no_tab_has_a_shell(&app, &KEPT, cx);
    assert_eq!(broken.pids().len(), 1, "hosts started");
    assert_eq!(app.toasts(cx), [not_started_toast()]);
    broken.nothing_is_left(cx);
}

// Breaks (bug): a terminal that works is lost with one that does not start, or with its host.
#[gpui_kit::test]
fn a_spawn_that_is_not_answered_leaves_the_terminals_of_the_same_host(cx: &mut TestAppContext) {
    let broken = Broken::new();
    broken.init(cx);
    broken.stand_in("serve-one");
    let (_guard, folder) = dir();
    let app = window_only(cx, Some(&folder));
    app.wait_for_text("ready", cx);
    press(&app, "new-terminal", cx);
    press(&app, "new-terminal", cx);
    let took = settle(&app, cx, |_| {});
    assert!(took < Duration::from_secs(3), "{took:?}");
    no_tab_has_a_shell(&app, &["sh 2", "sh 3"], cx);
    assert_eq!(app.toasts(cx), [not_started_toast()]);

    app.select_tab("sh 1", cx);
    app.keys("o k", cx);
    app.wait_for_text("ok", cx);
    assert_eq!(broken.pids().len(), 1);
    app.close_tab("sh 1", cx);
    app.wait_until("the close", cx, |app, cx| app.tabs(cx).len() == 2);
    broken.nothing_is_left(cx);
}

// Breaks (bug): a host started for each kept tab after one that died under the first.
#[gpui_kit::test]
fn a_host_lost_during_a_start_answers_the_tabs_that_waited(cx: &mut TestAppContext) {
    let broken = Broken::new();
    let (_guard, folder) = dir();
    let (gate, app) = broken.kept_tabs(&folder, || broken.stand_in("close"), cx);
    gate.release(usize::MAX);
    settle(&app, cx, |_| {});
    no_tab_has_a_shell(&app, &KEPT, cx);
    assert_eq!(app.toasts(cx), [not_started_toast()]);
    assert_eq!(broken.pids().len(), 1);

    press(&app, "new-terminal", cx);
    settle(&app, cx, |_| {});
    assert_eq!(broken.pids().len(), 2, "a press after the loss tries again");
    broken.nothing_is_left(cx);
}

// Breaks (bug): every tab of the window spinning for ever, with Restart Terminal disabled, behind one start that hangs
// outside the link's waits.
#[gpui_kit::test]
fn a_start_that_never_returns_holds_no_tab_past_its_own_deadline(cx: &mut TestAppContext) {
    let broken = Broken::new();
    broken.init(cx);
    broken.script_helper(&format!("exec '{HOST}' \"$@\""));
    let gate = Gate::install(cx);
    let (_guard, folder) = dir();
    let app = window_only(cx, Some(&folder));
    advance(cx, 500);
    press(&app, "new-terminal", cx);
    advance(cx, 1499);
    assert_eq!(starting(&app, cx), 2);
    advance(cx, 1);
    assert_eq!(starting(&app, cx), 1, "the first tab, 2 s after its press");
    advance(cx, 499);
    assert_eq!(starting(&app, cx), 1);
    advance(cx, 1);
    assert_eq!(starting(&app, cx), 0, "the second tab, 2 s after its press");
    no_tab_has_a_shell(&app, &["sh 1", "sh 2"], cx);
    assert_eq!(app.toasts(cx), [not_started_toast()]);
    for tab in ["sh 1", "sh 2"] {
        app.select_tab(tab, cx);
        press(&app, "restart-terminal", cx);
    }
    assert_eq!(starting(&app, cx), 2, "Restart Terminal is enabled in both");
    advance(cx, 2000);

    assert_eq!(gate.begun(), 1);
    gate.release(usize::MAX);
    // The starts run one after another, so an answer to a later one says the late one has returned. It may have
    // started a host or, past the real time its press gave it, none.
    press(&app, "restart-terminal", cx);
    app.wait_until("the start after the late one", cx, |app, cx| starting(app, cx) == 0);
    assert_eq!(gate.begun(), 2, "a start given up while it waited its turn was begun");
    no_tab_has_a_shell(&app, &["sh 1"], cx);
    app.close_tab("sh 2", cx);
    broken.nothing_is_left(cx);
}

// Breaks (bug): two notices for one start; a reason that changes from run to run. The test clock stands still, so the
// tab's limit never ends the wait: the fastest run under 2 s shows that the link gives up before the tab would.
#[gpui_kit::test]
fn a_link_that_fails_just_before_the_deadline_gives_the_one_reason(cx: &mut TestAppContext) {
    let broken = Broken::new();
    broken.init(cx);
    broken.stand_in("serve-one");
    let (_guard, folder) = dir();
    let app = window_only(cx, Some(&folder));
    app.wait_for_text("ready", cx);
    let mut fastest = Duration::MAX;
    for run in 1..10 {
        // The link's time runs from the click, which lies between the two readings.
        let before = Instant::now();
        press(&app, "new-terminal", cx);
        let started = Instant::now();
        while starting(&app, cx) > 0 {
            std::thread::sleep(Duration::from_millis(5));
            cx.run_until_parked();
            assert!(started.elapsed() < Duration::from_secs(10), "run {run}: the terminal still waits for its shell");
        }
        assert!(before.elapsed() >= Duration::from_millis(1850), "run {run}: {:?}", before.elapsed());
        fastest = fastest.min(started.elapsed());
        assert_eq!(app.toasts(cx), [not_started_toast()], "run {run}");
    }
    assert!(fastest < Duration::from_secs(2), "{fastest:?}");
    app.select_tab("sh 1", cx);
    app.close_tab("sh 1", cx);
    app.wait_until("the close", cx, |app, cx| app.tabs(cx).len() == 9);
    broken.nothing_is_left(cx);
}

// Breaks (bug): the reason of a silent host lost to whoever reads the log.
#[gpui_kit::test]
fn the_log_names_why_a_silent_host_was_not_reached(cx: &mut TestAppContext) {
    let broken = Broken::new();
    broken.init(cx);
    broken.script_helper("exec sleep 60");
    let gate = Gate::install(cx);
    gate.release(usize::MAX);
    let (_guard, folder) = dir();

    let app = window_only(cx, Some(&folder));
    let pid = broken.helper_pid(1);
    // `bind` also listens: under its real name the socket appears only when nobody listens any more.
    let before = broken.runtime().join("bound");
    drop(UnixListener::bind(&before).unwrap());
    std::fs::rename(&before, broken.runtime().join(format!("terminal-host-{pid}-0"))).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    close_takes(&app, cx);
    drop(app);
    let warned = broken.warned();
    assert!(warned.len() == 1 && warned[0].contains("Connection refused"), "{warned:?}");

    let app = window_only(cx, Some(&folder));
    broken.helper_pid(2);
    std::thread::sleep(Duration::from_millis(200));
    close_takes(&app, cx);
    drop(app);
    let warned = broken.warned();
    assert!(warned.len() == 2 && warned[1].contains("no socket appeared"), "{warned:?}");
    broken.nothing_is_left(cx);
}
