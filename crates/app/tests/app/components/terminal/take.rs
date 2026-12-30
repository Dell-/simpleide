//! A new window that is given another window's state line takes its host, and its kept tabs attach to their shells.

use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ::frame::registry::ExecutableLaunchFacts;
use ::terminal::HostLink;
use ::terminal::host::HELPER_NAME;
use ::terminal::protocol::PROTOCOL;
use contract::{
    AddMode, Adopted, Impact, ItemKey, Keeps, LaunchFacts, NoRoom, Over, Placement, PlacementHost, Process,
    RuntimeProblem, WINDOW_VARIABLE, WorkItem,
};
use gpui_kit::{App, Task};
use terminal_component::test_support::{Hand, StateLine, WINDOW_STATE};

use super::host_failures::{HOST, press};
use super::host_gone::lost;
use super::host_hangs::{Stopped, signal};
use super::hosted::{User, WITHOUT_HOST, written};
use super::starting::advance;
use super::*;
use crate::components::agent_tools::terminals::rename_tab;
use crate::frame::process_init::window_only;

mod closed;
mod crashed;
mod cut_line;
#[cfg(unix)]
mod ended;
mod giving_up;
mod holds;
mod late;
mod left;
mod owners;
mod pressed;
mod proof;
mod slow;
mod stuck;
mod tabs;
mod waits;
mod words;

/// No tab is added to a panel by the take.
struct NoPlacement;

impl PlacementHost for NoPlacement {
    fn add(&self, _: Box<dyn WorkItem>, _: AddMode, _: &mut App) -> Result<ItemKey, NoRoom> {
        unreachable!("a tab was added")
    }

    fn show(&self, _: ItemKey, _: bool, _: &mut App) {}

    fn keep(&self, _: ItemKey, _: &mut App) {}

    fn close(&self, _: ItemKey, _: &mut App) {}

    fn exists(&self, _: ItemKey, _: &App) -> bool {
        false
    }
}

/// Takes the tabs the take gives, and shows none of them.
#[derive(Default)]
struct Added(RefCell<Vec<Box<dyn WorkItem>>>);

impl PlacementHost for Added {
    fn add(&self, item: Box<dyn WorkItem>, _: AddMode, _: &mut App) -> Result<ItemKey, NoRoom> {
        self.0.borrow_mut().push(item);
        Ok(ItemKey(u64::MAX))
    }

    fn show(&self, _: ItemKey, _: bool, _: &mut App) {}

    fn keep(&self, _: ItemKey, _: &mut App) {}

    fn close(&self, _: ItemKey, _: &mut App) {}

    fn exists(&self, _: ItemKey, _: &App) -> bool {
        true
    }
}

/// A window with one shell, whose host has another window's number in its variables, and what that window saved.
struct Old {
    app: Fixture,
    host: u32,
    line: String,
    folder: PathBuf,
    _guard: tempfile::TempDir,
}

fn keeps() -> Vec<Keeps> {
    ["terminal", "terminal-host", "keeping-host"].map(|id| Keeps { component: id.into(), version: PROTOCOL }).into()
}

fn old_window(user: &User, cx: &mut TestAppContext) -> Old {
    let mut env = user.env();
    env.push((WINDOW_VARIABLE.into(), "1".into()));
    cx.update(|cx| terminal_component::test_support::use_env(cx, &env));
    let (guard, folder) = dir();
    let app = window_only(cx, Some(&folder));
    let host = written(&app, &folder, "echo $PPID", "old", cx).trim().parse().unwrap();
    cx.update(|cx| terminal_component::test_support::use_env(cx, &user.env()));
    let kept = cx.update(|cx| (WINDOW_STATE.save)(&keeps(), app.app.read(cx).parts(), cx)).expect("a line");
    Old { app, host, line: kept.text, folder, _guard: guard }
}

/// The writer of a record that lives.
fn this_process() -> Process {
    let pid = std::process::id();
    Process { pid, start: workbench::record::process_start(pid).unwrap() }
}

fn adopted(line: &str, alive: &[u32], wait: Duration) -> Adopted {
    let until = Instant::now() + wait;
    let start = |pid| workbench::record::process_start(pid).unwrap_or(0);
    let alive = alive.iter().map(|&pid| Process { pid, start: start(pid) }).collect();
    Adopted { text: line.into(), alive, until, give_up: until + Duration::from_secs(60), writer_gone: false, writer: this_process() }
}

