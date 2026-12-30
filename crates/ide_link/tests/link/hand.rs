//! A link's port that goes to another link, as in a restart: it is taken in every moment, and no other program gets it.

use std::net::{Ipv4Addr, TcpListener};
use std::os::fd::AsFd as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use super::*;

/// A link for the folder `name` that shows `<name>.rs`, and a value that is held as long as its threads run.
fn serving(reserved: Reserved, home: &Home, name: &str) -> (Link, Arc<()>) {
    let folder = home.folder.join(name);
    fs::create_dir_all(&folder).unwrap();
    let alive = Arc::new(());
    let held = alive.clone();
    let link = Link::start(reserved, &home.claude, &folder, move |_| {
        let _ = &held;
    });
    let link = link.unwrap();
    link.show(Some(&shown(&format!("{name}.rs"), None)));
    (link, alive)
}

fn until(what: &str, met: impl Fn() -> bool) {
    let started = Instant::now();
    while !met() {
        assert!(started.elapsed() < Duration::from_secs(10), "{what}");
        thread::sleep(Duration::from_millis(10));
    }
}

fn ended(alive: &Arc<()>) {
    until("the threads of the link do not end", || Arc::strong_count(alive) == 1);
}

fn free(port: u16) -> bool {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok()
}

fn taken_over(link: &Link) -> (ide_link::Held, Reserved) {
    let input = link.hand().unwrap().expect("something to give");
    let (held, reserved) = Reserved::handed(input);
    (held, reserved.expect("what was handed reads"))
}

/// The content of the lock file, once it names the folder `name`.
fn announced(claude: &Path, name: &str) -> Value {
    until("no lock file of the new link", || {
        // The folder is not there before the first link has written.
        let files = fs::read_dir(claude.join("ide")).into_iter().flatten().flatten();
        files.filter_map(|file| fs::read_to_string(file.path()).ok()).any(|text| text.contains(&format!("/{name}\"")))
    });
    lock(claude).1
}

/// Watches for a moment in which the port is free; calling the answer ends the watch and tells whether there was one.
fn thief(port: u16) -> impl FnOnce() -> bool {
    let (stop, stolen) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let watch = thread::spawn({
        let (stop, stolen) = (stop.clone(), stolen.clone());
        move || {
            while !stop.load(Ordering::SeqCst) {
                if free(port) {
                    stolen.store(true, Ordering::SeqCst);
                }
                thread::yield_now();
            }
        }
    });
    move || {
        stop.store(true, Ordering::SeqCst);
        watch.join().unwrap();
        stolen.load(Ordering::SeqCst)
    }
}

/// The file a chat that joins now is told of.
fn answered_by(claude: &Path) -> Value {
    next(&mut joined(claude))["params"]["filePath"].take()
}

// Breaks (bug): a restart leaves a moment in which a stranger has the port, a chat loses its link at the second
// restart, or two windows answer by turns.
#[test]
fn a_handed_port_goes_from_link_to_link_and_is_never_free() {
    let home = home();
    let (mut link, mut alive) = serving(Reserved::new().unwrap(), &home, "one");
    let (port, first) = lock(&home.claude);
    let _chat = joined(&home.claude);
    for (before, name) in [("one", "two"), ("two", "three")] {
        let (_, reserved) = taken_over(&link);
        assert_eq!(reserved.port(), port);
        let (next_link, next_alive) = serving(reserved, &home, name);
        for _ in 0..3 {
            assert_eq!(answered_by(&home.claude), format!("{before}.rs"), "while the old link lives");
        }
        assert!(announced(&home.claude, before)["authToken"] == first["authToken"]);

        let was_free = thief(port);
        drop(link);
        ended(&alive);
        let content = announced(&home.claude, name);
        assert_eq!(answered_by(&home.claude), format!("{name}.rs"));
        assert!(!was_free(), "the port was free");
        assert_eq!(lock(&home.claude).0, port);
        assert_eq!((&content["authToken"], &content["pid"]), (&first["authToken"], &first["pid"]));
        match connect(port, Some("wrong")) {
            Err(Error::Http(answer)) => assert_eq!(answer.status(), 401),
            other => panic!("not refused: {other:?}"),
        }
        (link, alive) = (next_link, next_alive);
    }
}

