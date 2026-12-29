//! Terminal checks at the launch whether it can run.

use std::ffi::OsStr;
use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::{AtomicUsize, Ordering};

use ::frame::registry::{ExecutableLaunchFacts, Launch};
use ::terminal::ShellPath;
use ::terminal::host::HELPER_NAME;
use contract::{CannotRun, Component, LaunchFacts, RuntimeFault, RuntimeProblem, Start};
use terminal_component::test_support::launch_check;

use super::*;
use crate::frame::process_init::window_only;

const INSTALL: &str = "Terminal is off in this window. Install simple-ide again, then restart it.";

thread_local! {
    static STARTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn counted_start(start: &mut Start) {
    STARTS.with(|starts| starts.set(starts.get() + 1));
    (terminal_component::COMPONENT.start)(start);
}

const WATCHED: Component = Component { start: counted_start, ..terminal_component::COMPONENT };
const PARTS: &[Component] = &[file_tree_component::COMPONENT, WATCHED];

/// A user's folders: `helpers/` for the terminals' host, the rest for HOME and the runtime folder.
struct User {
    _guard: tempfile::TempDir,
    root: PathBuf,
}

impl User {
    fn new() -> Self {
        // Short, so that a socket's path below it fits.
        let guard = tempfile::Builder::new().tempdir_in("/tmp").unwrap();
        let root = guard.path().to_path_buf();
        std::fs::create_dir(root.join("helpers")).unwrap();
        Self { _guard: guard, root }
    }

    /// A helper that leaves a mark if it is ever started.
    fn helper(&self, mode: u32) {
        let path = self.root.join("helpers").join(HELPER_NAME);
        std::fs::write(&path, format!("#!/bin/sh\ntouch '{}'\n", self.root.join("ran").display())).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    fn facts(&self, runtime: &Path) -> ExecutableLaunchFacts {
        let variables = [
            ("HOME", self.root.as_os_str()),
            ("XDG_RUNTIME_DIR", runtime.as_os_str()),
            ("SHELL", OsStr::new("/nonexistent/no-shell")),
        ];
        ExecutableLaunchFacts::injected(&self.root.join("helpers"), &variables)
    }
}

fn window_of(facts: ExecutableLaunchFacts, user: &User, cx: &mut TestAppContext) -> Fixture {
    cx.executor().allow_parking();
    let folder = user.root.join("project");
    std::fs::create_dir(&folder).unwrap();
    let launch = Launch::prepare(PARTS, &Choices::all_on(), Arc::new(facts)).unwrap();
    cx.update(|cx| {
        ::frame::test_support::init_prepared(cx, None, &launch);
        terminal_component::test_support::use_shell(cx, "/bin/sh");
        terminal_component::test_support::use_env(cx, &crate::temp_home::temp_home_env(&user.root));
    });
    window_only(cx, Some(&folder))
}

fn off_with(facts: ExecutableLaunchFacts, user: &User, lines: [&str; 2], cx: &mut TestAppContext) {
    let app = window_of(facts, user, cx);
    assert_eq!(STARTS.with(|starts| starts.get()), 0, "Terminal is not started");
    assert!(!app.shows("kind-terminal", cx), "no Terminal icon");
    assert_eq!(app.notices(cx), [lines[0]]);
    assert_eq!(cx.update(|cx| app.app.read(cx).notice_details()), [lines[1]]);
}

// Breaks (bug): an icon that opens nothing, when the package lacks the host.
#[gpui_kit::test]
fn a_missing_helper_turns_terminal_off(cx: &mut TestAppContext) {
    let user = User::new();
    let lines = ["Terminal cannot run: the terminal host is missing.", INSTALL];
    off_with(user.facts(&user.root), &user, lines, cx);
}

#[gpui_kit::test]
fn a_helper_that_is_not_executable_turns_terminal_off(cx: &mut TestAppContext) {
    let user = User::new();
    user.helper(0o644);
    let lines = ["Terminal cannot run: the terminal host cannot be started.", INSTALL];
    off_with(user.facts(&user.root), &user, lines, cx);
}

#[gpui_kit::test]
fn a_folder_in_the_helpers_place_turns_terminal_off(cx: &mut TestAppContext) {
    let user = User::new();
    std::fs::create_dir(user.root.join("helpers").join(HELPER_NAME)).unwrap();
    let lines = ["Terminal cannot run: the terminal host cannot be started.", INSTALL];
    off_with(user.facts(&user.root), &user, lines, cx);
}

// Breaks (bug): an icon that opens nothing, or a fix shown for a fault it does not fix.
#[gpui_kit::test]
fn a_file_as_the_runtime_folder_turns_terminal_off(cx: &mut TestAppContext) {
    let user = User::new();
    user.helper(0o755);
    std::fs::write(user.root.join("simple-ide"), "").unwrap();
    let lines = [
        "Terminal cannot run: ~/simple-ide is not a folder.",
        "Terminal is off in this window. Delete or rename ~/simple-ide, then restart simple-ide.",
    ];
    off_with(user.facts(&user.root), &user, lines, cx);
}

#[gpui_kit::test]
fn a_runtime_folder_the_system_refuses_turns_terminal_off(cx: &mut TestAppContext) {
    let user = User::new();
    user.helper(0o755);
    let closed = user.root.join("closed");
    std::fs::create_dir(&closed).unwrap();
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o500)).unwrap();
    if std::fs::create_dir(closed.join("probe")).is_ok() {
        eprintln!("SKIPPED: the user ignores file modes (root)");
        return;
    }
    let lines = [
        "Terminal cannot run: cannot use ~/closed/simple-ide (permission denied).",
        "Terminal is off in this window. Check that you can write to ~/closed/simple-ide, then restart simple-ide.",
    ];
    off_with(user.facts(&closed), &user, lines, cx);
}

