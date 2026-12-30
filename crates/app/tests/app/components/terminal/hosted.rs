//! Every shell of a window runs in the window's one terminal host.

use std::sync::atomic::{AtomicUsize, Ordering};

use ::frame::registry::{ExecutableLaunchFacts, Launch};
use ::terminal::host::HELPER_NAME;
use contract::{Component, Contributes, LaunchFacts, Point as _, RuntimeProblem};
use gpui_kit::component::IconName;
use terminal_points::{HostProgram, HostStart, ShellHost};
use workbench::components_file;

use super::host_failures::{Broken, host_toast, no_tab_has_a_shell};
use super::starting::{Gate, advance, close_the_last_and_expect_no_shell, silent_shell};
use super::*;
use crate::frame::process_init::window_only;

const PARTS: &[Component] =
    &[file_tree_component::COMPONENT, terminal_component::COMPONENT, terminal_host_component::COMPONENT];

/// The product without Background terminals.
pub(super) const WITHOUT_HOST: &[Component] = &[file_tree_component::COMPONENT, terminal_component::COMPONENT];

/// A part that gives the point the real helper, started with a mark of its own.
const STAND_IN: Component = Component {
    id: "stand-in-host",
    name: "stand-in-host",
    icon: IconName::FolderOpen,
    written_for: contract::VERSION,
    can_run: None,
    keeps: None,
    requires: &["terminal"],
    replaces: None,
    contributes: &[Contributes { point: ShellHost::ID, what: "Terminal: a test's host" }],
    start: |start| start.contribute::<ShellHost>(HostProgram { component: "stand-in-host", start: marked_host }),
};

const MARK: (&str, &str) = ("SIMPLE_IDE_TEST_HOST", "stand-in");

fn marked_host(start: HostStart<'_>) -> std::io::Result<std::process::Child> {
    let mut env = start.env.to_vec();
    env.push((MARK.0.into(), MARK.1.into()));
    ::terminal::host::spawn(&start.launch.helper(HELPER_NAME), start.runtime, &env)
}

/// A user's folders. The runtime folder is this test's alone, so its host processes are told from other tests'.
pub(super) struct User {
    _guard: tempfile::TempDir,
    pub(super) root: PathBuf,
}

impl User {
    pub(super) fn new() -> Self {
        // Short, so that a socket's path below it fits.
        let guard = tempfile::Builder::new().tempdir_in("/tmp").unwrap();
        let root = guard.path().canonicalize().unwrap();
        Self { _guard: guard, root }
    }

    pub(super) fn facts(&self) -> ExecutableLaunchFacts {
        crate::frame::test_facts(&[("XDG_RUNTIME_DIR", self.root.join("run").as_os_str())]).at_home(&self.root)
    }

    pub(super) fn env(&self) -> Vec<(String, String)> {
        crate::temp_home::temp_home_env(&self.root)
    }

    pub(super) fn launch(&self, facts: Arc<dyn LaunchFacts>, choices: &Choices, cx: &mut TestAppContext) {
        self.launch_parts(PARTS, facts, choices, cx);
    }

    pub(super) fn launch_parts(
        &self,
        parts: &'static [Component],
        facts: Arc<dyn LaunchFacts>,
        choices: &Choices,
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();
        let launch = Launch::prepare(parts, choices, facts).unwrap();
        cx.update(|cx| {
            ::frame::test_support::init_prepared(cx, None, &launch);
            terminal_component::test_support::use_shell(cx, "/bin/sh");
            terminal_component::test_support::use_env(cx, &self.env());
        });
    }

    /// A launch that reads `file` as the user's components file.
    pub(super) fn launch_from_file(&self, file: &str, cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let facts = self.facts();
        std::fs::write(components_file::path(&facts.app_home().unwrap()), file).unwrap();
        let launch = Launch::from_file(PARTS, Arc::new(facts)).unwrap();
        cx.update(|cx| {
            ::frame::test_support::init_prepared(cx, None, &launch);
            terminal_component::test_support::use_shell(cx, "/bin/sh");
            terminal_component::test_support::use_env(cx, &self.env());
        });
    }

