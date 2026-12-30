//! Terminal checks at the launch whether it can run.

use std::ffi::OsStr;
use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::{AtomicUsize, Ordering};

use ::frame::registry::{ExecutableLaunchFacts, Launch};
use ::terminal::host::{FolderFault, HELPER_NAME, WindowRights};
use contract::{CannotRun, Component, LaunchFacts, RuntimeFault, RuntimeProblem, Start};
use terminal_component::test_support::launch_check;

use super::*;
use crate::frame::process_init::window_only;

use super::hosted::parent_of_shell;

thread_local! {
    static STARTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn counted_start(start: &mut Start) {
    STARTS.with(|starts| starts.set(starts.get() + 1));
    (terminal_component::COMPONENT.start)(start);
}

const WATCHED: Component = Component { start: counted_start, ..terminal_component::COMPONENT };
const PARTS: &[Component] = &[file_tree_component::COMPONENT, WATCHED, terminal_host_component::COMPONENT];

thread_local! {
    static HOST_CHECKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn counted_host_check(facts: &dyn LaunchFacts) -> Result<(), CannotRun> {
    HOST_CHECKS.with(|checks| checks.set(checks.get() + 1));
    terminal_host_component::COMPONENT.can_run.map_or(Ok(()), |check| check(facts))
}

const COUNTED_HOST: Component = Component { can_run: Some(counted_host_check), ..terminal_host_component::COMPONENT };
const BROKEN_TERMINAL: Component = Component {
    can_run: Some(|_| Err(CannotRun { reason: "broken".into(), fix: "Fix it.".into(), not_on_this_system: false, said_at_start: true })),
    ..terminal_component::COMPONENT
};
/// Its id sorts before Terminal's, which it needs.
const EARLY_HOST: Component = Component { id: "a-host", ..COUNTED_HOST };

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
    window_choosing(facts, user, &Choices::all_on(), cx)
}

fn window_choosing(facts: ExecutableLaunchFacts, user: &User, choices: &Choices, cx: &mut TestAppContext) -> Fixture {
    cx.executor().allow_parking();
    let folder = user.root.join("project");
    std::fs::create_dir(&folder).unwrap();
    let launch = Launch::prepare(PARTS, choices, Arc::new(facts)).unwrap();
    cx.update(|cx| {
        ::frame::test_support::init_prepared(cx, None, &launch);
        terminal_component::test_support::use_shell(cx, "/bin/sh");
        terminal_component::test_support::use_env(cx, &crate::temp_home::temp_home_env(&user.root));
    });
    window_only(cx, Some(&folder))
}

/// Terminal runs; the part for its host is off and says why.
fn host_off_with(facts: ExecutableLaunchFacts, user: &User, title: &str, cx: &mut TestAppContext) -> Fixture {
    let app = window_of(facts, user, cx);
    assert_eq!(STARTS.with(|starts| starts.get()), 2, "at the process setup and in the window");
    assert!(app.shows("kind-terminal", cx));
    assert_eq!(app.notices(cx), [title]);
    assert!(!(terminal_component::test_support::WINDOW_STATE.takes)(&app.ports(cx).contributions));
    app
}

// Breaks (bug): a user who switched Terminal off is told at every launch that its host cannot run.
#[gpui_kit::test]
fn with_terminal_switched_off_its_host_is_not_asked_and_nothing_is_said(cx: &mut TestAppContext) {
    let facts = Arc::new(Reads::default());
    let off = Choices::off(&["terminal"]);
    Launch::prepare(&[terminal_component::COMPONENT, COUNTED_HOST], &off, facts.clone()).unwrap();
    assert_eq!(HOST_CHECKS.with(|checks| checks.get()), 0);
    assert_eq!(facts.0.load(Ordering::Relaxed), 0, "the helper or the runtime folder was looked at");

    let user = User::new();
    let app = window_choosing(user.facts(&user.root), &user, &off, cx);
    assert_eq!(app.notices(cx), Vec::<String>::new());
}

// Breaks (bug): two notices for one cause; a part asked before the part it needs.
#[test]
fn a_part_that_needs_a_terminal_which_cannot_run_is_not_asked() {
    let parts = [BROKEN_TERMINAL, COUNTED_HOST, EARLY_HOST];
    Launch::prepare(&parts, &Choices::all_on(), Arc::new(Reads::default())).unwrap();
    assert_eq!(HOST_CHECKS.with(|checks| checks.get()), 0);
}

// Breaks (bug): an icon that opens nothing, when the package lacks the host.
#[gpui_kit::test]
fn a_missing_helper_turns_the_host_off(cx: &mut TestAppContext) {
    let user = User::new();
    let title = "Background terminals cannot run: the terminal host is missing.";
    let app = host_off_with(user.facts(&user.root), &user, title, cx);
    assert_eq!(parent_of_shell(&app, &user.root.join("project"), "parent", cx), std::process::id());
}

#[gpui_kit::test]
fn a_helper_that_is_not_executable_turns_the_host_off(cx: &mut TestAppContext) {
    let user = User::new();
    user.helper(0o644);
    host_off_with(user.facts(&user.root), &user, "Background terminals cannot run: the terminal host cannot be started.", cx);
}

#[gpui_kit::test]
fn a_folder_in_the_helpers_place_turns_the_host_off(cx: &mut TestAppContext) {
    let user = User::new();
    std::fs::create_dir(user.root.join("helpers").join(HELPER_NAME)).unwrap();
    host_off_with(user.facts(&user.root), &user, "Background terminals cannot run: the terminal host cannot be started.", cx);
}

// Breaks (bug): an icon that opens nothing, or a fix shown for a fault it does not fix.
#[gpui_kit::test]
fn a_file_as_the_runtime_folder_turns_the_host_off(cx: &mut TestAppContext) {
    let user = User::new();
    user.helper(0o755);
    std::fs::write(user.root.join("simple-ide"), "").unwrap();
    let title = "Background terminals cannot run: ~/simple-ide is not a folder.";
    host_off_with(user.facts(&user.root), &user, title, cx);
}

#[gpui_kit::test]
fn a_runtime_folder_the_system_refuses_turns_the_host_off(cx: &mut TestAppContext) {
    let user = User::new();
    user.helper(0o755);
    let closed = user.root.join("closed");
    std::fs::create_dir(&closed).unwrap();
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o500)).unwrap();
    if std::fs::create_dir(closed.join("probe")).is_ok() {
        eprintln!("SKIPPED: the user ignores file modes (root)");
        return;
    }
    let title = "Background terminals cannot run: cannot use ~/closed/simple-ide (permission denied).";
    host_off_with(user.facts(&closed), &user, title, cx);
}