#[gpui_kit::test]
fn a_runtime_path_too_long_for_a_socket_turns_terminal_off(cx: &mut TestAppContext) {
    let user = User::new();
    user.helper(0o755);
    let mut long = String::from("r");
    while ::terminal::host::socket_fits(&user.root.join(&long).join("simple-ide")) {
        long.push('r');
    }
    std::fs::create_dir(user.root.join(&long)).unwrap();
    let first = format!("Terminal cannot run: the path ~/{long}/simple-ide is too long.");
    let second = "Terminal is off in this window. Set XDG_RUNTIME_DIR to a folder with a shorter path, then restart \
                  simple-ide.";
    off_with(user.facts(&user.root.join(&long)), &user, [&first, second], cx);
}

#[gpui_kit::test]
fn facts_with_no_variables_turn_terminal_off(cx: &mut TestAppContext) {
    let user = User::new();
    user.helper(0o755);
    let lines = [
        "Terminal cannot run: the home folder is unknown.",
        "Terminal is off in this window. Set the HOME variable to your home folder, then restart simple-ide.",
    ];
    off_with(ExecutableLaunchFacts::injected(&user.root.join("helpers"), &[]), &user, lines, cx);
}

#[gpui_kit::test]
fn terminal_starts_with_a_helper_and_a_runtime_folder(cx: &mut TestAppContext) {
    let user = User::new();
    // The window opens a terminal, so this one has to be a host.
    let host = env!("CARGO_BIN_EXE_simple-ide-terminal-host");
    std::os::unix::fs::symlink(host, user.root.join("helpers").join(HELPER_NAME)).unwrap();
    let app = window_of(user.facts(&user.root), &user, cx);
    assert_eq!(STARTS.with(|starts| starts.get()), 2, "at the process setup and in the window");
    assert!(app.shows("kind-terminal", cx));
    assert_eq!(app.notices(cx), Vec::<String>::new());
}

fn lines_of(answer: Result<(), CannotRun>) -> [String; 2] {
    let failure = answer.expect_err("Terminal cannot run");
    assert!(!failure.not_on_this_system, "a broken install is not called 'not built'");
    let notice = workbench::Notice::cannot_run_component("Terminal", &failure.reason, &failure.fix);
    [notice.title, notice.detail]
}

/// Counts the reads of the helper and of the runtime folder.
#[derive(Default)]
struct Reads(AtomicUsize);

impl LaunchFacts for Reads {
    fn helper(&self, _: &str) -> PathBuf {
        self.0.fetch_add(1, Ordering::Relaxed);
        PathBuf::new()
    }

    fn runtime(&self) -> Result<PathBuf, RuntimeProblem> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Err(RuntimeProblem::NoPlace)
    }
}

// Breaks (bug): macOS loses its terminals for want of a host it does not use.
#[test]
fn a_system_with_direct_shells_needs_no_host() {
    let facts = Reads::default();
    assert_eq!(launch_check(ShellPath::Direct, &facts), Ok(()));
    assert_eq!(facts.0.load(Ordering::Relaxed), 0);
}

// Breaks (bug): a failed terminal at every folder on Windows.
#[test]
fn a_system_without_shells_says_so() {
    let failure = launch_check(ShellPath::None, &Reads::default()).expect_err("Terminal cannot run");
    assert!(failure.not_on_this_system);
    let notice = workbench::Notice::cannot_run_component("Terminal", &failure.reason, &failure.fix);
    let lines = [notice.title, notice.detail];
    assert_eq!(
        lines,
        [
            "Terminal cannot run: terminals do not work on this system yet.",
            "Terminal is off in this window. Everything else works as usual.",
        ]
    );
}

/// A runtime folder that another user made first, which a test cannot make for real.
struct OthersFolder;

impl LaunchFacts for OthersFolder {
    fn helper(&self, name: &str) -> PathBuf {
        crate::frame::test_facts(&[]).helper(name)
    }

    fn var(&self, name: &str) -> Option<std::ffi::OsString> {
        (name == "HOME").then(|| "/home/ann".into())
    }

    fn runtime(&self) -> Result<PathBuf, RuntimeProblem> {
        Err(RuntimeProblem::Unusable { folder: "/home/ann/run/simple-ide".into(), fault: RuntimeFault::AnotherUsers })
    }
}

// Breaks (bug): an icon that opens nothing when the folder is not the user's.
#[test]
fn another_users_runtime_folder_turns_terminal_off() {
    let lines = lines_of(launch_check(ShellPath::Host, &OthersFolder));
    assert_eq!(
        lines,
        [
            "Terminal cannot run: ~/run/simple-ide belongs to another user.",
            "Terminal is off in this window. Delete or rename ~/run/simple-ide, then restart simple-ide.",
        ]
    );
}

fn below(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(below(&path));
        }
        found.push(path);
    }
    found.sort();
    found
}

// Breaks (bug): a slower first frame, or a launch that leaves files behind.
#[test]
fn the_check_writes_nothing_but_the_runtime_folder() {
    let user = User::new();
    user.helper(0o755);
    let mut expected = below(&user.root);
    assert_eq!(launch_check(ShellPath::Host, &user.facts(&user.root)), Ok(()));
    expected.push(user.root.join("simple-ide"));
    expected.sort();
    assert_eq!(below(&user.root), expected, "the helper's mark would be here had it run");
}