fn adopt(app: &Fixture, given: Adopted, cx: &mut TestAppContext) -> Task<()> {
    let ports = app.ports(cx);
    let placement = Placement::new(Rc::new(NoPlacement));
    cx.update(|cx| app.app.update(cx, |window, cx| (WINDOW_STATE.adopt)(given, window.parts(), &ports, placement, cx)))
}

fn finish(app: &Fixture, task: Task<()>, cx: &mut TestAppContext) {
    let done = Rc::new(Cell::new(false));
    let put = done.clone();
    cx.update(|cx| {
        cx.spawn(async move |_| {
            task.await;
            put.set(true);
        })
        .detach()
    });
    app.wait_until("the take's answer", cx, |_, cx| {
        advance(cx, 10);
        done.get()
    });
}

fn taken(app: &Fixture, cx: &mut TestAppContext) -> bool {
    cx.update(|cx| (WINDOW_STATE.taken)(app.app.read(cx).parts(), cx))
}

fn open_folder(app: &Fixture, folder: &Path, cx: &mut TestAppContext) {
    app.click("open-folder-primary", cx);
    app.choose(folder, cx);
}

fn host_of_shell(app: &Fixture, folder: &Path, name: &str, cx: &mut TestAppContext) -> u32 {
    written(app, folder, "echo $PPID", name, cx).trim().parse().unwrap()
}

fn looking(app: &Fixture, cx: &mut TestAppContext) -> bool {
    cx.update(|cx| terminal_component::test_support::looking(app.app.read(cx).parts()))
}

fn starting(app: &Fixture, cx: &mut TestAppContext) -> usize {
    cx.update(|cx| terminal_component::test_support::starting(app.app.read(cx).parts(), cx))
}

// Breaks (bug): shells left behind with the old window; a new terminal on a second host, or told the old window.
// With no kept layout the folder's terminal is the handed one.
#[gpui_kit::test]
fn a_window_given_the_line_takes_the_host_and_starts_its_terminals_on_it(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let old = old_window(&user, cx);
    let new = window_only(cx, None);

    let take = adopt(&new, adopted(&old.line, &[old.host], Duration::from_secs(10)), cx);
    finish(&new, take, cx);
    old.app.wait_until("the shells to be taken", cx, taken);

    let folder = old.folder.clone();
    open_folder(&new, &folder, cx);
    assert_eq!(host_of_shell(&new, &folder, "a", cx), old.host);
    let handed = StateLine::decode(&old.line).expect("a line").sessions[0].shell_pid;
    assert_eq!(written(&new, &folder, "echo $$", "shell", cx).trim(), handed.to_string());
    assert_eq!(new.tabs(cx), ["sh 1"]);
    new.click("new-terminal", cx);
    let told = written(&new, &folder, &format!("echo ${WINDOW_VARIABLE}"), "window", cx);
    assert_eq!(told.trim(), std::process::id().to_string());
    assert_eq!(user.hosts(), [old.host]);
}

// Breaks (bug): a host for nothing beside the one being taken; a tab given up while the old window still has the shells.
#[gpui_kit::test]
fn a_terminal_asked_before_the_take_has_answered_starts_after_it_on_the_taken_host(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let old = old_window(&user, cx);
    let new = window_only(cx, None);
    let stopped = Stopped::pid(old.host);

    let take = adopt(&new, adopted(&old.line, &[old.host], Duration::from_secs(20)), cx);
    let (_guard, folder) = dir();
    open_folder(&new, &folder, cx);
    press(&new, "new-terminal", cx);
    // Past a start's own bound, on both clocks.
    std::thread::sleep(Duration::from_millis(2500));
    advance(cx, 3000);
    assert_eq!(starting(&new, cx), 2, "not waiting");
    assert_eq!(user.hosts(), [old.host]);

    drop(stopped);
    finish(&new, take, cx);
    assert_eq!(host_of_shell(&new, &folder, "a", cx), old.host);
    assert_eq!(user.hosts(), [old.host]);
}

