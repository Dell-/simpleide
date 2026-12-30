//! A slow or closed attach, and a host that hangs in the take.

use std::io::{Read, Write};
use std::net::Shutdown;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use ::terminal::protocol::{Message, encode};

use super::owners::{owner, owners, set};
use super::*;
use crate::components::terminal::starting::Gate;

/// What the relay does with a new data connection of a kept session.
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Data {
    #[default]
    Pass,
    /// Closed at once.
    Refuse,
    /// The host's answer does not reach the window.
    Hold,
    /// The connection does not reach the host.
    Delay,
}

#[derive(Default)]
struct Ways {
    data: Data,
    hold_take: bool,
    /// The host's answer to a `Take` does not reach the window.
    hold_answer: bool,
    /// The window's connection is closed where the answer to its `Take` would reach it.
    drop_answer: bool,
    /// The one session whose data connections are closed at once.
    refused: Option<u32>,
    kept: Vec<u32>,
    /// The session and the time of each data connection of a kept session.
    tried: Vec<(u32, Instant)>,
    /// The sessions whose answer is held.
    held: Vec<u32>,
    /// How many times a `Take` was sent to the relay.
    takes: usize,
}

/// A stand-in for the old window's host, between the new window and it: the test process listens under a socket name
/// of its own and passes on what it is not told to hold back.
pub(super) struct Relay {
    ways: Arc<Mutex<Ways>>,
    /// The old window's line with the relay as its host.
    pub(super) line: StateLine,
}

impl Relay {
    pub(super) fn new(user: &User, line: &StateLine) -> Self {
        let run = user.root.join("run").join("simple-ide");
        let socket = format!("terminal-host-{}-1", std::process::id());
        let listener = UnixListener::bind(run.join(&socket)).unwrap();
        let kept = line.sessions.iter().map(|session| session.id).collect();
        let ways = Arc::new(Mutex::new(Ways { kept, ..Ways::default() }));
        let (host, shared) = (run.join(&line.socket), ways.clone());
        std::thread::spawn(move || {
            for client in listener.incoming() {
                let Ok(client) = client else { return };
                let (host, ways) = (host.clone(), shared.clone());
                std::thread::spawn(move || serve(client, &host, &ways));
            }
        });
        let line = StateLine { host_pid: std::process::id(), socket, ..line.clone() };
        Self { ways, line }
    }

    pub(super) fn data(&self, data: Data) {
        self.ways.lock().unwrap().data = data;
    }

    pub(super) fn refuse_only(&self, session: u32) {
        self.ways.lock().unwrap().refused = Some(session);
    }

    pub(super) fn hold_take(&self, hold: bool) {
        self.ways.lock().unwrap().hold_take = hold;
    }

    pub(super) fn hold_answer(&self) {
        self.ways.lock().unwrap().hold_answer = true;
    }

    /// From a thread of its own: a window's close holds the test's thread.
    pub(super) fn release_answer_after(&self, wait: Duration) {
        let ways = self.ways.clone();
        std::thread::spawn(move || {
            std::thread::sleep(wait);
            ways.lock().unwrap().hold_answer = false;
        });
    }

    pub(super) fn drop_answer(&self) {
        self.ways.lock().unwrap().drop_answer = true;
    }

    pub(super) fn takes(&self) -> usize {
        self.ways.lock().unwrap().takes
    }

    fn held(&self) -> Vec<u32> {
        self.ways.lock().unwrap().held.clone()
    }

    pub(super) fn tried(&self, session: u32) -> Vec<Instant> {
        let ways = self.ways.lock().unwrap();
        ways.tried.iter().filter(|(of, _)| *of == session).map(|(_, at)| *at).collect()
    }

    /// A new window whose kept tabs have asked for their sessions, as in a launch, while the take has no answer
    /// until `hold_take(false)`.
    pub(super) fn given(&self, old: &Old, wait: Duration, cx: &mut TestAppContext) -> (Fixture, Task<()>) {
        self.given_line(&self.line, old, wait, cx)
    }

