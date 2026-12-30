//! The link's checks of the host it reaches, its bounds, what it leaves behind after a failure and
//! what it asks about a hosted shell. A host that can be killed, a listener of another process and the reader of a
//! terminal's pixel size are this test binary run again (`a_child_process_of_these_tests`).
#![cfg(unix)]

mod host_common;
mod temp_home;

use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use host_common::owner::{Folder, socket_name, wait_until};
use host_common::{Control, Host, LIMIT, pid_after, read_limit, wait_dead};
use rustix::net::{AddressFamily, SocketAddrUnix, SocketType};
use temp_home::temp_home_env;
use terminal::host::{self, HostConfig};
use terminal::protocol::{
    MAX_FRAME, MAX_PATH, Message, NotStartedReason, PROTOCOL, ProtocolError, Role, decode, encode,
};
use terminal::{
    Foreground, HostLink, LinkError, OPEN_LIMIT, Palette, Rgb, Running, Session, SessionConfig, Size, StartError,
    StartFault,
};

/// The part a run of this binary plays; unset in a test run.
const CHILD: &str = "SIMPLE_IDE_TEST_CHILD";
const CHILD_PATH: &str = "SIMPLE_IDE_TEST_CHILD_PATH";

// Not a test of its own: without the variables it does nothing.
#[test]
fn a_child_process_of_these_tests() {
    let Ok(role) = std::env::var(CHILD) else { return };
    if role == "winsize" {
        let size = rustix::termios::tcgetwinsize(std::io::stdin()).unwrap();
        println!("px=[{}x{}]", size.ws_xpixel, size.ws_ypixel);
        return;
    }
    let path = PathBuf::from(std::env::var_os(CHILD_PATH).unwrap());
    if role == "host" {
        host::run(HostConfig::new(path)).unwrap();
        return;
    }
    // "listen": writes down how many bytes each connection sends.
    let listener = UnixListener::bind(&path).unwrap();
    std::fs::write(path.with_extension("ready"), "").unwrap();
    for stream in listener.incoming() {
        let mut received = Vec::new();
        stream.unwrap().read_to_end(&mut received).unwrap();
        let mut log = std::fs::OpenOptions::new().create(true).append(true).open(path.with_extension("got")).unwrap();
        writeln!(log, "{}", received.len()).unwrap();
    }
}

/// The command line that runs this binary as `role`.
fn child_command(role: &str, path: &str) -> String {
    let exe = std::env::current_exe().unwrap();
    format!(
        "env {CHILD}={role} {CHILD_PATH}={path} '{}' --exact a_child_process_of_these_tests --nocapture",
        exe.display()
    )
}

struct Kill(std::process::Child);

impl Drop for Kill {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn kill(pid: u32) {
    let _ = std::process::Command::new("kill").args(["-KILL", &pid.to_string()]).status();
}

/// An executable script; one is written at a time, so that no other thread's fork holds it open for writing when it
/// is executed ("text file busy").
fn script(folder: &Path, name: &str, body: &str) -> PathBuf {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let path = folder.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
    path
}

fn private_folder() -> tempfile::TempDir {
    tempfile::Builder::new().permissions(std::fs::Permissions::from_mode(0o700)).tempdir().unwrap()
}

/// The pid a stand-in helper wrote into `file`.
fn recorded_pid(file: &Path) -> u32 {
    let mut pid = None;
    wait_until("the helper's pid", || {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        pid = text.ends_with('\n').then(|| text.trim().parse().unwrap());
        pid.is_some()
    });
    pid.unwrap()
}

/// `start` on a thread; its verdict within `LIMIT`.
fn start_within(helper: PathBuf, runtime: PathBuf, bound: Duration) -> Result<(), LinkError> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let (env, deadline) = (temp_home_env(&runtime), Instant::now() + bound);
        let _ = tx.send(
            HostLink::start(&runtime, || terminal::host::spawn(&helper, &runtime, &env), &|| Instant::now() < deadline)
                .map(|_| ()),
        );
    });
    rx.recv_timeout(LIMIT).expect("start returns")
}