    pub(super) fn init(&self, cx: &mut TestAppContext) {
        self.launch(Arc::new(self.facts()), &Choices::all_on(), cx);
    }

    pub(super) fn hosts(&self) -> Vec<u32> {
        let folder = self.root.join("run").join("simple-ide");
        let mut hosts = processes_given("--runtime", folder.as_os_str());
        hosts.sort_unstable();
        hosts
    }

    pub(super) fn sockets(&self) -> usize {
        let Ok(entries) = std::fs::read_dir(self.root.join("run").join("simple-ide")) else { return 0 };
        let names = entries.map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned());
        names.filter(|name| name.starts_with("terminal-host-")).count()
    }
}

/// The file `name` of `folder` once the shell of the window's active tab has written it by `command`.
pub(super) fn written(app: &Fixture, folder: &Path, command: &str, name: &str, cx: &mut TestAppContext) -> String {
    let file = folder.join(name);
    app.run(&format!("{command} > {name} && echo ok > {name}ok"), cx);
    let done = folder.join(format!("{name}ok"));
    app.wait_until(name, cx, |_, _| std::fs::read_to_string(&done).is_ok_and(|ok| ok == "ok\n"));
    std::fs::read_to_string(file).unwrap()
}

pub(super) fn parent_of_shell(app: &Fixture, folder: &Path, name: &str, cx: &mut TestAppContext) -> u32 {
    written(app, folder, "echo $PPID", name, cx).trim().parse().unwrap()
}

pub(super) fn releasing(app: &Fixture, cx: &mut TestAppContext) -> bool {
    cx.update(|cx| terminal_component::test_support::releasing(app.app.read(cx).parts()))
}

/// Lets the window's timer run until no host, no socket and no timer is left.
fn wait_for_no_host(user: &User, app: &Fixture, cx: &mut TestAppContext) {
    let started = Instant::now();
    loop {
        let (hosts, sockets, releasing) = (user.hosts(), user.sockets(), releasing(app, cx));
        if hosts.is_empty() && sockets == 0 && !releasing {
            return;
        }
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "left: hosts {hosts:?}, {sockets} sockets, releasing {releasing}"
        );
        advance(cx, 100);
        std::thread::sleep(Duration::from_millis(10));
    }
}

// Breaks (bug): the direct path still used on Linux; one host for all windows.
#[gpui_kit::test]
fn the_shells_of_a_window_run_in_one_host_of_that_window(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let ((_one, one), (_two, two)) = (dir(), dir());
    let first = window_only(cx, Some(&one));
    let host = parent_of_shell(&first, &one, "a", cx);
    assert_ne!(host, std::process::id(), "the shell is the app's own child");
    assert_eq!(user.hosts(), [host]);
    first.click("new-terminal", cx);
    assert_eq!(parent_of_shell(&first, &one, "b", cx), host);

    let second = window_only(cx, Some(&two));
    let other = parent_of_shell(&second, &two, "c", cx);
    assert_ne!(other, host);
    let mut both = [host, other];
    both.sort_unstable();
    assert_eq!(user.hosts(), both);
}

// Breaks (bug): Terminal starts its own helper although a part gives it the program.
#[gpui_kit::test]
fn the_host_is_started_by_the_program_a_part_gives(cx: &mut TestAppContext) {
    const WITH_STAND_IN: &[Component] = &[file_tree_component::COMPONENT, terminal_component::COMPONENT, STAND_IN];
    let user = User::new();
    user.launch_parts(WITH_STAND_IN, Arc::new(user.facts()), &Choices::all_on(), cx);
    let (_guard, folder) = dir();
    let app = window_only(cx, Some(&folder));
    let host = parent_of_shell(&app, &folder, "a", cx);
    assert_eq!(user.hosts(), [host], "a second program was started");
    let of_host = process_environment(host);
    for (name, value) in user.env().into_iter().chain([(MARK.0.into(), MARK.1.into())]) {
        let entry = format!("{name}={value}");
        assert!(of_host.contains(&entry), "{entry} did not reach the stand-in's program: {of_host:?}");
    }
}