// Breaks (bug): a window that leaves what came unread cannot give it to the window of its own restart.
#[test]
fn a_handed_port_that_was_not_read_goes_on_with_a_copy() {
    let home = home();
    let (link, alive) = serving(Reserved::new().unwrap(), &home, "one");
    let (port, first) = lock(&home.claude);
    let input = link.hand().unwrap().expect("something to give");
    let copy = input.try_clone().unwrap();
    drop(input);
    let was_free = thief(port);
    drop(link);
    ended(&alive);
    let (_held, reserved) = Reserved::handed(copy);
    let (_link, _) = serving(reserved.expect("what was handed reads"), &home, "three");
    assert_eq!(announced(&home.claude, "three")["authToken"], first["authToken"]);
    assert_eq!(answered_by(&home.claude), "three.rs");
    assert!(!was_free(), "the port was free");
}

// Breaks (bug): the old window's end takes a living window's lock file.
#[test]
fn a_link_leaves_the_lock_file_that_another_one_wrote() {
    let home = home();
    let (one, _) = serving(Reserved::new().unwrap(), &home, "one");
    let (_one_held, reserved) = taken_over(&one);
    let (two, _) = serving(reserved, &home, "two");
    let (_two_held, reserved) = taken_over(&two);
    let (_three, _) = serving(reserved, &home, "three");
    drop(two);
    announced(&home.claude, "three");
    drop(one);
    assert_eq!(lock(&home.claude).1["workspaceFolders"][0], home.folder.join("three").to_str().unwrap());
}

// Breaks (bug): the port is free when something fails in the new window.
#[test]
fn a_handed_port_stays_taken_while_it_is_unread_or_does_not_read() {
    let home = home();
    let (link, alive) = serving(Reserved::new().unwrap(), &home, "one");
    let (port, _) = lock(&home.claude);
    let input = link.hand().unwrap().expect("something to give");
    drop(link);
    ended(&alive);
    assert!(!free(port), "unread");
    drop(input);
    until("the port stays taken", || free(port));

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    // A format of a later build.
    let (_end, input) = local_link::os::pair_with(b"\x09token", listener.as_fd()).unwrap();
    drop(listener);
    let (held, reserved) = Reserved::handed(input);
    assert!(reserved.is_err());
    assert!(!free(port), "not read");
    drop(held);
    until("the port stays taken", || free(port));
}

// Breaks (bug): a window that does not close, or a lock file removed under a living window.
#[test]
fn a_link_dropped_while_it_waits_ends_and_leaves_the_old_one() {
    let home = home();
    let (_first, _) = serving(Reserved::new().unwrap(), &home, "one");
    let (held, reserved) = taken_over(&_first);
    let (second, alive) = serving(reserved, &home, "two");
    drop(second);
    drop(held);
    ended(&alive);
    announced(&home.claude, "one");
    assert_eq!(answered_by(&home.claude), "one.rs");
}

// Breaks (bug): a link whose old window was killed never serves.
#[test]
fn a_link_serves_when_the_stream_ends_without_the_old_link_being_dropped() {
    let home = home();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let (end, input) = local_link::os::pair_with(b"\x01theoldtoken", listener.as_fd()).unwrap();
    drop(listener);
    let (_held, reserved) = Reserved::handed(input);
    let (_link, _) = serving(reserved.unwrap(), &home, "two");
    drop(end);
    assert_eq!(announced(&home.claude, "two")["authToken"], "theoldtoken");
    assert_eq!(answered_by(&home.claude), "two.rs");
}