/// The bytes of the one connection `listener` has had; `None` when it had none.
fn received(listener: &UnixListener) -> Option<Vec<u8>> {
    listener.set_nonblocking(true).unwrap();
    let (mut stream, _) = match listener.accept() {
        Ok(accepted) => accepted,
        Err(error) if error.kind() == ErrorKind::WouldBlock => return None,
        Err(error) => panic!("{error}"),
    };
    stream.set_nonblocking(false).unwrap();
    read_limit(&stream, LIMIT);
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).unwrap();
    Some(bytes)
}

// Bug caught: an app that talks to whatever sits at the expected name.
#[test]
fn a_start_that_reaches_another_process_is_refused_before_a_byte_is_sent() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = private_folder();
    let pid_file = dir.path().join("pid");
    let helper = script(dir.path(), "helper", &format!("echo $$ > '{}'; exec sleep 60", pid_file.display()));
    let folder = runtime.path().to_path_buf();
    let listening = std::thread::spawn(move || {
        let pid = recorded_pid(&pid_file);
        (pid, UnixListener::bind(folder.join(format!("terminal-host-{pid}-0"))).unwrap())
    });
    let verdict = start_within(helper, runtime.path().into(), OPEN_LIMIT);
    let (pid, listener) = listening.join().unwrap();
    assert!(wait_dead(pid, Duration::from_secs(5)), "the helper is left");
    assert_eq!(verdict, Err(LinkError::Peer));
    assert_eq!(received(&listener), Some(vec![]), "bytes were sent to another process");
}

// Bug caught: a new window that talks to, and types into, a host it was not given.
#[test]
fn adopting_refuses_another_process_and_every_name_that_is_not_the_hosts_socket() {
    let runtime = private_folder();
    let other = Kill(std::process::Command::new("sleep").arg("60").spawn().unwrap());
    let pid = other.0.id();
    let deadline = || Instant::now() + LIMIT;
    let name = format!("terminal-host-{pid}-0");
    let listener = UnixListener::bind(runtime.path().join(&name)).unwrap();
    let refused = HostLink::adopt(runtime.path(), &name, pid, deadline(), &|| true).map(|_| ());
    assert_eq!(refused, Err(LinkError::Peer));
    assert_eq!(received(&listener), Some(vec![]), "bytes were sent to another process");

    // Sockets that this process listens on, asked for with this process's own pid.
    let own = std::process::id();
    let sub = runtime.path().join("sub");
    std::fs::create_dir(&sub).unwrap();
    let inner = UnixListener::bind(sub.join(format!("terminal-host-{own}-1"))).unwrap();
    let suffixed = format!("terminal-host-{own}-2.old");
    let suffix = UnixListener::bind(runtime.path().join(&suffixed)).unwrap();
    let another = format!("terminal-host-{pid}-3");
    let wrong_pid = UnixListener::bind(runtime.path().join(&another)).unwrap();
    let linked = format!("terminal-host-{own}-4");
    let target = UnixListener::bind(runtime.path().join("target")).unwrap();
    symlink(runtime.path().join("target"), runtime.path().join(&linked)).unwrap();
    let regular = format!("terminal-host-{own}-5");
    std::fs::write(runtime.path().join(&regular), "").unwrap();
    let names = [
        format!("sub/terminal-host-{own}-1"),
        format!("../{}/terminal-host-{own}-1", sub.file_name().unwrap().to_str().unwrap()),
        sub.join(format!("terminal-host-{own}-1")).to_str().unwrap().into(),
        suffixed,
        another,
        linked,
        regular,
    ];
    for name in names {
        assert!(HostLink::adopt(runtime.path(), &name, own, deadline(), &|| true).is_err(), "{name} is taken");
    }
    for (what, listener) in
        [("a sub-folder's", inner), ("a suffixed", suffix), ("another pid's", wrong_pid), ("a linked", target)]
    {
        assert_eq!(received(&listener), None, "{what} socket was connected to");
    }
}

