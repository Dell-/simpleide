//! The real helper `simple-ide-terminal-host` and `simple-ide --keeps` as processes.
//! Every run of either executable gets the temporary HOME.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tempfile::TempDir;
use terminal::protocol::PROTOCOL;
use terminal::{HostLink, Palette, Rgb, Session, SessionConfig, Size};

use crate::temp_home::temp_home_env;

const HELPER: &str = env!("CARGO_BIN_EXE_simple-ide-terminal-host");
const APP: &str = env!("CARGO_BIN_EXE_simple-ide");
const LIMIT: Duration = Duration::from_secs(10);
/// How long a host has to be gone after a signal: its shells obey the hang-up at once.
const STOPPED: Duration = Duration::from_millis(2500);

fn wait_until(limit: Duration, what: &str, mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < limit, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn folder(root: &Path, name: &str, mode: u32) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = root.join(name);
    std::fs::create_dir(&path).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
    path
}

/// Alive = in `/proc` and not a zombie.
fn alive(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .is_ok_and(|stat| stat.rsplit(')').next().is_some_and(|rest| !rest.trim_start().starts_with('Z')))
}

fn signal(pid: u32, name: &str) {
    let sent = Command::new("kill").args([name, &pid.to_string()]).status().unwrap();
    assert!(sent.success(), "kill {name} {pid}");
}

