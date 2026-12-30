//! A deliberate end reaches every shell of the window, also in a host that keeps its shells without an owner. The
//! stand-in host is this test binary run again.

use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Stdio};

use ::terminal::host::{self, HostConfig};
use ::terminal::protocol::PROTOCOL;
use contract::{AddMode, Adopted, Component, Contributes, ItemKey, Keeps, NoRoom, Placement, PlacementHost, Point as _, Process, WorkItem};
use gpui_kit::component::IconName;
use gpui_kit::{App, Task};
use terminal_component::test_support::WINDOW_STATE;
use terminal_points::{HostCommand, HostProgram, HostStart, ShellHost};

use super::host_hangs::signal;
use super::hosted::User;
use super::starting::advance;
use super::*;
use crate::frame::process_init::window_only;

/// Set for the run of this binary that is a host.
const RUNTIME: &str = "SIMPLE_IDE_TEST_ORPHAN_HOST";
/// The time the host and its shells have to be gone after the window's close.
pub(super) const GONE: Duration = Duration::from_secs(5);

pub(super) const PARTS: &[Component] = &[file_tree_component::COMPONENT, terminal_component::COMPONENT, KEEPING];

const KEEPING: Component = Component {
    id: "keeping-host",
    name: "keeping-host",
    icon: IconName::FolderOpen,
    written_for: contract::VERSION,
    can_run: None,
    keeps: None,
    requires: &["terminal"],
    replaces: None,
    contributes: &[Contributes { point: ShellHost::ID, what: "Terminal: a test's host that keeps its shells" }],
    // Under the host part's id: a restart keeps terminals only for a host whose part the next build names.
    start: |start| start.contribute::<ShellHost>(HostProgram { component: "terminal-host", command: keeping_host }),
};

fn keeping_host(start: HostStart<'_>) -> std::io::Result<HostCommand> {
    // The Terminal passes `--runtime`, which the test binary refuses.
    let program = start.runtime.with_file_name("keeping-host.sh");
    let script = format!(
        "#!/bin/sh\nexec '{}' components::terminal::deliberate_end::a_child_host_of_these_tests --exact --test-threads=1\n",
        std::env::current_exe()?.display()
    );
    std::fs::write(&program, script)?;
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))?;
    let mut env = start.env.to_vec();
    env.push((RUNTIME.into(), start.runtime.display().to_string()));
    Ok(HostCommand { program, env })
}

// Not a test of its own: without the variable it does nothing.
#[test]
fn a_child_host_of_these_tests() {
    let Some(runtime) = std::env::var_os(RUNTIME) else { return };
    let mut config = HostConfig::new(PathBuf::from(runtime));
    // Past every wait of these tests, and short enough that nothing stays of a failed one.
    config.orphan = Some(Duration::from_secs(60));
    host::stop_on_signals(&config.stop, Some(Duration::from_secs(3))).unwrap();
    host::run(config).unwrap();
}

/// Kills what a failed test would leave behind.
struct NothingStays(Vec<u32>);

impl Drop for NothingStays {
    fn drop(&mut self) {
        for pid in &self.0 {
            // Gone already where the test passed.
            let _ = Command::new("kill").args(["-KILL", &pid.to_string()]).stderr(Stdio::null()).status();
        }
    }
}

pub(super) fn lives(pid: u32) -> bool {
    workbench::record::process_start(pid).is_ok()
}