// Bug caught: a runtime folder the user can repair reads as "ended with exit status 1".
#[test]
fn a_runtime_folder_that_became_unusable_is_named_before_any_process_starts() {
    let dir = tempfile::tempdir().unwrap();
    let ran = dir.path().join("ran");
    let helper = script(dir.path(), "helper", &format!("touch '{}'", ran.display()));
    let target = private_folder();
    let removed = dir.path().join("removed");
    let linked = dir.path().join("linked");
    symlink(target.path(), &linked).unwrap();
    let unwritable = dir.path().join("unwritable");
    std::fs::create_dir(&unwritable).unwrap();
    std::fs::set_permissions(&unwritable, std::fs::Permissions::from_mode(0o500)).unwrap();
    let shared = dir.path().join("shared");
    std::fs::create_dir(&shared).unwrap();
    std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o755)).unwrap();
    for folder in [removed, linked, unwritable, shared] {
        match start_within(helper.clone(), folder.clone(), OPEN_LIMIT) {
            Err(LinkError::Runtime { reason }) => assert!(reason.contains(folder.to_str().unwrap()), "{reason}"),
            other => panic!("{}: {other:?}", folder.display()),
        }
    }
    assert!(!ran.exists(), "the helper was started");
}

// Bug caught: a window that stands still for 5 s and more, a zombie, a left-over socket.
#[test]
fn a_start_ends_within_its_deadline_and_leaves_no_process_and_no_socket() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = private_folder();
    let pid_file = dir.path().join("pid");
    let helper = script(dir.path(), "never-listens", &format!("echo $$ > '{}'; exec sleep 60", pid_file.display()));
    let folder = runtime.path().to_path_buf();
    let written = pid_file.clone();
    let bound = std::thread::spawn(move || {
        let socket = folder.join(format!("terminal-host-{}-0", recorded_pid(&written)));
        // Not `UnixListener::bind`, which listens too: a start that connected before the close found this process. And
        // under its real name the socket appears only when it is bound.
        let before = folder.join("bound");
        let unheard = rustix::net::socket(AddressFamily::UNIX, SocketType::STREAM, None).unwrap();
        rustix::net::bind(&unheard, &SocketAddrUnix::new(&before).unwrap()).unwrap();
        std::fs::rename(&before, &socket).unwrap();
        socket
    });
    let started = Instant::now();
    let verdict = start_within(helper, runtime.path().into(), Duration::from_secs(1));
    assert!(started.elapsed() < Duration::from_secs(3), "{:?} for a deadline of 1 s", started.elapsed());
    match verdict {
        Err(LinkError::Start(StartFault::Silent { connect: Some(error) })) => {
            assert!(error.contains("Connection refused"), "{error}");
        }
        other => {
            let pid = std::fs::read_to_string(&pid_file);
            panic!("{other:?}; helper {pid:?}, test process {}", std::process::id())
        }
    }
    assert!(!bound.join().unwrap().exists(), "the socket is left");
    assert!(wait_dead(recorded_pid(&pid_file), Duration::from_secs(5)), "the helper is left");

    let helper = script(dir.path(), "makes-no-socket", "exec sleep 60");
    let verdict = start_within(helper, runtime.path().into(), Duration::from_millis(300));
    assert_eq!(verdict, Err(LinkError::Start(StartFault::Silent { connect: None })));

    let helper = script(dir.path(), "exits-at-once", "exit 3");
    let started = Instant::now();
    let verdict = start_within(helper, runtime.path().into(), LIMIT);
    assert!(started.elapsed() < Duration::from_secs(1), "{:?}", started.elapsed());
    assert!(matches!(verdict, Err(LinkError::Start(StartFault::Ended { .. }))), "{verdict:?}");
}

const SIZE: Size = Size { cols: 80, lines: 24, cell_width: 8, cell_height: 17 };

fn config(shell: &str, folder: &Path, link: &Arc<HostLink>) -> SessionConfig {
    let grey = Rgb(0x80, 0x80, 0x80);
    SessionConfig {
        shell: shell.into(),
        folder: folder.into(),
        size: SIZE,
        palette: Palette { ansi: [grey; 16], foreground: grey, background: Rgb(0, 0, 0) },
        host: Some(link.clone()),
        env: temp_home_env(folder),
        deadline: None,
    }
}