// Breaks (bug): a terminal that waits for ever for a host that hangs, or is given up as the wait for the take ends.
#[gpui_kit::test]
fn a_terminal_starts_as_in_any_launch_when_the_take_has_no_answer_in_time(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let old = old_window(&user, cx);
    let new = window_only(cx, None);
    let stopped = Stopped::pid(old.host);

    let take = adopt(&new, adopted(&old.line, &[old.host], Duration::from_millis(2500)), cx);
    let (_guard, folder) = dir();
    open_folder(&new, &folder, cx);
    new.click("new-terminal", cx);
    assert_ne!(host_of_shell(&new, &folder, "a", cx), old.host);
    finish(&new, take, cx);
    drop(stopped);
    assert!(!taken(&old.app, cx));
}

// Breaks (bug): a window that cannot be closed while the old host hangs; a host started for a closed window.
#[gpui_kit::test]
fn a_window_that_waits_for_the_take_closes_and_starts_no_host(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    // A host with no window: the close of one window of this process closes the parts of every other one too.
    let run = user.root.join("run");
    let runtime = crate::frame::test_facts(&[("XDG_RUNTIME_DIR", run.as_os_str())]).runtime().unwrap();
    let env = crate::temp_home::temp_home_env(&user.root);
    let old = HostLink::start(&runtime, || ::terminal::host::spawn(Path::new(HOST), &runtime, &env), &|| true)
        .expect("a host");
    let host = old.host_pid();
    let socket = old.socket_name().expect("a socket").to_string();
    let line = StateLine { protocol: PROTOCOL, host_pid: host, socket, sessions: Vec::new() }.encode();
    let new = window_only(cx, None);
    let stopped = Stopped::pid(host);

    let _take = adopt(&new, adopted(&line, &[host], Duration::from_secs(20)), cx);
    let (_guard, folder) = dir();
    open_folder(&new, &folder, cx);
    let closing = Instant::now();
    new.system_close(cx);
    new.wait_closed(cx);
    assert!(closing.elapsed() < Duration::from_millis(2500), "{:?}", closing.elapsed());
    assert_eq!(user.hosts(), [host]);
    drop(stopped);
    // Long enough for a `Take` sent now to reach the host, and its answer the owner.
    std::thread::sleep(Duration::from_secs(1));
    assert!(!old.is_taken(), "the closed window took the host");
}

// Breaks (bug): another window's shells taken on a line that says nothing true.
#[gpui_kit::test]
fn a_line_that_cannot_be_read_or_is_of_another_host_touches_no_host(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let old = old_window(&user, cx);
    let new = window_only(cx, None);
    let state = StateLine::decode(&old.line).expect("a line");
    let other_protocol = StateLine { protocol: PROTOCOL + 1, ..state.clone() }.encode();
    let other_socket = StateLine { socket: format!("terminal-host-{}-0", old.host + 1), ..state }.encode();
    let pid = [old.host];
    let refused: [(&str, &[u32]); 4] =
        [("2 words", &pid), (&other_protocol, &pid), (&other_socket, &pid), (&old.line, &[])];

    for (line, alive) in refused {
        let take = adopt(&new, adopted(line, alive, Duration::from_secs(10)), cx);
        finish(&new, take, cx);
        std::thread::sleep(Duration::from_millis(100));
        advance(cx, 100);
        assert!(!taken(&old.app, cx), "{line:?} {alive:?}");
    }
    let (_guard, folder) = dir();
    open_folder(&new, &folder, cx);
    new.click("new-terminal", cx);
    assert_ne!(host_of_shell(&new, &folder, "a", cx), old.host);
}

// Breaks (bug): a window without a host that takes shells it cannot hold, or whose tabs wait for them.
#[gpui_kit::test]
fn a_window_without_a_host_takes_nothing_of_the_line(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let old = old_window(&user, cx);
    user.launch_parts(WITHOUT_HOST, Arc::new(user.facts()), &Choices::all_on(), cx);
    let new = window_only(cx, None);
    let takes = |app: &Fixture, cx: &mut TestAppContext| (WINDOW_STATE.takes)(&app.ports(cx).contributions);
    assert!(takes(&old.app, cx));
    assert!(!takes(&new, cx));

    let take = adopt(&new, adopted(&old.line, &[old.host], Duration::from_secs(10)), cx);
    finish(&new, take, cx);
    std::thread::sleep(Duration::from_millis(100));
    advance(cx, 100);
    assert!(!taken(&old.app, cx), "the old window's shells were taken");
    let (_guard, folder) = dir();
    open_folder(&new, &folder, cx);
    new.wait_for_shells(cx);
    assert_eq!(host_of_shell(&new, &folder, "a", cx), std::process::id());
}

