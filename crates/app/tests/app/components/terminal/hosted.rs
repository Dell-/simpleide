//! Every shell of a window runs in the window's one terminal host.

use std::sync::atomic::{AtomicUsize, Ordering};

use ::frame::registry::{ExecutableLaunchFacts, Launch};
use ::terminal::ShellPath;
use ::terminal::host::HELPER_NAME;
use contract::{Component, LaunchFacts, RuntimeProblem};

use super::starting::advance;
use super::*;
use crate::frame::process_init::window_only;

const PARTS: &[Component] = &[file_tree_component::COMPONENT, terminal_component::COMPONENT];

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

    fn facts(&self) -> ExecutableLaunchFacts {
        crate::frame::test_facts(&[("XDG_RUNTIME_DIR", self.root.join("run").as_os_str())])
    }

    pub(super) fn env(&self) -> Vec<(String, String)> {
        crate::temp_home::temp_home_env(&self.root)
    }

    pub(super) fn launch(&self, facts: Arc<dyn LaunchFacts>, choices: &Choices, cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let launch = Launch::prepare(PARTS, choices, facts).unwrap();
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
        let serves = |pid: &u32| {
            let line = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
            let args: Vec<&[u8]> = line.split(|byte| *byte == 0).collect();
            args.windows(2).any(|pair| pair[0] == b"--runtime" && pair[1] == folder.as_os_str().as_encoded_bytes())
        };
        let processes = std::fs::read_dir("/proc").unwrap();
        let pids = processes.filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok());
        let mut hosts: Vec<u32> = pids.filter(serves).collect();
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

fn parent_of_shell(app: &Fixture, folder: &Path, name: &str, cx: &mut TestAppContext) -> u32 {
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

// Breaks (bug): macOS losing its terminals for want of a host.
#[gpui_kit::test]
fn a_direct_shell_is_the_apps_own_child_and_needs_no_host(cx: &mut TestAppContext) {
    let user = User::new();
    let count = Arc::new(AtomicUsize::new(0));
    user.launch(Arc::new(Asked { facts: user.facts(), count: count.clone() }), &Choices::all_on(), cx);
    cx.update(|cx| terminal_component::test_support::use_shell_path(cx, ShellPath::Direct));
    // The launch's check asked already.
    count.store(0, Ordering::Relaxed);
    let (_guard, folder) = dir();
    let app = window_only(cx, Some(&folder));
    assert_eq!(parent_of_shell(&app, &folder, "a", cx), std::process::id());
    assert_eq!(count.load(Ordering::Relaxed), 0, "neither the helper nor the runtime folder is asked");
    assert_eq!(user.hosts(), Vec::<u32>::new());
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
    let environ = std::fs::read(format!("/proc/{host}/environ")).unwrap();
    let of_host: Vec<String> =
        environ.split(|byte| *byte == 0).map(|entry| String::from_utf8_lossy(entry).into_owned()).collect();
    let of_shell = written(&app, &folder, "env", "env", cx);
    for (name, value) in user.env() {
        assert_ne!(std::env::var(&name).ok().as_ref(), Some(&value), "{name} is the test process's own");
        let entry = format!("{name}={value}");
        assert!(of_host.contains(&entry), "{entry} for the host: {of_host:?}");
        assert!(of_shell.lines().any(|line| line == entry), "{entry} for the shell: {of_shell}");
    }
}