fn session(config: SessionConfig) -> Result<Session, StartError> {
    Session::start(config, |_| {})
}

fn sh(folder: &Path, link: &Arc<HostLink>) -> Session {
    session(config("/bin/sh", folder, link)).expect("sh starts")
}

fn screen(session: &Session) -> String {
    session.frame().text.iter().map(|run| run.text.as_str()).collect::<Vec<_>>().join("\n")
}

fn run(session: &Session, command: &str) {
    session.write(format!("{command}\n").into_bytes());
}

fn wait_text(session: &Session, needle: &str) {
    wait_until(needle, || screen(session).contains(needle));
}

/// The listed sessions, asked on a connection that was made before.
fn listed(visitor: &mut Control) -> usize {
    visitor.sessions().len()
}

// Bugs caught: a data connection that goes to a process that took the socket's name; a shell that runs on with no tab
// after a failed open; "the shell did not start" where the host did not answer.
#[test]
fn an_open_whose_data_connection_fails_is_the_hosts_fault_and_ends_the_shell() {
    let host = Host::start();
    let folder = Folder::new();
    let link = host.link();
    let _first = sh(folder.path(), &link);
    let mut visitor = Control::open(&host, Role::Inspect);
    let socket = host.socket();
    std::fs::remove_file(&socket).unwrap();
    let missing = session(config("/bin/sh", folder.path(), &link)).map(|_| ());
    let gone = matches!(missing, Err(StartError::Host { kind: ErrorKind::NotFound }));
    assert!(gone, "the socket is gone: {missing:?}");
    wait_until("the second shell to be ended", || listed(&mut visitor) == 1);

    let mut other = std::process::Command::new(std::env::current_exe().unwrap());
    other.args(["--exact", "a_child_process_of_these_tests"]).env(CHILD, "listen").env(CHILD_PATH, &socket);
    let _other = Kill(other.stdout(std::process::Stdio::null()).spawn().unwrap());
    wait_until("the other process to listen", || socket.with_extension("ready").exists());
    let taken_over = session(config("/bin/sh", folder.path(), &link)).map(|_| ());
    assert!(matches!(taken_over, Err(StartError::Host { .. })), "another process: {taken_over:?}");
    let got = socket.with_extension("got");
    // The file is there before its line is.
    let sent = || std::fs::read_to_string(&got).unwrap_or_default();
    wait_until("the other process to see the connection end", || sent().ends_with('\n'));
    assert_eq!(sent(), "0\n", "bytes were sent to another process");
    wait_until("the third shell to be ended", || listed(&mut visitor) == 1);
}

/// A second host of this process in `runtime`, stopped when dropped.
struct Neighbour(host::StopHandle);

impl Drop for Neighbour {
    fn drop(&mut self) {
        self.0.request();
    }
}

fn sockets_of(runtime: &Path, pid: u32) -> Vec<PathBuf> {
    let prefix = format!("terminal-host-{pid}-");
    let entries = std::fs::read_dir(runtime).unwrap().filter_map(Result::ok);
    entries.filter(|e| e.file_name().to_string_lossy().starts_with(&prefix)).map(|e| e.path()).collect()
}

// Bugs caught: a tab of a killed host that reads as "taken" or as alive; a second window's host removed.
#[test]
fn a_killed_host_is_lost_to_each_session_and_only_its_own_socket_is_removed() {
    let dir = Folder::new();
    let runtime = private_folder();
    let pid_file = dir.path().join("pid");
    let body = format!("echo $$ > '{}'; exec {}", pid_file.display(), child_command("host", "\"$2\""));
    let helper = script(dir.path(), "helper", &body);
    let config_of_neighbour = HostConfig::new(runtime.path());
    let _neighbour = Neighbour(config_of_neighbour.stop.clone());
    std::thread::spawn(move || host::run(config_of_neighbour));
    let (env, deadline) = (temp_home_env(dir.path()), Instant::now() + LIMIT);
    let link = Arc::new(
        HostLink::start(runtime.path(), || terminal::host::spawn(&helper, runtime.path(), &env), &|| {
            Instant::now() < deadline
        })
        .expect("a host"),
    );
    let pid = recorded_pid(&pid_file);
    let sessions = [sh(dir.path(), &link), sh(dir.path(), &link)];
    assert!(!link.is_lost() && !sessions[0].host_lost());
    let own = sockets_of(runtime.path(), pid);
    wait_until("the neighbour's socket", || !sockets_of(runtime.path(), std::process::id()).is_empty());
    let neighbour = sockets_of(runtime.path(), std::process::id()).remove(0);
    kill(pid);
    wait_until("both sessions to see the loss", || sessions.iter().all(Session::host_lost));
    assert!(sessions.iter().all(|session| !session.taken()), "a lost host reads as taken");
    assert!(link.is_lost() && !link.is_taken());
    wait_until("the dead socket to go", || !own[0].exists());
    assert!(HostLink::connect(&neighbour, std::process::id(), Instant::now() + LIMIT).is_ok(), "the neighbour");
}