const FAILING: Component = Component {
    start: |start| start.contribute::<ShellHost>(HostProgram { component: "stand-in-host", start: no_host }),
    ..STAND_IN
};

fn no_host(_: HostStart<'_>) -> std::io::Result<std::process::Child> {
    Err(std::io::Error::other("the stand-in gives no program"))
}

// Breaks (bug): Terminal falls back to its own helper, or says nothing, when the part's program does not start.
#[gpui_kit::test]
fn a_part_whose_program_does_not_start_is_told_and_no_other_program_is_started(cx: &mut TestAppContext) {
    const WITH_FAILING: &[Component] = &[file_tree_component::COMPONENT, terminal_component::COMPONENT, FAILING];
    let broken = Broken::new();
    broken.script_helper("exit 3");
    broken.user.launch_parts(WITH_FAILING, Arc::new(broken.facts()), &Choices::all_on(), cx);
    let (_guard, folder) = dir();
    let app = window_only(cx, Some(&folder));
    assert_eq!(app.toasts(cx), [host_toast("Cannot start the terminal host: the stand-in gives no program.")]);
    no_tab_has_a_shell(&app, &["sh 1"], cx);
    broken.nothing_is_left(cx);
    assert_eq!(broken.pids(), Vec::<u32>::new(), "Terminal's own helper was started");
}

// Breaks (bug): a process that runs for nothing.
#[gpui_kit::test]
fn no_host_runs_before_the_first_terminal(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (_guard, folder) = dir();
    let app = window_only(cx, None);
    assert_eq!(user.hosts(), Vec::<u32>::new(), "a window without a folder");
    app.click("open-folder-primary", cx);
    app.choose(&folder, cx);
    app.wait_for_shells(cx);
    assert_eq!(user.hosts().len(), 1);
}

#[gpui_kit::test]
fn no_host_runs_with_terminal_off(cx: &mut TestAppContext) {
    let user = User::new();
    user.launch(Arc::new(user.facts()), &Choices::off(&["terminal"]), cx);
    let (_guard, folder) = dir();
    let _app = window_only(cx, Some(&folder));
    assert_eq!(user.hosts(), Vec::<u32>::new());
}

// Breaks (bug): a shell or a helper of a part the user switched off.
#[gpui_kit::test]
fn with_terminal_off_in_the_file_there_is_no_shell_and_no_helper(cx: &mut TestAppContext) {
    let user = User::new();
    user.launch_from_file("terminal = off\n", cx);
    let (_guard, folder) = dir();
    let app = window_only(cx, Some(&folder));
    app.wait_until("folder accepted", cx, |app, cx| app.folder(cx).is_some());
    app.frame(cx);
    assert!(!app.shows("kind-terminal", cx));
    assert_eq!(app.tabs(cx), [""; 0]);
    assert_eq!((user.hosts(), user.sockets()), (Vec::new(), 0));
}

// Breaks (bug): a helper started although the user switched Background terminals off.
#[gpui_kit::test]
fn with_background_terminals_off_in_the_file_a_shell_is_the_windows_own(cx: &mut TestAppContext) {
    let user = User::new();
    user.launch_from_file("terminal-host = off\n", cx);
    let (_guard, folder) = dir();
    let app = window_only(cx, Some(&folder));
    assert_eq!(parent_of_shell(&app, &folder, "a", cx), std::process::id());
    assert_eq!((user.hosts(), user.sockets()), (Vec::new(), 0));
}