/// Runs `program` to its end within `LIMIT`, with the temporary HOME and no display.
fn run_to_end(program: &str, args: &[&str], root: &Path) -> Output {
    let mut child = Command::new(program)
        .args(args)
        .envs(temp_home_env(root))
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let started = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if started.elapsed() >= LIMIT {
            let _ = child.kill();
            panic!("{program} {args:?} did not end within {LIMIT:?}");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    child.wait_with_output().unwrap()
}

/// A session of `/bin/sh` in the host behind `link`.
fn session(link: &Arc<HostLink>, root: &Path) -> Session {
    let grey = Rgb(0x80, 0x80, 0x80);
    let config = SessionConfig {
        shell: "/bin/sh".into(),
        folder: root.into(),
        size: Size { cols: 80, lines: 24, cell_width: 8, cell_height: 17 },
        palette: Palette { ansi: [grey; 16], foreground: grey, background: Rgb(0, 0, 0) },
        host: Some(link.clone()),
        env: temp_home_env(root),
        deadline: None,
    };
    Session::start(config, |_| {}).expect("sh starts in the host")
}

fn screen(session: &Session) -> String {
    session.frame().text.iter().map(|run| run.text.as_str()).collect::<Vec<_>>().join("\n")
}

fn run(session: &Session, command: &str) {
    session.write(format!("{command}\n").into_bytes());
}

/// The text after `marker` on a line of the screen; waits for it. The echo of the command does not count, so a
/// command writes its marker in two parts.
fn answer(session: &Session, marker: &str) -> String {
    let started = Instant::now();
    loop {
        let shown = screen(session);
        // Anywhere in the line: a command typed before the shell's first prompt is answered after that prompt.
        let found = shown.lines().find_map(|line| line.split_once(marker).map(|(_, rest)| rest.trim().to_string()));
        if let Some(found) = found {
            return found;
        }
        assert!(started.elapsed() < LIMIT, "timed out waiting for {marker}; the screen:\n{shown}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn shell_pid(session: &Session) -> u32 {
    run(session, "echo SH''ELL=$$");
    answer(session, "SHELL=").parse().unwrap()
}

/// A running helper and one shell in it; dropping it kills what is left.
struct Helper {
    child: Child,
    runtime: PathBuf,
    root: TempDir,
    pids: Vec<u32>,
}

impl Helper {
    fn start() -> Helper {
        Helper::start_by(Command::new(HELPER))
    }

    /// `command` with the helper's arguments behind its own is or becomes the helper.
    fn start_by(mut command: Command) -> Helper {
        let root = tempfile::tempdir().unwrap();
        let runtime = folder(root.path(), "rt", 0o700);
        let child = command
            .arg("--runtime")
            .arg(&runtime)
            .envs(temp_home_env(root.path()))
            .stdin(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        Helper { child, runtime, root, pids: Vec::new() }
    }

    fn socket(&self) -> PathBuf {
        self.runtime.join(format!("terminal-host-{}-0", self.child.id()))
    }

    fn open(&mut self) -> (Arc<HostLink>, Session) {
        let socket = self.socket();
        let mut link = None;
        wait_until(LIMIT, "a host that answers", || {
            link = HostLink::connect(&socket, self.child.id(), Instant::now() + LIMIT).ok();
            link.is_some()
        });
        let link = Arc::new(link.unwrap());
        let session = session(&link, self.root.path());
        self.pids.push(shell_pid(&session));
        (link, session)
    }

    /// The helper has ended within `limit`, cleanly, and left no socket and no process of `self.pids`.
    fn assert_stopped(&mut self, limit: Duration) {
        let mut status: Option<ExitStatus> = None;
        wait_until(limit, "the helper's end", || {
            status = self.child.try_wait().unwrap();
            status.is_some()
        });
        let mut errors = String::new();
        self.child.stderr.take().unwrap().read_to_string(&mut errors).unwrap();
        assert!(status.unwrap().success(), "{status:?} {errors}");
        assert!(!self.socket().exists(), "the socket file is left");
        for pid in &self.pids {
            wait_until(limit, "the end of a process of the shell", || !alive(*pid));
        }
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        for pid in self.pids.iter().filter(|pid| alive(**pid)) {
            let _ = Command::new("kill").args(["-KILL", &pid.to_string()]).status();
        }
    }
}

// Breaks: the helper prints another line than the install check expects, so no build with it can be installed; or it
// takes an argument it does not know for something to do.
#[test]
fn the_helper_prints_its_version_line_and_refuses_other_arguments() {
    let root = tempfile::tempdir().unwrap();
    let version = update::Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
    let out = run_to_end(HELPER, &["--version"], root.path());
    assert_eq!(out.status.code(), Some(0));
    let line = update::helper_version_line("simple-ide-terminal-host", &version);
    assert_eq!(String::from_utf8_lossy(&out.stdout), format!("{line}\n"));
    for args in [&[][..], &["--bogus"], &["--runtime"], &["--version", "x"]] {
        let out = run_to_end(HELPER, args, root.path());
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert_eq!(String::from_utf8_lossy(&out.stderr).lines().count(), 1, "{args:?}");
    }
}

// Breaks: the helper and the client disagree on `--runtime` or on the socket's name.
#[test]
fn the_client_starts_the_real_helper_and_a_session_over_it_echoes() {
    let root = tempfile::tempdir().unwrap();
    let runtime = folder(root.path(), "rt", 0o700);
    let deadline = Instant::now() + LIMIT;
    let env = temp_home_env(root.path());
    let link =
        HostLink::start(Path::new(HELPER), &runtime, &env, &|| Instant::now() < deadline).expect("the helper starts");
    let link = Arc::new(link);
    let session = session(&link, root.path());
    run(&session, "echo EC''HO=$((1+1))");
    assert_eq!(answer(&session, "ECHO="), "2");
    drop(session);
    drop(link);
    wait_until(LIMIT, "the helper's end", || std::fs::read_dir(&runtime).unwrap().next().is_none());
}

// Breaks (bug): what the program that started the window left open reaches every shell of its host.
#[test]
fn a_descriptor_the_helper_inherits_reaches_no_shell() {
    let mut leaking = Command::new("/bin/sh");
    leaking.args(["-c", r#"exec 7</dev/null; exec "$0" "$@""#, HELPER]);
    let mut helper = Helper::start_by(leaking);
    let open = |pid: u32| std::fs::symlink_metadata(format!("/proc/{pid}/fd/7")).is_ok();
    let (_link, session) = helper.open();
    let shell = shell_pid(&session);
    assert!(!open(shell), "the shell has the descriptor");
}

// Breaks: the helper dies at once on a signal and leaves the user's programs running with no window.
#[test]
fn a_signal_to_end_ends_the_shells_and_their_programs_and_removes_the_socket() {
    for name in ["-TERM", "-HUP"] {
        let mut helper = Helper::start();
        let (_link, session) = helper.open();
        run(&session, "sh -c 'echo SLEE''P=$$; exec sleep 1000'");
        helper.pids.push(answer(&session, "SLEEP=").parse().unwrap());
        signal(helper.child.id(), name);
        helper.assert_stopped(STOPPED);
    }
}

// Breaks: a signal that arrives before the handler is in place, or a second one that kills the helper or hangs it.
#[test]
fn a_signal_as_soon_as_the_socket_appears_and_a_second_one_during_the_stop_end_cleanly() {
    let mut helper = Helper::start();
    wait_until(LIMIT, "the socket", || helper.socket().exists());
    signal(helper.child.id(), "-TERM");
    helper.assert_stopped(STOPPED);

    let mut helper = Helper::start();
    let (_link, session) = helper.open();
    // The shell ignores the hang-up, so the stop takes until the kill.
    run(&session, "trap '' HUP; echo TRA''PPED=1");
    answer(&session, "TRAPPED=");
    signal(helper.child.id(), "-TERM");
    std::thread::sleep(Duration::from_millis(300));
    signal(helper.child.id(), "-TERM");
    helper.assert_stopped(LIMIT);
}

// Breaks: the helper blocks or ignores the signals its shells inherit, so a hang-up no longer ends them.
#[test]
fn a_shell_of_the_helper_has_the_hang_up_and_end_signals_neither_blocked_nor_ignored() {
    let mut helper = Helper::start();
    let (_link, session) = helper.open();
    run(&session, "awk '/^Sig(Blk|Ign)/ {print $1 $2}' /proc/self/status");
    for field in ["SigBlk:", "SigIgn:"] {
        let mask = u64::from_str_radix(&answer(&session, field), 16).unwrap();
        // SIGHUP is signal 1, SIGTERM signal 15.
        assert_eq!(mask & (1 | 1 << 14), 0, "{field}{mask:x}");
    }
}

// Breaks: the program drops the host's refusal, or listens in a folder others can enter.
#[test]
fn a_runtime_folder_others_can_enter_is_refused_with_one_line_and_no_socket() {
    let root = tempfile::tempdir().unwrap();
    let runtime = folder(root.path(), "open", 0o755);
    let out = run_to_end(HELPER, &["--runtime", runtime.to_str().unwrap()], root.path());
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&out.stderr).lines().count(), 1, "{out:?}");
    assert_eq!(std::fs::read_dir(&runtime).unwrap().count(), 0, "no socket");
}

// Breaks: the manifest names a wrong protocol, so an update says nothing or always restarts the terminals.
#[test]
fn keeps_names_the_protocol_of_the_terminals_and_starts_nothing() {
    let root = tempfile::tempdir().unwrap();
    let out = run_to_end(APP, &["--keeps"], root.path());
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(String::from_utf8_lossy(&out.stdout), format!("terminal {PROTOCOL}\n"));
    assert!(!root.path().join("home").exists(), "--keeps wrote into the HOME");
}

// Breaks: the sample, the example of docs/COMPONENTS.md, claims to keep something alive.
#[test]
fn the_sample_keeps_nothing_alive() {
    assert_eq!(sample_component::COMPONENT.keeps, None);
}