// Bug caught: every terminal ended by one that could not start.
#[test]
fn a_start_too_large_for_the_protocol_fails_alone() {
    let host = Host::start();
    let folder = Folder::new();
    let link = host.link();
    let first = sh(folder.path(), &link);
    let mut visitor = Control::open(&host, Role::Inspect);
    let mut huge = config("/bin/sh", folder.path(), &link);
    huge.env.push(("BIG".into(), "x".repeat(MAX_FRAME)));
    let refused = session(huge).map(|_| ());
    let too_large = matches!(refused, Err(StartError::Host { kind: ErrorKind::InvalidInput }));
    assert!(too_large, "a Spawn above a frame: {refused:?}");
    let mut deep = config("/bin/sh", folder.path(), &link);
    deep.folder = PathBuf::from(format!("/{}", "d".repeat(MAX_PATH)));
    let refused = session(deep).map(|_| ());
    let too_large = matches!(refused, Err(StartError::Host { kind: ErrorKind::InvalidInput }));
    assert!(too_large, "a folder of 4097 bytes: {refused:?}");
    run(&first, "echo alive-$((6*7))");
    wait_text(&first, "alive-42");
    assert_eq!(listed(&mut visitor), 1);
}

/// A host that is this test: every frame of every connection goes to `answer`, which replies on the connection.
struct StandIn {
    _dir: tempfile::TempDir,
    path: PathBuf,
}

impl StandIn {
    fn start(answer: impl FnMut(Message, &mut UnixStream) + Send + 'static) -> StandIn {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("stand-in");
        let listener = UnixListener::bind(&path).unwrap();
        let answer = Arc::new(std::sync::Mutex::new(answer));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let (mut stream, answer) = (stream.unwrap(), answer.clone());
                std::thread::spawn(move || {
                    let mut buffer = Vec::new();
                    let mut chunk = [0; 4096];
                    loop {
                        match decode(&buffer) {
                            Ok((message, used)) => {
                                buffer.drain(..used);
                                (answer.lock().unwrap())(message, &mut stream);
                                continue;
                            }
                            Err(ProtocolError::Truncated) => {}
                            Err(_) => return,
                        }
                        match stream.read(&mut chunk) {
                            Ok(0) | Err(_) => return,
                            Ok(count) => buffer.extend_from_slice(&chunk[..count]),
                        }
                    }
                });
            }
        });
        StandIn { _dir: dir, path }
    }

    fn link(&self) -> Arc<HostLink> {
        Arc::new(HostLink::connect(&self.path, std::process::id(), Instant::now() + LIMIT).expect("a link"))
    }
}

fn reply(stream: &mut UnixStream, message: &Message) {
    stream.write_all(&encode(message).unwrap()).unwrap();
}

fn hello(stream: &mut UnixStream) {
    reply(stream, &Message::HostHello { protocol: PROTOCOL, connection: 1 });
}