// Breaks (bug): a project that switches the user's parts off.
#[gpui_kit::test]
fn a_components_file_in_a_project_changes_nothing(cx: &mut TestAppContext) {
    let user = User::new();
    user.launch_from_file("", cx);
    let (_guard, folder) = dir();
    std::fs::create_dir(folder.join(".side")).unwrap();
    std::fs::write(folder.join(".side/components"), "terminal = off\n").unwrap();
    let app = window_only(cx, Some(&folder));
    // Even the project's settings the user takes hold no switch.
    app.wait_until("the question", cx, |app, cx| app.shows("arrived-use", cx));
    app.press_button("arrived-use", cx);
    assert_ne!(parent_of_shell(&app, &folder, "a", cx), std::process::id());
}

// Breaks (bug): an idle host kept by a strong reference; a dead link reused; a window that wakes ten times a second for
// ever.
#[gpui_kit::test]
fn the_host_goes_with_the_last_terminal_and_the_next_one_starts_another(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (_guard, folder) = dir();
    let app = window_only(cx, Some(&folder));
    let first = parent_of_shell(&app, &folder, "a", cx);
    assert!(!releasing(&app, cx), "nothing is closed");

    app.close_tab("sh 1", cx);
    wait_for_no_host(&user, &app, cx);

    app.click("kind-terminal", cx);
    let second = parent_of_shell(&app, &folder, "b", cx);
    assert_ne!(second, first);
    assert_eq!(user.hosts(), [second]);

    app.run("exit", cx);
    wait_for_no_host(&user, &app, cx);
}

/// Counts what is asked for a host.
struct Asked {
    facts: ExecutableLaunchFacts,
    count: Arc<AtomicUsize>,
}

impl LaunchFacts for Asked {
    fn helper(&self, name: &str) -> PathBuf {
        if name == HELPER_NAME {
            self.count.fetch_add(1, Ordering::Relaxed);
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
        self.count.fetch_add(1, Ordering::Relaxed);
        self.facts.runtime()
    }
}

// Breaks (bug): a helper started or asked for by a window without the part that runs one; a shell of such a window
// without the variables a hosted one has.
#[gpui_kit::test]
fn without_the_hosts_part_a_shell_is_the_windows_own_child_and_needs_no_host(cx: &mut TestAppContext) {
    let user = User::new();
    let count = Arc::new(AtomicUsize::new(0));
    let facts = Arc::new(Asked { facts: user.facts(), count: count.clone() });
    user.launch_parts(WITHOUT_HOST, facts, &Choices::all_on(), cx);
    let (_guard, folder) = dir();
    let app = window_only(cx, Some(&folder));
    assert_eq!(parent_of_shell(&app, &folder, "a", cx), std::process::id());
    let of_shell = written(&app, &folder, "env", "env", cx);
    let window = (contract::WINDOW_VARIABLE.to_string(), std::process::id().to_string());
    for (name, value) in user.env().into_iter().chain([window]) {
        let entry = format!("{name}={value}");
        assert!(of_shell.lines().any(|line| line == entry), "{entry} for the shell: {of_shell}");
    }
    assert_eq!(count.load(Ordering::Relaxed), 0, "the helper or the runtime folder was asked for");
    assert_eq!((user.hosts(), user.sockets()), (Vec::new(), 0));
}

// Breaks (bug): a terminal of a window without the host spins for ever when its start hangs, and the shell of a start
// given up runs on.
#[gpui_kit::test]
fn without_a_host_a_start_that_hangs_is_given_up_after_the_limit(cx: &mut TestAppContext) {
    let user = User::new();
    user.launch_parts(WITHOUT_HOST, Arc::new(user.facts()), &Choices::all_on(), cx);
    let (_guard, folder) = dir();
    let shell = silent_shell(&folder);
    cx.update(|cx| terminal_component::test_support::use_shell(cx, &shell));
    let gate = Gate::install(cx);
    let app = window_only(cx, Some(&folder));
    app.wait_until("the held start", cx, |_, _| gate.begun() == 1);
    advance(cx, 2000);
    assert!(app.not_started(cx).is_some(), "the tab still waits");

    gate.release(2);
    app.click("restart-terminal", cx);
    app.wait_for_shell_view(cx);
    close_the_last_and_expect_no_shell(&app, &folder, cx);
}

/// A window without the host, and programs started in its shells that ignore the hang-up.
struct Stubborn {
    _guard: tempfile::TempDir,
    folder: PathBuf,
    app: Fixture,
}

impl Stubborn {
    /// `end_all` kills what is left before the window is removed; the kill that follows a hang-up comes later.
    const AT_CLOSE: Duration = Duration::from_millis(300);