pub(super) fn gone_within(pids: &[u32], within: Duration, cx: &mut TestAppContext) {
    let started = Instant::now();
    while pids.iter().any(|&pid| lives(pid)) {
        let left: Vec<_> = pids.iter().filter(|&&pid| lives(pid)).collect();
        assert!(started.elapsed() < within, "still there: {left:?} of {pids:?}");
        advance(cx, 100);
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A window with one shell in a host that keeps its shells, and a `sleep` in it.
pub(super) struct Kept {
    pub(super) app: Fixture,
    pub(super) host: u32,
    pub(super) sleep: u32,
    pub(super) user: User,
    pub(super) folder: PathBuf,
    _guard: tempfile::TempDir,
    _cleanup: NothingStays,
}

pub(super) fn kept(cx: &mut TestAppContext) -> Kept {
    let user = User::new();
    user.launch_parts(PARTS, Arc::new(user.facts()), &Choices::all_on(), cx);
    let (guard, folder) = dir();
    let app = window_only(cx, Some(&folder));
    // In front: a shell hangs up what its terminal runs, and `/bin/sh` none of its background jobs.
    app.run("echo $PPID > pids; sh -c 'echo $$ >> pids; exec sleep 1000'", cx);
    let read = || std::fs::read_to_string(folder.join("pids")).unwrap_or_default();
    app.wait_until("the sleep", cx, |_, _| read().lines().count() == 2 && read().ends_with('\n'));
    let pids: Vec<u32> = read().lines().map(|pid| pid.parse().unwrap()).collect();
    let [host, sleep] = pids[..] else { panic!("{pids:?}") };
    let _cleanup = NothingStays(pids);
    Kept { app, host, sleep, user, folder, _guard: guard, _cleanup }
}

/// Closes the window, which asks about the `sleep`.
fn close(app: &Fixture, cx: &mut TestAppContext) {
    app.system_close(cx);
    app.wait_window_question(cx);
    app.click("close-dialog-accept", cx);
    app.wait_closed(cx);
}

/// No room for any tab: every taken session stays without one.
struct NoRoomAtAll;

impl PlacementHost for NoRoomAtAll {
    fn add(&self, _: Box<dyn WorkItem>, _: AddMode, _: &mut App) -> Result<ItemKey, NoRoom> {
        Err(NoRoom)
    }

    fn show(&self, _: ItemKey, _: bool, _: &mut App) {}

    fn keep(&self, _: ItemKey, _: &mut App) {}

    fn close(&self, _: ItemKey, _: &mut App) {}

    fn exists(&self, _: ItemKey, _: &App) -> bool {
        false
    }
}

// Breaks (bug): a shell that no tab holds runs on after the window that took it closes.
#[gpui_kit::test]
fn a_window_close_ends_a_taken_shell_that_has_no_tab(cx: &mut TestAppContext) {
    let old = kept(cx);
    let keeps = ["terminal", "terminal-host"].map(|id| Keeps { component: id.into(), version: PROTOCOL });
    let line = cx.update(|cx| (WINDOW_STATE.save)(&keeps, old.app.app.read(cx).parts(), cx)).expect("a line");
    let new = window_only(cx, None);
    let start = workbench::record::process_start(old.host).unwrap();
    let until = Instant::now() + Duration::from_secs(10);
    let alive = vec![Process { pid: old.host, start }];
    let given = Adopted { text: line.text, alive, until, give_up: until + Duration::from_secs(60), writer_gone: false, writer: Process { pid: 0, start: 0 } };
    let ports = new.ports(cx);
    let placement = Placement::new(Rc::new(NoRoomAtAll));
    let taken: Task<()> =
        cx.update(|cx| new.app.update(cx, |window, cx| (WINDOW_STATE.adopt)(given, window.parts(), &ports, placement, cx)));
    taken.detach();
    new.wait_until("the take", cx, |_, cx| {
        advance(cx, 10);
        cx.update(|cx| (WINDOW_STATE.taken)(old.app.app.read(cx).parts(), cx))
    });
    // Closing one window of this process closes the parts of every one.
    new.system_close(cx);
    new.wait_closed(cx);
    gone_within(&[old.sleep, old.host], GONE, cx);
}

// Breaks (bug): a host that is stopped at the window's close stays for good, with everything in it.
#[gpui_kit::test]
fn a_window_close_ends_a_host_that_is_stopped(cx: &mut TestAppContext) {
    let kept = kept(cx);
    signal("-STOP", kept.host);
    close(&kept.app, cx);
    gone_within(&[kept.sleep, kept.host], GONE, cx);
}

/// Stops the host until one of the window's writes waits out its limit and the tab loses its shell.
pub(super) fn run_into_the_write_limit(kept: &Kept, cx: &mut TestAppContext) {
    signal("-STOP", kept.host);
    // More resizes than the socket holds.
    let started = Instant::now();
    let mut step = 0;
    while kept.app.not_started(cx).is_none() {
        assert!(started.elapsed() < Duration::from_secs(60), "no write ran into its limit");
        kept.app.resize(if step % 2 == 0 { 900. } else { 1100. }, 700., cx);
        step += 1;
    }
    signal("-CONT", kept.host);
    assert!(lives(kept.host) && lives(kept.sleep), "the host did not keep its shells");
}

// Breaks (bug): a host whose link ran into its write limit runs on, unseen, after the window that started it.
#[gpui_kit::test]
fn a_window_close_ends_a_host_whose_link_ran_into_its_write_limit(cx: &mut TestAppContext) {
    let kept = kept(cx);
    run_into_the_write_limit(&kept, cx);
    kept.app.system_close(cx);
    kept.app.wait_closed(cx);
    gone_within(&[kept.sleep, kept.host], GONE, cx);
}

/// The pid in the name of the only host socket in the user's runtime folder.
fn host_of_the_socket(user: &User) -> u32 {
    let entries = std::fs::read_dir(user.root.join("run/simple-ide")).unwrap();
    let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    let pids: Vec<u32> = names
        .filter_map(|name| name.strip_prefix("terminal-host-")?.split('-').next()?.parse().ok())
        .collect();
    let [host] = pids[..] else { panic!("one host: {pids:?}") };
    host
}

fn children_of(pid: u32) -> Vec<u32> {
    let found = Command::new("pgrep").args(["-P", &pid.to_string()]).output().unwrap();
    String::from_utf8(found.stdout).unwrap().lines().map(|pid| pid.parse().unwrap()).collect()
}

// Breaks (bug): a shell whose start panicked, and so was told no end, outlives the window that started it.
#[gpui_kit::test]
fn a_window_close_ends_a_shell_left_by_a_start_that_panicked(cx: &mut TestAppContext) {
    let user = User::new();
    user.launch_parts(PARTS, Arc::new(user.facts()), &Choices::all_on(), cx);
    cx.update(|cx| terminal_component::test_support::after_start(cx, || panic!("a test's panic")));
    let (_guard, folder) = dir();
    let app = window_only(cx, Some(&folder));
    app.wait_until("the start to fail", cx, |app, cx| app.not_started(cx).is_some());
    let host = host_of_the_socket(&user);
    let shells = children_of(host);
    let [shell] = shells[..] else { panic!("one shell: {shells:?}") };
    let _cleanup = NothingStays(vec![host, shell]);
    app.system_close(cx);
    app.wait_closed(cx);
    gone_within(&[shell, host], GONE, cx);
}