// Bug caught: a host that is stuck told as a fault of the shell, and a start that waits without a bound.
#[test]
fn a_host_that_never_answers_a_spawn_is_the_hosts_fault_at_the_deadline() {
    let mute = StandIn::start(|message, stream| {
        if matches!(message, Message::Hello { .. }) {
            hello(stream);
        }
    });
    let folder = Folder::new();
    let mut quick = config("/bin/sh", folder.path(), &mute.link());
    let started = Instant::now();
    quick.deadline = Some(started + Duration::from_millis(500));
    let verdict = session(quick).map(|_| ());
    assert!(matches!(verdict, Err(StartError::Host { .. })), "{verdict:?}");
    assert!(started.elapsed() < Duration::from_secs(3), "{:?} for a deadline of 500 ms", started.elapsed());
}

// Bugs caught: a wrong reason in the notice; "too many terminals" as an unknown fault; a folder that stopped working
// because its name is not UTF-8.
#[test]
fn each_reason_a_shell_did_not_start_reaches_the_caller() {
    let host = Host::start();
    let folder = Folder::new();
    let link = host.link();
    let kind = |shell: &str| match session(config(shell, folder.path(), &link)) {
        Err(StartError::Shell { program, kind }) => {
            assert_eq!(program, shell);
            kind
        }
        other => panic!("{shell}: {:?}", other.map(|_| ())),
    };
    let plain = folder.path().join("plain");
    std::fs::write(&plain, "").unwrap();
    assert_eq!(kind(plain.to_str().unwrap()), ErrorKind::PermissionDenied);
    assert_eq!(kind("/nonexistent/shell"), ErrorKind::NotFound);

    let full = StandIn::start(|message, stream| match message {
        Message::Hello { .. } => hello(stream),
        Message::Spawn { session, .. } => {
            reply(stream, &Message::NotStarted { session, reason: NotStartedReason::Limit });
        }
        _ => {}
    });
    let refused = session(config("/bin/sh", folder.path(), &full.link())).map(|_| ());
    assert!(matches!(refused, Err(StartError::Limit)), "{refused:?}");

    // APFS takes no name that is not UTF-8.
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStrExt;
        let odd = folder.path().join(std::ffi::OsStr::from_bytes(b"odd-\xff"));
        std::fs::create_dir(&odd).unwrap();
        let mut in_odd = config("/bin/sh", folder.path(), &link);
        in_odd.folder = odd.clone();
        let shell = session(in_odd).expect("a shell in a folder whose name is not UTF-8");
        run(&shell, "touch here");
        wait_until("the file in that folder", || odd.join("here").exists());
    }
}

// Bug caught: every terminal listed as busy, or a program ended without a question.
#[test]
fn a_hosted_shell_is_idle_front_or_background_as_on_the_direct_path() {
    let host = Host::start();
    let folder = Folder::new();
    let shell = sh(folder.path(), &host.link());
    let probe = shell.foreground_probe();
    let sleep = || Some("sleep".to_string());
    run(&shell, "echo marker-$((6*7))");
    wait_text(&shell, "marker-42");
    assert_eq!((probe.running(), probe.foreground()), (Running::Idle, Foreground::Shell));
    run(&shell, "sleep 33 &");
    wait_until("the job behind", || probe.running() == Running::Background(sleep()));
    assert_eq!(probe.foreground(), Foreground::Shell);
    run(&shell, "sleep 34");
    wait_until("the program in front", || probe.running() == Running::Front(sleep()));
    assert_eq!(probe.foreground(), Foreground::Program(sleep()));
}

// Bug caught: a busy terminal closed without a question, by the answer to an older one.
#[test]
fn a_late_answer_to_an_older_question_answers_no_newer_one() {
    let mut first = None;
    let mut data = Vec::new();
    let slow = StandIn::start(move |message, stream| match message {
        Message::Hello { .. } => hello(stream),
        Message::Spawn { session, .. } => reply(stream, &Message::Spawned { session, shell_pid: 1 }),
        Message::Data { session, .. } => {
            reply(stream, &Message::Attached { session, log_cut: false, size: SIZE, parts: vec![] });
            data.push(stream.try_clone().unwrap());
        }
        Message::AskRunning { session, question } => match first {
            None => first = Some(question),
            Some(question) => reply(stream, &Message::Running { session, question, kind: Running::Idle }),
        },
        _ => {}
    });
    let folder = Folder::new();
    let shell = sh(folder.path(), &slow.link());
    let probe = shell.foreground_probe();
    assert_eq!(probe.running(), Running::Unknown, "no answer");
    assert_eq!(probe.running(), Running::Unknown, "the first question's answer");
}