    fn new(user: &User, cx: &mut TestAppContext) -> Self {
        user.launch_parts(WITHOUT_HOST, Arc::new(user.facts()), &Choices::all_on(), cx);
        let (guard, folder) = dir();
        std::fs::write(folder.join("go"), "trap '' HUP\necho $$ > \"$1\"\nexec sleep 1000\n").unwrap();
        let app = window_only(cx, Some(&folder));
        Self { _guard: guard, folder, app }
    }

    fn program(&self, name: &str, cx: &mut TestAppContext) -> u32 {
        self.app.run(&format!("sh go {name}"), cx);
        let file = self.folder.join(name);
        self.app.wait_until(name, cx, |_, _| std::fs::read_to_string(&file).is_ok_and(|pid| pid.ends_with('\n')));
        std::fs::read_to_string(&file).unwrap().trim().parse().unwrap()
    }

    fn close_second_tab(&self, cx: &mut TestAppContext) {
        self.app.close_tab("sh 2", cx);
        self.app.wait_tab_question(cx);
        self.app.click("close-confirm-accept", cx);
    }

    fn close_window(&self, cx: &mut TestAppContext) {
        cx.update_window(self.app.window.into(), |_, window, _| window.remove_window()).unwrap();
        cx.run_until_parked();
    }
}

// Breaks (bug): a program that ignores the hang-up, left running by a shell of the window's own.
#[gpui_kit::test]
fn without_a_host_a_program_that_ignores_the_hangup_goes_with_its_tab_and_its_window(cx: &mut TestAppContext) {
    let user = User::new();
    let stubborn = Stubborn::new(&user, cx);
    let of_tab = stubborn.program("tab", cx);
    stubborn.app.click("new-terminal", cx);
    let of_closed_tab = stubborn.program("closed", cx);

    stubborn.close_second_tab(cx);
    wait_until_gone(of_closed_tab, Duration::from_secs(5));
    stubborn.close_window(cx);
    wait_until_gone(of_tab, Stubborn::AT_CLOSE);
}

// Breaks (bug): the program of a tab closed a moment before its window outlives both.
#[gpui_kit::test]
fn without_a_host_a_tab_closed_just_before_its_window_leaves_no_program(cx: &mut TestAppContext) {
    let user = User::new();
    let stubborn = Stubborn::new(&user, cx);
    let of_tab = stubborn.program("tab", cx);
    stubborn.app.click("new-terminal", cx);
    let of_closed_tab = stubborn.program("closed", cx);

    stubborn.close_second_tab(cx);
    stubborn.close_window(cx);
    wait_until_gone(of_closed_tab, Stubborn::AT_CLOSE);
    wait_until_gone(of_tab, Stubborn::AT_CLOSE);
}

// Breaks (bug): a helper started with the tester's home.
#[gpui_kit::test]
fn the_host_and_its_shell_have_the_tests_home_and_folders(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (_guard, folder) = dir();
    let app = window_only(cx, Some(&folder));
    let host = parent_of_shell(&app, &folder, "a", cx);
    assert_ne!(host, std::process::id(), "there is no host");
    let of_host = process_environment(host);
    let of_shell = written(&app, &folder, "env", "env", cx);
    for (name, value) in user.env() {
        assert_ne!(std::env::var(&name).ok().as_ref(), Some(&value), "{name} is the test process's own");
        let entry = format!("{name}={value}");
        assert!(of_host.contains(&entry), "{entry} for the host: {of_host:?}");
        assert!(of_shell.lines().any(|line| line == entry), "{entry} for the shell: {of_shell}");
    }
}