/// Set in the process that stands for the new window.
#[cfg(target_os = "linux")]
const NEW_WINDOW: &str = "IDE_LINK_TEST_NEW_WINDOW";

#[cfg(target_os = "linux")]
fn sockets() -> Vec<String> {
    let descriptors = fs::read_dir("/proc/self/fd").unwrap().flatten();
    let targets = descriptors.filter_map(|one| fs::read_link(one.path()).ok());
    targets.map(|target| target.display().to_string()).filter(|target| target.starts_with("socket:")).collect()
}

/// What a program started now has open, with the standard input passed on as it is; it has none of the sockets that
/// this process made since `before`.
#[cfg(target_os = "linux")]
fn started_program_gets_no_socket(before: &[String]) -> String {
    let made: Vec<String> = sockets().into_iter().filter(|socket| !before.contains(socket)).collect();
    assert!(!made.is_empty(), "nothing to look for");
    let listed = std::process::Command::new("ls")
        .args(["-l", "/proc/self/fd/"])
        .stdin(std::process::Stdio::inherit())
        .output()
        .unwrap();
    let listed = String::from_utf8(listed.stdout).unwrap();
    for socket in made {
        assert!(!listed.contains(&socket), "{socket} is passed on:\n{listed}");
    }
    listed
}

// Breaks (bug): a program started by a window holds the port after the window, or hides from the new window that the
// old one has ended.
#[cfg(target_os = "linux")]
#[test]
fn a_started_program_gets_neither_the_port_nor_the_streams() {
    let mut before = sockets();
    let home = home();
    if std::env::var_os(NEW_WINDOW).is_some() {
        let came = fs::read_link("/proc/self/fd/0").unwrap().display().to_string();
        before.retain(|socket| *socket != came);
        let input = local_link::os::take_standard_input().unwrap().expect("a standard input");
        let (_held, reserved) = Reserved::handed(input.into());
        let (_link, _) = serving(reserved.expect("what was handed reads"), &home, "two");
        let listed = started_program_gets_no_socket(&before);
        assert!(listed.contains(" 0 -> /dev/null"), "{listed}");
        return;
    }
    let (link, _) = serving(Reserved::new().unwrap(), &home, "one");
    let input = link.hand().unwrap().expect("something to give");
    started_program_gets_no_socket(&before);
    let new_window = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "hand::a_started_program_gets_neither_the_port_nor_the_streams", "--nocapture"])
        .env(NEW_WINDOW, "1")
        .stdin(std::process::Stdio::from(input))
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&new_window.stdout).into_owned() + &String::from_utf8_lossy(&new_window.stderr);
    assert!(new_window.status.success() && said.contains("1 passed"), "{said}");
}

/// Set, to Claude Code's folder, in a process that can write no byte into a file.
#[cfg(target_os = "linux")]
const FULL_DISK: &str = "IDE_LINK_TEST_FULL_DISK";

// Breaks (bug): a cut lock file stays in the list of `/ide`.
#[cfg(target_os = "linux")]
#[test]
fn a_lock_file_that_was_not_written_whole_does_not_stay() {
    if let Some(claude) = std::env::var_os(FULL_DISK) {
        let claude = std::path::PathBuf::from(claude);
        let link = Link::start(Reserved::new().unwrap(), &claude, &claude, |_| {});
        assert!(link.is_err(), "the write did not fail");
        assert_eq!(fs::read_dir(claude.join("ide")).unwrap().count(), 0);
        return;
    }
    let home = home();
    let output = std::process::Command::new("sh")
        .args(["-c", "trap '' XFSZ; ulimit -f 0; exec \"$0\" \"$@\""])
        .arg(std::env::current_exe().unwrap())
        .args(["--exact", "hand::a_lock_file_that_was_not_written_whole_does_not_stay", "--nocapture"])
        .env(FULL_DISK, &home.claude)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stdout).into_owned() + &String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success() && said.contains("1 passed"), "{said}");
}