/// The row of the screen that is exactly `text`.
fn row_of(session: &Session, text: &str) -> Option<usize> {
    let frame = session.frame();
    frame.text.iter().find(|run| run.text.trim_end() == text).map(|run| run.row)
}

// Bug caught: the click on a file name lost for hosted shells.
#[test]
fn a_relative_name_counts_from_the_folder_the_hosted_shell_works_in() {
    let host = Host::start();
    let folder = Folder::new();
    let top = folder.path().canonicalize().unwrap();
    let shell = sh(&top, &host.link());
    // The line is typed before the shell's prompt may be there: the name starts its own row.
    run(&shell, "mkdir sub && cd sub && touch note.txt && printf '\\nnote.txt\\n'");
    let started = Instant::now();
    while row_of(&shell, "note.txt").is_none() {
        assert!(started.elapsed() < LIMIT, "no row is the name alone:\n{}", screen(&shell));
        std::thread::sleep(Duration::from_millis(10));
    }
    let name = shell.file_name_at(row_of(&shell, "note.txt").unwrap(), 0).expect("a file name");
    let found = shell.foreground_probe().file(&name, top.clone());
    assert_eq!(found, Some(top.join("sub/note.txt")), "screen:\n{}", screen(&shell));
}

fn wait_pixels(shell: &Session, expected: &str) {
    run(shell, &format!("clear; {}", child_command("winsize", "none")));
    wait_text(shell, expected);
}

// Bugs caught: the contract's terminal entry without a pid; a hosted shell with another cell size or other variables than a direct one.
#[test]
fn a_hosted_shell_has_its_pid_its_cell_size_and_its_own_variables() {
    let host = Host::start();
    let folder = Folder::new();
    let link = host.link();
    let mut own = config("/bin/sh", folder.path(), &link);
    own.env.push(("SIMPLE_IDE_ONLY_HERE".into(), "yes".into()));
    let first = session(own).expect("sh starts");
    let second = sh(folder.path(), &link);
    run(&first, "echo pid[$$] has[$SIMPLE_IDE_ONLY_HERE]");
    wait_text(&first, "has[yes]");
    let pid = pid_after(&screen(&first), "pid").expect("the shell prints its pid");
    assert_eq!(first.shell_pid(), Some(pid));
    run(&second, "echo has[$SIMPLE_IDE_ONLY_HERE] done-$((1+1))");
    wait_text(&second, "has[] done-2");

    wait_pixels(&first, "px=[640x408]");
    first.resize(Size { cols: 100, lines: 30, cell_width: 8, cell_height: 17 });
    wait_until("the new size", || first.frame().cols == 100);
    std::thread::sleep(Duration::from_millis(200));
    wait_pixels(&first, "px=[800x510]");

    let (_adopted, list) =
        HostLink::adopt(host.runtime.path(), &socket_name(&host), std::process::id(), Instant::now() + LIMIT, &|| true)
            .expect("the host is adopted");
    assert_eq!(list.iter().find(|info| info.shell_pid == pid).map(|info| info.shell_pid), Some(pid));
}

// Bug caught: a new shell whose program waits for an answer gets none, or two.
#[test]
fn the_first_output_of_a_hosted_shell_is_shown_and_its_query_answered_once() {
    let host = Host::start();
    let folder = Folder::new();
    let asks = folder.script(
        "asks",
        "stty raw -echo min 0 time 10\nprintf 'first\\r\\n\\033[6n'\nreply=$(cat)\n\
         printf 'replies=%s\\r\\n' \"$(printf %s \"$reply\" | tr -cd R | wc -c)\"\nexec sleep 30",
    );
    let shell = session(config(&asks, folder.path(), &host.link())).expect("the script starts");
    wait_text(&shell, "replies=");
    let text = screen(&shell);
    assert!(text.contains("first"), "{text}");
    assert!(text.contains("replies=1"), "{text}");
}