    /// `given` with the line another new window of these sessions saved.
    pub(super) fn given_line(
        &self,
        line: &StateLine,
        old: &Old,
        wait: Duration,
        cx: &mut TestAppContext,
    ) -> (Fixture, Task<()>) {
        self.hold_take(true);
        let new = window_only(cx, None);
        let take = adopt(&new, adopted(&line.encode(), &[std::process::id()], wait), cx);
        open_folder(&new, &old.folder, cx);
        let mut names: Vec<&str> = line.sessions.iter().map(|session| session.label.as_str()).collect();
        names.sort_unstable();
        wait_for_names(&new, &names, cx);
        (new, take)
    }
}

fn serve(mut client: UnixStream, host: &Path, ways: &Arc<Mutex<Ways>>) {
    let mut first = vec![0; 4];
    if client.read_exact(&mut first).is_err() {
        return;
    }
    let length = u32::from_le_bytes(first[..4].try_into().unwrap()) as usize;
    first.resize(4 + length, 0);
    if client.read_exact(&mut first[4..]).is_err() {
        return;
    }
    let data = encode(&Message::Data { session: 0, owner: 0 }).unwrap();
    let session = (first[4] == data[4]).then(|| u32::from_le_bytes(first[5..9].try_into().unwrap()));
    let session = session.filter(|session| ways.lock().unwrap().kept.contains(session));
    if let Some(session) = session {
        let mut ways = ways.lock().unwrap();
        ways.tried.push((session, Instant::now()));
        if ways.data == Data::Refuse || ways.refused == Some(session) {
            return;
        }
    }
    while session.is_some() && ways.lock().unwrap().data == Data::Delay {
        std::thread::sleep(Duration::from_millis(10));
    }
    let Ok(mut server) = UnixStream::connect(host) else { return };
    if server.write_all(&first).is_err() {
        return;
    }
    let (mut from, mut to) = (server.try_clone().unwrap(), client.try_clone().unwrap());
    let answers = ways.clone();
    let took = Arc::new(AtomicBool::new(false));
    let answering = took.clone();
    std::thread::spawn(move || {
        let mut buffer = [0; 16 * 1024];
        let mut noted = false;
        while let Ok(count @ 1..) = from.read(&mut buffer) {
            while let Some(session) = session {
                let mut ways = answers.lock().unwrap();
                if ways.data != Data::Hold {
                    break;
                }
                if !std::mem::replace(&mut noted, true) {
                    ways.held.push(session);
                }
                drop(ways);
                std::thread::sleep(Duration::from_millis(10));
            }
            if answering.load(Ordering::SeqCst) {
                if answers.lock().unwrap().drop_answer {
                    break;
                }
                while answers.lock().unwrap().hold_answer {
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
            if to.write_all(&buffer[..count]).is_err() {
                break;
            }
        }
        // An error means the other side has closed it.
        let _ = to.shutdown(Shutdown::Both);
    });
    let take = encode(&Message::Take).unwrap();
    let mut buffer = [0; 16 * 1024];
    while let Ok(count @ 1..) = client.read(&mut buffer) {
        if buffer[..count] == take[..] {
            ways.lock().unwrap().takes += 1;
            took.store(true, Ordering::SeqCst);
        }
        while buffer[..count] == take[..] && ways.lock().unwrap().hold_take {
            std::thread::sleep(Duration::from_millis(10));
        }
        if server.write_all(&buffer[..count]).is_err() {
            break;
        }
    }
    // An error means the other side has closed it.
    let _ = server.shutdown(Shutdown::Both);
}

/// Lets the test clock run beside the real one, on which the link waits, for `span`.
pub(super) fn beside(app: &Fixture, span: Duration, cx: &mut TestAppContext) {
    let started = Instant::now();
    let mut last = started;
    while started.elapsed() < span {
        std::thread::sleep(Duration::from_millis(5));
        let now = Instant::now();
        cx.executor().advance_clock(now - last);
        cx.run_until_parked();
        app.frame(cx);
        last = now;
    }
    // The last frame: on a busy PC it may take longer than the whole `span`.
    cx.executor().advance_clock(last.elapsed());
    cx.run_until_parked();
}

/// The session and the shell of the kept tab `label`.
pub(super) fn session_of(line: &StateLine, label: &str) -> (u32, u32) {
    let session = line.sessions.iter().find(|session| session.label == label).expect("a session");
    (session.id, session.shell_pid)
}

pub(super) fn assert_attached(new: &Fixture, old: &Old, line: &StateLine, tabs: &[&str], cx: &mut TestAppContext) {
    new.wait_until("the attaches", cx, |new, cx| {
        advance(cx, 10);
        starting(new, cx) == 0
    });
    for tab in tabs {
        new.select_tab(tab, cx);
        assert_eq!(new.not_started(cx), None, "{tab}");
        let file = format!("attached{}", tab.replace(' ', ""));
        assert_eq!(shell_of_tab(new, &old.folder, &file, cx), session_of(line, tab).1, "{tab}");
    }
}

/// `Fixture::click` waits for every terminal's shell, so the clicks here are made without it.
pub(super) fn close_waiting(app: &Fixture, tab: &str, cx: &mut TestAppContext) {
    app.hover(app.numbered("tab", tab, cx), cx);
    app.frame(cx);
    let close = app.numbered("close", tab, cx);
    cx.update_window(app.window.into(), |_, window, cx| window.click(close, cx)).unwrap();
    app.wait_until("the close's question", cx, |app, cx| app.tab_lines(cx).is_some());
    press(app, "close-confirm-accept", cx);
    app.wait_until("the close", cx, |app, cx| !app.tabs(cx).iter().any(|name| name == tab));
}

// Breaks (bug): a terminal given up after one failed try; a host asked without a pause; keys lost, doubled or out of
// order behind a try that failed; a shell replaced by a press while its tab waits.
#[gpui_kit::test]
fn a_try_that_fails_is_made_again_and_what_was_typed_arrives_once(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let relay = Relay::new(&user, &line);
    relay.data(Data::Refuse);
    let (new, take) = relay.given(&old, Duration::from_secs(20), cx);
    relay.hold_take(false);
    finish(&new, take, cx);
    press(&new, "terminal-waiting", cx);
    new.run("echo a >> typed", cx);
    new.run("echo b >> typed", cx);

    beside(&new, Duration::from_millis(2400), cx);
    assert_eq!(starting(&new, cx), 2);
    assert!(new.first_strip(cx).actions[0].disabled, "Restart Terminal");
    for tab in ["sh 1", "sh 2"] {
        let tries = relay.tried(session_of(&line, tab).0);
        assert!(tries.len() >= 3, "{tab}: {} tries", tries.len());
        // The relay sees a try some time after its begin, so one pause says little: they are measured together.
        let (span, pauses) = (tries[tries.len() - 1] - tries[0], tries.len() as u32 - 1);
        assert!(span >= Duration::from_millis(400) * pauses, "{tab}: {pauses} pauses in {span:?}");
    }

    relay.data(Data::Pass);
    beside(&new, Duration::from_millis(1000), cx);
    assert_attached(&new, &old, &line, &["sh 1", "sh 2"], cx);
    assert_eq!(std::fs::read_to_string(old.folder.join("typed")).unwrap(), "a\nb\n");
}

// Breaks (bug): a slow host costing every terminal; a frozen window.
#[gpui_kit::test]
fn the_tabs_of_a_host_that_stops_after_the_take_attach_when_it_goes_on(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let new = window_only(cx, None);
    let take = adopt(&new, adopted(&line.encode(), &[old.host], Duration::from_secs(20)), cx);
    finish(&new, take, cx);
    let stopped = Stopped::pid(old.host);
    open_folder(&new, &old.folder, cx);
    new.wait_until("the kept tabs", cx, |new, cx| new.tabs(cx) == ["sh 1", "sh 2"]);

    beside(&new, Duration::from_secs(3), cx);
    assert_eq!(starting(&new, cx), 2);
    drop(stopped);
    beside(&new, Duration::from_millis(1000), cx);
    assert_attached(&new, &old, &line, &["sh 1", "sh 2"], cx);
    assert_eq!(user.hosts(), [old.host]);
}

// Breaks (bug): a new terminal that waits behind the attaches; a restore without an end behind a start that hangs.
#[gpui_kit::test]
fn slow_attaches_and_a_start_that_hangs_do_not_hold_each_other(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let relay = Relay::new(&user, &line);
    relay.data(Data::Hold);
    let gate = Gate::install(cx);
    gate.release(1);
    let (new, take) = relay.given(&old, Duration::from_secs(20), cx);
    relay.hold_take(false);

    let pressed = Instant::now();
    press(&new, "new-terminal", cx);
    new.wait_until("the new shell", cx, |new, cx| {
        advance(cx, 10);
        starting(new, cx) == 2
    });
    assert!(pressed.elapsed() < Duration::from_secs(4), "{:?}", pressed.elapsed());
    assert_eq!(host_of_shell(&new, &old.folder, "own", cx), old.host);
    press(&new, "new-terminal", cx);
    // The kept tabs go on waiting when the hung start's own tab is given up.
    let pressed = Instant::now();
    while (starting(&new, cx), gate.begun()) != (2, 2) {
        assert!(pressed.elapsed() < Duration::from_secs(10), "the hung start's tab still waits");
        beside(&new, Duration::from_millis(250), cx);
    }

    relay.data(Data::Pass);
    finish(&new, take, cx);
    new.wait_until("the attaches", cx, |new, cx| {
        advance(cx, 10);
        starting(new, cx) == 0
    });
    for tab in ["sh 1", "sh 2"] {
        new.select_tab(tab, cx);
        let file = format!("attached{}", tab.replace(' ', ""));
        assert_eq!(shell_of_tab(&new, &old.folder, &file, cx), session_of(&line, tab).1, "{tab}");
    }
}

// Breaks (bug): a shell left running without a tab; a closed terminal that comes back.
#[gpui_kit::test]
fn a_tab_closed_while_its_try_is_under_way_or_queued_ends_its_session(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, _) = two_tabs(&user, cx);
    old.app.click("new-terminal", cx);
    old.app.wait_for_shells(cx);
    let line = line_of(&old.app, cx);
    let relay = Relay::new(&user, &line);
    relay.data(Data::Hold);
    let (new, take) = relay.given(&old, Duration::from_secs(20), cx);
    relay.hold_take(false);
    new.wait_until("the first try", cx, |_, _| !relay.held().is_empty());
    assert_eq!(relay.held(), [session_of(&line, "sh 1").0]);

    close_waiting(&new, "sh 1", cx);
    close_waiting(&new, "sh 2", cx);
    for tab in ["sh 1", "sh 2"] {
        wait_until_gone(session_of(&line, tab).1, Duration::from_secs(5));
    }

    relay.data(Data::Pass);
    finish(&new, take, cx);
    beside(&new, Duration::from_millis(1000), cx);
    assert_attached(&new, &old, &line, &["sh 3"], cx);
    assert_eq!(new.tabs(cx), ["sh 3"]);
}

// Breaks (bug): a terminal closed before the host answered comes back, or its shell runs on without a tab.
#[gpui_kit::test]
fn a_tab_closed_before_the_take_has_answered_ends_its_session_when_it_does(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let relay = Relay::new(&user, &line);
    let (new, take) = relay.given(&old, Duration::from_secs(20), cx);
    close_waiting(&new, "sh 1", cx);

    relay.hold_take(false);
    finish(&new, take, cx);
    wait_until_gone(session_of(&line, "sh 1").1, Duration::from_secs(5));
    assert_attached(&new, &old, &line, &["sh 2"], cx);
    assert_eq!(new.tabs(cx), ["sh 2"]);
}

// Breaks (bug): a closed tab ending a shell that stayed with the old window.
#[gpui_kit::test]
fn a_tab_closed_before_a_take_that_fails_leaves_the_old_window_its_shell(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let new = window_only(cx, None);
    let stopped = Stopped::pid(old.host);
    let take = adopt(&new, adopted(&line.encode(), &[old.host], Duration::from_secs(4)), cx);
    open_folder(&new, &old.folder, cx);
    wait_for_names(&new, &["sh 1", "sh 2"], cx);
    close_waiting(&new, "sh 1", cx);

    finish(&new, take, cx);
    drop(stopped);
    std::thread::sleep(Duration::from_millis(300));
    assert!(!taken(&old.app, cx));
    assert_eq!(sessions(&line_of(&old.app, cx)), sessions(&line));
    old.app.select_tab("sh 1", cx);
    assert_eq!(shell_of_tab(&old.app, &old.folder, "still", cx), session_of(&line, "sh 1").1);
}

// Breaks (bug): a tab that "did not start", or waits for ever, for a shell that ended before its attach.
#[gpui_kit::test]
fn a_shell_that_ends_before_its_attach_is_not_kept(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let relay = Relay::new(&user, &line);
    relay.data(Data::Hold);
    let (new, take) = relay.given(&old, Duration::from_secs(20), cx);
    relay.hold_take(false);
    new.wait_until("the first try", cx, |_, _| !relay.held().is_empty());
    assert_eq!(relay.held(), [session_of(&line, "sh 1").0]);
    // The host counts the session as attached only once its answer is written.
    std::thread::sleep(Duration::from_millis(200));
    let shell = session_of(&line, "sh 1").1;
    signal("-KILL", shell);
    wait_until_gone(shell, Duration::from_secs(5));

    beside(&new, Duration::from_millis(2500), cx);
    relay.data(Data::Pass);
    finish(&new, take, cx);
    beside(&new, Duration::from_millis(1000), cx);
    new.select_tab("sh 1", cx);
    assert!(new.shows("terminal-restart", cx) && new.shows("terminal-close", cx));
    let [state, _] = new.not_started(cx).expect("a tab without a shell");
    assert_eq!(state, "Cannot bring back sh 1: its shell ended during the restart.");
    assert_attached(&new, &old, &line, &["sh 2"], cx);
}

// Breaks (bug): a terminal whose shell ends during the restart, before its screen is in the new window, gone with its
// tab and no word.
#[gpui_kit::test]
fn a_shell_that_ends_before_its_attach_reaches_the_host_keeps_its_tab(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let relay = Relay::new(&user, &line);
    relay.data(Data::Delay);
    let (new, take) = relay.given(&old, Duration::from_secs(20), cx);
    relay.hold_take(false);
    let (session, shell) = session_of(&line, "sh 1");
    new.wait_until("the first try", cx, |_, _| !relay.tried(session).is_empty());
    signal("-KILL", shell);
    wait_until_gone(shell, Duration::from_secs(5));
    // The host reports the end after the shell's output has drained.
    beside(&new, Duration::from_millis(500), cx);
    relay.data(Data::Pass);
    finish(&new, take, cx);
    beside(&new, Duration::from_millis(1000), cx);

    assert_eq!(new.tabs(cx), ["sh 1", "sh 2"]);
    new.select_tab("sh 1", cx);
    let lines = [
        "Cannot bring back sh 1: its shell ended during the restart.".to_string(),
        "Its programs have ended. Restart Terminal starts a new shell in this tab; Close Terminal closes it.".into(),
    ];
    assert_eq!(new.not_started(cx), Some(lines));
    assert_attached(&new, &old, &line, &["sh 2"], cx);
    new.select_tab("sh 1", cx);
    new.click("restart-terminal", cx);
    new.wait_for_shell_view(cx);
}

// Breaks (bug): a host that hangs in the take freezing the window's terminals for good; an agent's right to what the
// user may have made their own in the old window, which goes on once the take's time is over.
#[gpui_kit::test]
fn a_host_that_hangs_in_the_take_holds_no_new_terminal_and_its_late_answer_fills_the_tabs(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, mut line) = two_tabs(&user, cx);
    set(&mut line, 0, "codex", Hand::Agent);
    let relay = Relay::new(&user, &line);
    let (new, take) = relay.given(&old, Duration::from_millis(1500), cx);

    press(&new, "new-terminal", cx);
    // Until the take's time is over, then the start's own 2 s.
    beside(&new, Duration::from_millis(3600), cx);
    assert_eq!(starting(&new, cx), 2, "the new terminal has no shell");
    assert_ne!(host_of_shell(&new, &old.folder, "own", cx), old.host);
    beside(&new, Duration::from_millis(500), cx);
    assert_eq!(starting(&new, cx), 2);

    relay.hold_take(false);
    finish(&new, take, cx);
    assert_attached(&new, &old, &line, &["sh 1", "sh 2"], cx);
    assert_eq!(owners(&new, cx)[..2], [owner("sh 1", "", false), owner("sh 2", "", false)]);
}

/// `wait_for_tabs` without the wait for their shells.
pub(super) fn wait_for_names(app: &Fixture, names: &[&str], cx: &mut TestAppContext) {
    app.wait_until("the tabs", cx, |app, cx| app.tabs(cx) == names);
}