#[gpui_kit::test]
fn a_runtime_path_too_long_for_a_socket_turns_the_host_off(cx: &mut TestAppContext) {
    let user = User::new();
    user.helper(0o755);
    let mut long = String::from("r");
    while ::terminal::host::socket_fits(&user.root.join(&long).join("simple-ide")) {
        long.push('r');
    }
    std::fs::create_dir(user.root.join(&long)).unwrap();
    let title = format!("Background terminals cannot run: the path ~/{long}/simple-ide is too long.");
    host_off_with(user.facts(&user.root.join(&long)), &user, &title, cx);
}

#[gpui_kit::test]
fn facts_with_no_variables_turn_the_host_off(cx: &mut TestAppContext) {
    let user = User::new();
    user.helper(0o755);
    let title = "Background terminals cannot run: the home folder is unknown.";
    host_off_with(ExecutableLaunchFacts::injected(&user.root.join("helpers"), &[]), &user, title, cx);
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
    let failure = answer.expect_err("the host cannot run");
    assert!(!failure.not_on_this_system, "a broken install is not called 'not built'");
    let notice = workbench::Notice::cannot_run_component("Background terminals", &failure.reason, &failure.fix);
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

// Breaks (bug): Terminal goes off for want of a host it can do without.
#[test]
fn a_system_that_starts_shells_needs_no_host() {
    assert_eq!(launch_check(true), Ok(()));
}

// Breaks (bug): a failed terminal at every folder on a system that starts no shell.
#[test]
fn a_system_without_shells_says_so() {
    let failure = launch_check(false).expect_err("Terminal cannot run");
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

fn host_check(facts: &dyn LaunchFacts) -> Result<(), CannotRun> {
    (terminal_host_component::COMPONENT.can_run.expect("the host has a check"))(facts)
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
fn another_users_runtime_folder_turns_the_host_off() {
    let lines = lines_of(host_check(&OthersFolder));
    assert_eq!(
        lines,
        [
            "Background terminals cannot run: ~/run/simple-ide belongs to another user.",
            "The terminals work, but a restart or an update ends them. Delete or rename ~/run/simple-ide, then restart \
             simple-ide.",
        ]
    );
}

// Breaks (bug): an elevated window makes a folder, or offers a host that a program without the rights could command.
#[test]
fn a_window_without_sure_ordinary_rights_has_no_host_and_asks_for_nothing() {
    let cases = [
        (
            WindowRights::StartedAsAdministrator,
            "Background terminals cannot run: simple-ide runs as administrator.",
            "The terminals work, but a restart or an update ends them. To keep them, close simple-ide and open it without \
             administrator rights.",
        ),
        (
            WindowRights::CannotTell,
            "Background terminals cannot run: Windows did not say whether simple-ide runs as administrator.",
            "The terminals work, but a restart or an update ends them. Close simple-ide and open it again.",
        ),
    ];
    for (rights, first, second) in cases {
        let reads = Reads::default();
        let answer = terminal_host_component::check_on_a_host_system(rights, |_| None, &reads);
        assert!(answer.as_ref().is_err_and(|cannot| !cannot.said_at_start), "no notice: {rights:?}");
        assert_eq!(lines_of(answer), [first, second], "{rights:?}");
        assert_eq!(reads.0.load(Ordering::Relaxed), 0, "{rights:?}");
    }
}

// Breaks (bug): a window that is always an administrator's is told no, or gets a host in a folder nobody looked at.
#[test]
fn a_window_that_is_always_an_administrators_is_judged_by_its_folder() {
    let lines = lines_of(terminal_host_component::check_on_a_host_system(
        WindowRights::AlwaysAdministrator,
        |_| Some(FolderFault::OpenToOthers),
        &OthersFolder,
    ));
    assert_eq!(lines[0], "Background terminals cannot run: other users of this computer can open ~/run/simple-ide.");
}

// Breaks (bug): a folder that the host would refuse to listen in passes the launch, or is given another fault's words.
#[test]
fn a_folder_the_host_would_refuse_turns_it_off_with_its_reason() {
    let check = |fault: FolderFault, facts: &dyn LaunchFacts| {
        let fault = move |_: &Path| Some(fault.clone());
        lines_of(terminal_host_component::check_on_a_host_system(WindowRights::Ordinary, fault, facts))
    };
    let delete = "The terminals work, but a restart or an update ends them. Delete or rename ~/run/simple-ide, then \
                  restart simple-ide.";
    let rows = [
        (FolderFault::Link, "~/run/simple-ide is a link to another place"),
        (FolderFault::OpenToOthers, "other users of this computer can open ~/run/simple-ide"),
        (FolderFault::AnotherUsers, "~/run/simple-ide belongs to another user"),
    ];
    for (fault, reason) in rows {
        // The maker's own answer for this folder gives way to the closer one.
        let title = format!("Background terminals cannot run: {reason}.");
        assert_eq!(check(fault.clone(), &OthersFolder), [title.as_str(), delete], "{fault:?}");
    }

    let user = User::new();
    user.helper(0o755);
    let [title, _] = check(FolderFault::OpenToOthers, &user.facts(&user.root));
    assert_eq!(title, "Background terminals cannot run: other users of this computer can open ~/simple-ide.");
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
    assert_eq!(host_check(&user.facts(&user.root)), Ok(()));
    expected.push(user.root.join("simple-ide"));
    expected.sort();
    assert_eq!(below(&user.root), expected, "the helper's mark would be here had it run");
}