// Breaks (bug): a window whose parts are off takes the shells of the record, so that they run with no tab; or the old
// window loses them.
#[gpui_kit::test]
fn a_restart_into_a_launch_with_the_part_off_in_the_file_leaves_the_shells_to_the_old_window(cx: &mut TestAppContext) {
    for file in ["terminal-host = off\n", "terminal = off\n"] {
        let user = User::new();
        user.init(cx);
        let old = old_window(&user, cx);
        user.launch_from_file(file, cx);
        let (new, _state) = tabs::restarted(&old, &StateLine::decode(&old.line).unwrap(), cx);
        new.wait_until("folder accepted", cx, |app, cx| app.folder(cx).is_some());
        new.frame(cx);
        std::thread::sleep(Duration::from_millis(100));
        advance(cx, 100);
        assert!(!taken(&old.app, cx), "{file:?}: the old window's shells were taken");
        assert_eq!(user.hosts(), [old.host], "{file:?}");
    }
}

/// Holds the one start that asks for the helper after `armed` is set, until `go`.
#[derive(Default)]
struct Hold {
    armed: AtomicBool,
    held: AtomicBool,
    go: AtomicBool,
}

struct HeldFacts {
    facts: ExecutableLaunchFacts,
    hold: Arc<Hold>,
}

impl LaunchFacts for HeldFacts {
    fn helper(&self, name: &str) -> PathBuf {
        if name == HELPER_NAME && self.hold.armed.swap(false, Ordering::SeqCst) {
            self.hold.held.store(true, Ordering::SeqCst);
            let since = Instant::now();
            while !self.hold.go.load(Ordering::SeqCst) && since.elapsed() < Duration::from_secs(10) {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        self.facts.helper(name)
    }

    fn var(&self, name: &str) -> Option<std::ffi::OsString> {
        self.facts.var(name)
    }

    fn app_home(&self) -> Result<PathBuf, String> {
        self.facts.app_home()
    }

    fn runtime(&self) -> Result<PathBuf, RuntimeProblem> {
        self.facts.runtime()
    }
}

// Breaks (bug): the window's new terminals on the host of a start made before the take; "keep" said of shells that are
// on two hosts.
#[gpui_kit::test]
fn a_start_under_way_at_the_take_keeps_its_own_host_and_the_next_one_is_on_the_taken_host(cx: &mut TestAppContext) {
    let user = User::new();
    let hold = Arc::new(Hold::default());
    let run = user.root.join("run");
    let facts = crate::frame::test_facts(&[("XDG_RUNTIME_DIR", run.as_os_str())]).at_home(&user.root);
    user.launch(Arc::new(HeldFacts { facts, hold: hold.clone() }), &Choices::all_on(), cx);
    let old = old_window(&user, cx);
    hold.armed.store(true, Ordering::SeqCst);
    let new = window_only(cx, None);
    let (_guard, folder) = dir();
    open_folder(&new, &folder, cx);
    new.wait_until("the start", cx, |_, _| hold.held.load(Ordering::SeqCst));

    let given = adopted(&old.line, &[old.host], Duration::from_secs(10));
    let ports = new.ports(cx);
    let placement = Placement::new(Rc::new(Added::default()));
    let take = cx.update(|cx| {
        new.app.update(cx, |window, cx| (WINDOW_STATE.adopt)(given, window.parts(), &ports, placement, cx))
    });
    finish(&new, take, cx);
    hold.go.store(true, Ordering::SeqCst);
    assert_ne!(host_of_shell(&new, &folder, "a", cx), old.host);
    new.click("new-terminal", cx);
    assert_eq!(host_of_shell(&new, &folder, "b", cx), old.host);
    let own_shell = shell_of_tab(&new, &folder, "c", cx);

    let restart = new.window_restart(cx);
    let facts = cx.update(|cx| restart.facts(&keeps(), cx));
    let answer = Rc::new(RefCell::new(None));
    let put = answer.clone();
    cx.update(|cx| cx.spawn(async move |_| *put.borrow_mut() = Some(facts.await)).detach());
    new.wait_until("the answer", cx, |_, cx| {
        advance(cx, 50);
        answer.borrow().is_some()
    });
    assert_eq!(answer.take().unwrap().impacts, [("terminal", Impact::Ends)]);
    assert!(cx.update(|cx| (WINDOW_STATE.save)(&keeps(), new.app.read(cx).parts(), cx)).is_none());

    let held = holds::held(&new, cx).expect("a state");
    let line = StateLine::decode(&held.text).expect("a line");
    assert_eq!(line.host_pid, old.host);
    let taken_shells = [StateLine::decode(&old.line).expect("a line").sessions[0].shell_pid, own_shell];
    let mut named: Vec<u32> = line.sessions.iter().map(|session| session.shell_pid).collect();
    named.sort();
    let mut expected = taken_shells.to_vec();
    expected.sort();
    assert_eq!(named, expected);
    let mut processes = held.processes;
    processes.sort();
    let mut hosts = user.hosts();
    hosts.sort();
    assert_eq!(processes, hosts);
}

/// What the window would hand over now.
fn line_of(app: &Fixture, cx: &mut TestAppContext) -> StateLine {
    let kept = cx.update(|cx| (WINDOW_STATE.save)(&keeps(), app.app.read(cx).parts(), cx)).expect("a line");
    StateLine::decode(&kept.text).expect("a line")
}

/// Each session's number, shell and name, in no order: two tabs of one name may come back in each other's place.
fn sessions(line: &StateLine) -> Vec<(u32, u32, String)> {
    let mut sessions: Vec<_> = line.sessions.iter().map(|of| (of.id, of.shell_pid, of.label.clone())).collect();
    sessions.sort();
    sessions
}

/// A window that is given `line` and then opens the old window's folder, whose layout it brings back.
fn given(old: &Old, line: &StateLine, cx: &mut TestAppContext) -> (Fixture, Task<()>) {
    given_alive(old, &line.encode(), &[old.host], cx)
}

fn given_alive(old: &Old, line: &str, alive: &[u32], cx: &mut TestAppContext) -> (Fixture, Task<()>) {
    let new = window_only(cx, None);
    let take = adopt(&new, adopted(line, alive, Duration::from_secs(20)), cx);
    open_folder(&new, &old.folder, cx);
    (new, take)
}

fn shell_of_tab(app: &Fixture, folder: &Path, name: &str, cx: &mut TestAppContext) -> u32 {
    written(app, folder, "echo $$", name, cx).trim().parse().unwrap()
}

// Breaks (bug): the kept tabs start new shells beside the living ones; an empty screen; keys lost, or held until the
// shell writes something; a host that outlives the last of its terminals.
#[gpui_kit::test]
fn the_kept_tabs_of_the_new_window_attach_to_their_shells(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let old = old_window(&user, cx);
    old.app.click("new-terminal", cx);
    let shell = shell_of_tab(&old.app, &old.folder, "before", cx);
    old.app.run("echo marker", cx);
    old.app.wait_for_line("marker", cx);
    old.app.select_tab("sh 1", cx);
    old.app.run("sleep 1000", cx);
    old.app.select_tab("sh 2", cx);
    let line = line_of(&old.app, cx);

    let stopped = Stopped::pid(old.host);
    let (new, take) = given(&old, &line, cx);
    new.wait_until("the kept tabs", cx, |new, cx| new.tabs(cx) == ["sh 1", "sh 2"]);
    assert_eq!(starting(&new, cx), 2);
    press(&new, "terminal-waiting", cx);
    new.run("echo $$ > typed", cx);
    drop(stopped);
    finish(&new, take, cx);

    assert_eq!(starting(&new, cx), 0, "the adopt ended before the tabs had their shells");
    new.wait_for_line("marker", cx);
    let typed = old.folder.join("typed");
    new.wait_until("what was typed", cx, |_, _| {
        std::fs::read_to_string(&typed).is_ok_and(|typed| typed == format!("{shell}\n"))
    });
    assert_eq!(sessions(&line_of(&new, cx)), sessions(&line));
    assert_eq!(user.hosts(), [old.host]);
    old.app.wait_until("the shells to be taken", cx, taken);

    new.close_tab("sh 2", cx);
    // The host is asked what runs there first: till then keys go to that tab.
    new.wait_until("the tab to close", cx, |new, cx| new.tabs(cx) == ["sh 1"]);
    // Its sleep would make the close ask.
    new.keys("ctrl-c", cx);
    shell_of_tab(&new, &old.folder, "idle", cx);
    new.close_tab("sh 1", cx);
    new.wait_until("the host to go", cx, |_, cx| {
        advance(cx, 100);
        user.hosts().is_empty()
    });
}

// Breaks (bug): one name used twice gives one shell to two tabs, or a third tab; a renamed tab gets a new shell.
#[gpui_kit::test]
fn tabs_of_one_name_and_a_renamed_one_each_get_their_own_shell_back(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let old = old_window(&user, cx);
    old.app.click("new-terminal", cx);
    old.app.run("sleep 1000", cx);
    old.app.select_tab("sh 1", cx);
    old.app.run("sleep 1000", cx);
    old.app.click("new-terminal", cx);
    rename_tab("sh 1", "build", &old.app, cx);
    rename_tab("sh 2", "build", &old.app, cx);
    rename_tab("sh 3", "notes", &old.app, cx);
    let line = line_of(&old.app, cx);

    let (new, take) = tabs::given_before_the_answer(&old, &line, cx);
    finish(&new, take, cx);
    new.wait_for_shells(cx);
    assert_eq!(new.tabs(cx), ["build", "build", "notes"]);
    assert_eq!(sessions(&line_of(&new, cx)), sessions(&line));
    assert_eq!(user.hosts(), [old.host]);
}

// Breaks (bug): a Claude Code session without its name after a restart, or with one that was over.
#[gpui_kit::test]
fn an_attached_tab_has_the_session_name_its_program_had_set_and_not_a_reset_one(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let old = old_window(&user, cx);
    let title = "printf '\\033]0;\u{2733} release work\\007'\n";
    std::fs::write(old.folder.join("named.sh"), title).unwrap();
    std::fs::write(old.folder.join("reset.sh"), format!("{title}printf '\\033]0;\\007'\necho over\n")).unwrap();
    old.app.run("sh named.sh", cx);
    old.app.click("new-terminal", cx);
    old.app.run("sh reset.sh", cx);
    old.app.wait_for_line("over", cx);
    old.app.wait_until("the names", cx, |app, cx| app.tabs(cx) == ["release work", "sh 2"]);
    let line = line_of(&old.app, cx);

    let (new, take) = tabs::given_before_the_answer(&old, &line, cx);
    finish(&new, take, cx);
    new.wait_for_shells(cx);
    new.wait_for_line("over", cx);
    new.wait_until("the names", cx, |new, cx| new.tabs(cx) == ["release work", "sh 2"]);
}

// Breaks (bug): a window that never asks its questions again because the old host hangs; a take given up with it.
#[gpui_kit::test]
fn the_adopt_ends_at_give_up_and_the_take_goes_on(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let old = old_window(&user, cx);
    let new = window_only(cx, None);
    let stopped = Stopped::pid(old.host);
    let mut given = adopted(&old.line, &[old.host], Duration::from_secs(20));
    given.give_up = Instant::now() + Duration::from_millis(100);

    let take = adopt(&new, given, cx);
    finish(&new, take, cx);
    assert!(!taken(&old.app, cx));
    drop(stopped);
    old.app.wait_until("the shells to be taken", cx, taken);
}

/// Two tabs `sh 1` and `sh 2`, and the line of their window.
fn two_tabs(user: &User, cx: &mut TestAppContext) -> (Old, StateLine) {
    let old = old_window(user, cx);
    old.app.click("new-terminal", cx);
    old.app.wait_for_shells(cx);
    let line = line_of(&old.app, cx);
    (old, line)
}

fn assert_both_tabs_lost(new: &Fixture, cx: &mut TestAppContext) {
    new.wait_until("the kept tabs", cx, |new, cx| new.tabs(cx) == ["sh 1", "sh 2"]);
    new.wait_for_shells(cx);
    for tab in ["sh 1", "sh 2"] {
        new.select_tab(tab, cx);
        assert_eq!(new.not_started(cx), Some(lost(tab)));
    }
    assert_eq!(new.toasts(cx), []);
}

// Breaks (bug): new shells under the names of terminals that are gone, told nothing; a connection to, or a host
// started for, a process that is not the recorded one.
#[gpui_kit::test]
fn the_kept_tabs_of_a_host_that_is_gone_say_so_and_no_host_is_started(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);

    // A state without its `process` line, and one whose pid is another process now.
    for alive in [&[][..], &[1]] {
        let (new, take) = given_alive(&old, &line.encode(), alive, cx);
        finish(&new, take, cx);
        assert_both_tabs_lost(&new, cx);
        assert_eq!(user.hosts(), [old.host]);
        assert!(!taken(&old.app, cx), "{alive:?}");
    }

    signal("-KILL", old.host);
    old.app.wait_until("the host to end", cx, |_, _| user.hosts().is_empty());
    let (new, take) = given(&old, &line, cx);
    finish(&new, take, cx);
    assert_both_tabs_lost(&new, cx);
    assert_eq!(user.hosts(), [] as [u32; 0]);
    new.click("restart-terminal", cx);
    new.wait_for_shell_view(cx);
    assert_eq!(user.hosts().len(), 1, "Restart Terminal starts a host");
}

// Breaks (bug): a tab that "did not start" for a host that ended between the take and the attach.
#[gpui_kit::test]
fn a_host_lost_after_the_take_leaves_the_kept_tabs_saying_so(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let new = window_only(cx, None);
    let take = adopt(&new, adopted(&line.encode(), &[old.host], Duration::from_secs(20)), cx);
    finish(&new, take, cx);
    old.app.wait_until("the shells to be taken", cx, taken);
    signal("-KILL", old.host);
    // Not till its socket is gone: on a slow machine the link gives up removing it.
    wait_until_gone(old.host, Duration::from_secs(5));

    open_folder(&new, &old.folder, cx);
    assert_both_tabs_lost(&new, cx);
    assert_eq!(user.hosts(), [] as [u32; 0]);
}

// Breaks (bug): a restart that leaves the kept tabs without a shell, or tells of it, when nothing can be taken.
#[gpui_kit::test]
fn the_kept_tabs_get_new_shells_and_no_message_for_a_line_that_is_no_state_here(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let other_protocol = StateLine { protocol: PROTOCOL + 1, ..line.clone() }.encode();
    let outside = StateLine { socket: format!("../{}", line.socket), ..line.clone() }.encode();

    // A file of its own for each round: `written` takes one that is there for the shell's answer.
    for (round, refused) in [("first", other_protocol.as_str()), ("second", &outside), ("third", "1 words")] {
        let (new, take) = given_alive(&old, refused, &[old.host], cx);
        finish(&new, take, cx);
        new.wait_until("the kept tabs", cx, |new, cx| new.tabs(cx) == ["sh 1", "sh 2"]);
        new.select_tab("sh 2", cx);
        assert_ne!(host_of_shell(&new, &old.folder, round, cx), old.host, "{refused}");
        assert_eq!(new.toasts(cx), [], "{refused}");
        assert!(!taken(&old.app, cx), "{refused}");
    }
}

// Breaks (bug): a crash of the new window costs the old one its shells, or the next restart.
#[gpui_kit::test]
fn a_window_gone_before_its_take_leaves_the_shells_to_the_old_one_and_the_next_one(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let new = window_only(cx, None);
    let stopped = Stopped::pid(old.host);
    let take = adopt(&new, adopted(&line.encode(), &[old.host], Duration::from_millis(500)), cx);
    finish(&new, take, cx);
    // Past `until`, so that the dropped window writes no `Take` when the host goes on.
    std::thread::sleep(Duration::from_millis(100));
    drop(new);
    drop(stopped);
    cx.update(|cx| old.app.app.update(cx, |window, cx| (WINDOW_STATE.over)(window.parts(), Over::Ended, cx)));
    assert!(!taken(&old.app, cx));
    shell_of_tab(&old.app, &old.folder, "still", cx);
    assert_eq!(sessions(&line_of(&old.app, cx)), sessions(&line));

    let (next, take) = tabs::given_before_the_answer(&old, &line, cx);
    finish(&next, take, cx);
    old.app.wait_until("the shells to be taken", cx, taken);
}
