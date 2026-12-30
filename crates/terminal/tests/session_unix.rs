//! Real `/bin/sh` in a PTY (unix only): start folder, output, keys, resize, exit, failure, ending.
#![cfg(unix)]

use std::io::Read as _;
use std::os::fd::AsRawFd as _;
use std::path::Path;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

mod host_common;
mod temp_home;

use host_common::pid_alive;
use temp_home::temp_home_env;
use terminal::{Foreground, Key, Modifiers, Opener, Palette, Rgb, Session, SessionConfig, SessionEvent, Size};

const LIMIT: Duration = Duration::from_secs(5);

fn config(shell: &str, folder: &Path) -> SessionConfig {
    let grey = Rgb(0x80, 0x80, 0x80);
    SessionConfig {
        shell: shell.into(),
        folder: folder.into(),
        size: Size { cols: 80, lines: 24, cell_width: 8, cell_height: 17 },
        palette: Palette { ansi: [grey; 16], foreground: grey, background: Rgb(0, 0, 0) },
        host: None,
        env: temp_home_env(folder),
        deadline: None,
    }
}

fn start(folder: &Path) -> (Session, Receiver<SessionEvent>) {
    let (tx, rx) = channel();
    let session = Session::start(config("/bin/sh", folder), move |event| {
        let _ = tx.send(event);
    })
    .expect("sh starts");
    (session, rx)
}

fn screen_text(session: &Session) -> String {
    session.frame().text.iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join("\n")
}

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < LIMIT, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn wait_for_text(session: &Session, needle: &str) {
    let started = Instant::now();
    while !screen_text(session).contains(needle) {
        assert!(started.elapsed() < LIMIT, "timed out waiting for {needle}: {:?}", screen_text(session));
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn run(session: &Session, command: &str) {
    session.write(format!("{command}\n").into_bytes());
}

#[test]
fn ctrl_c_interrupts_a_running_program() {
    let dir = tempfile::tempdir().unwrap();
    let (session, _rx) = start(dir.path());
    run(&session, "sleep 100");
    std::thread::sleep(Duration::from_millis(300));
    assert!(session.send_key(&Key::Char('c'), Modifiers { ctrl: true, ..Modifiers::default() }));
    run(&session, "echo back-$((1+1))");
    wait_for_text(&session, "back-2");
}

#[test]
fn a_paste_is_typed_text_that_runs_only_with_enter() {
    let dir = tempfile::tempdir().unwrap();
    let (session, _rx) = start(dir.path());
    session.paste("echo pasted-$((2+3))");
    wait_for_text(&session, "echo pasted-$((2+3))");
    assert!(!screen_text(&session).contains("pasted-5"));
    assert!(session.send_key(&Key::Enter, Modifiers::default()));
    wait_for_text(&session, "pasted-5");
}

fn start_program_ignoring_the_hangup(session: &Session, dir: &Path) -> u32 {
    let pid_file = dir.join("pid");
    run(session, &format!("sh -c 'trap \"\" HUP; echo $$ > {}; exec sleep 1000'", pid_file.display()));
    wait_until("the program's pid file", || std::fs::read_to_string(&pid_file).is_ok_and(|s| s.ends_with('\n')));
    std::fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap()
}

#[test]
fn a_program_that_ignores_the_hangup_is_killed_after_two_seconds() {
    let dir = tempfile::tempdir().unwrap();
    let (session, _rx) = start(dir.path());
    let program = start_program_ignoring_the_hangup(&session, dir.path());
    session.end();
    let ended = Instant::now();
    wait_until("the shell and the program to be gone", || session.is_gone() && !pid_alive(program));
    assert!(
        ended.elapsed() >= Duration::from_millis(1500),
        "killed before the hang-up had its time: {:?}",
        ended.elapsed()
    );
    assert!(ended.elapsed() < Duration::from_millis(3000), "took {:?}", ended.elapsed());
}

#[test]
fn ending_with_a_wait_kills_a_program_that_ignores_the_hangup_when_the_wait_is_over() {
    let dir = tempfile::tempdir().unwrap();
    let (session, _rx) = start(dir.path());
    let program = start_program_ignoring_the_hangup(&session, dir.path());
    session.end_blocking(Duration::from_millis(500));
    // No thread of the session is trusted to live on: the program is gone soon after the call returns, long before
    // the two seconds of the thread that `end` starts.
    let returned = Instant::now();
    wait_until("the program to be reaped", || !pid_alive(program));
    assert!(returned.elapsed() < Duration::from_millis(500), "took {:?}", returned.elapsed());
}

fn foreground_is(session: &Session, expected: &Foreground) -> bool {
    session.foreground_probe().foreground() == *expected
}

#[test]
fn a_program_in_front_is_named_by_the_system_and_a_background_job_is_not_in_front() {
    let dir = tempfile::tempdir().unwrap();
    let (session, _rx) = start(dir.path());
    run(&session, "sleep 30 &");
    run(&session, "echo marker-$((6*7))");
    wait_for_text(&session, "marker-42");
    assert_eq!(session.foreground_probe().foreground(), Foreground::Shell);
    run(&session, "sleep 31");
    wait_until("sleep in front", || foreground_is(&session, &Foreground::Program(Some("sleep".into()))));
}

// macOS's `/bin/sh` runs bash or dash in its own place, so a link to it loses its name.
#[cfg(target_os = "linux")]
#[test]
fn a_long_program_name_is_cut_to_the_fifteen_characters_the_system_reports() {
    let dir = tempfile::tempdir().unwrap();
    let long = dir.path().join("abcdefghijklmnopqrst");
    // A link to the shell, not to `sleep` (some systems have one multi-call program for the tools, which then fails
    // under another name) and not a copy (a copy just written can meet another test's fork: "Text file busy").
    std::os::unix::fs::symlink("/bin/sh", &long).unwrap();
    let (session, _rx) = start(dir.path());
    // The `true` keeps the shell from replacing itself with `sleep`, which would change the name.
    run(&session, "./abcdefghijklmnopqrst -c 'sleep 30; true'");
    let named = Foreground::Program(Some("abcdefghijklmno".into()));
    let started = Instant::now();
    loop {
        let seen = session.foreground_probe().foreground();
        if seen == named {
            return;
        }
        assert!(started.elapsed() < LIMIT, "saw {seen:?}; the screen: {}", screen_text(&session));
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_probe_works_from_another_thread_and_after_the_shell_has_ended_the_answer_is_unknown() {
    let dir = tempfile::tempdir().unwrap();
    let (session, _rx) = start(dir.path());
    run(&session, "sleep 32");
    let probe = session.foreground_probe();
    let asked = std::thread::spawn(move || {
        let started = Instant::now();
        while started.elapsed() < LIMIT {
            if probe.foreground() != Foreground::Shell {
                return probe.foreground();
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Foreground::Shell
    });
    let seen = asked.join().unwrap();
    assert!(matches!(seen, Foreground::Program(_)), "{seen:?}");
    session.end();
    wait_until("the shell to be gone", || session.is_gone());
    assert_eq!(session.foreground_probe().foreground(), Foreground::Unknown);
}

#[test]
fn a_frame_between_2026_h_and_l_is_shown_whole_never_half() {
    let dir = tempfile::tempdir().unwrap();
    let (session, _rx) = start(dir.path());
    run(&session, r"printf '\033[?2026hhalf-%s' 1; sleep 0.05; printf 'rest\033[?2026l'; sleep 1");
    wait_until("the whole frame", || {
        let text = screen_text(&session);
        assert!(!text.contains("half-1") || text.contains("half-1rest"), "half a frame was drawn: {text}");
        text.contains("half-1rest")
    });
}

#[test]
fn a_frame_that_never_ends_is_shown_after_the_time_out() {
    let dir = tempfile::tempdir().unwrap();
    let (session, _rx) = start(dir.path());
    run(&session, r"printf '\033[?2026hlate-%s' 1; sleep 3");
    wait_for_text(&session, "late-1");
}

#[test]
fn the_terminal_answers_the_query_for_synchronized_output_as_supported() {
    let dir = tempfile::tempdir().unwrap();
    let (session, _rx) = start(dir.path());
    run(
        &session,
        r"stty -echo -icanon; printf '\033[?2026$p'; r=$(dd bs=1 count=11 2>/dev/null); stty sane; printf 'reply:%s\n' $(printf %s $r | tr '\033' E)",
    );
    wait_for_text(&session, "reply:E[?2026;2$y");
}

// Breaks (bug): the text another part reads is not the end of the terminal's, lacks what scrolled away, or cuts a long
// line in two.
#[test]
fn the_last_lines_are_read_with_those_that_scrolled_away() {
    let folder = tempfile::tempdir().unwrap();
    let (session, _events) = start(folder.path());
    let long = "x".repeat(100);
    session.write(b"PS1=; i=0; while [ $i -lt 60 ]; do i=$((i+1)); echo row$i; done; printf 'x%.0s' $(seq 100); echo; echo end$i\n".to_vec());
    wait_until("the output", || session.reader().last_lines(1).trim() == "end60");
    let text = session.reader().last_lines(40);
    assert!(text.contains("\nrow30\n") && !text.contains("row9\n"), "{text}");
    assert!(text.trim_end().ends_with(&format!("row60\n{long}\nend60")), "{text}");
}

// Bug: a file, pipe or socket that the window's starter left open reaches its shells.
#[test]
fn a_shell_of_the_window_gets_no_descriptor_left_open_to_it() {
    // A process of its own: a shell that another test starts at this moment is born with the pipe.
    if std::env::var_os("ALONE").is_none() {
        let name = "a_shell_of_the_window_gets_no_descriptor_left_open_to_it";
        let mut alone = std::process::Command::new(std::env::current_exe().unwrap());
        let ran = alone.args(["--exact", name]).env("ALONE", "1").output().unwrap();
        let said = String::from_utf8_lossy(&ran.stdout);
        assert!(ran.status.success() && said.contains("1 passed"), "{said}");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (mut reader, writer) = std::io::pipe().unwrap();
    // Above the descriptors a shell takes for itself: dash keeps /dev/tty on 10.
    let writer = rustix::io::fcntl_dupfd_cloexec(writer, 100).unwrap();
    rustix::io::fcntl_setfd(&writer, rustix::io::FdFlags::empty()).unwrap();
    let (session, _rx) = start(dir.path());
    run(&session, &format!("test -e /dev/fd/{}; echo held=$?", writer.as_raw_fd()));
    wait_until("the answer", || ["held=0", "held=1"].iter().any(|line| screen_text(&session).contains(line)));
    assert!(screen_text(&session).contains("held=1"), "the shell holds the pipe: {}", screen_text(&session));
    drop(writer);
    let (tell, told) = channel();
    std::thread::spawn(move || tell.send(reader.read(&mut [0; 1]).unwrap()));
    assert_eq!(told.recv_timeout(LIMIT), Ok(0), "the pipe has no end while the shell lives");
}

// Bug: the end of a terminal whose shell is over signals a group by a number that may be another job's by now.
#[test]
fn a_shell_that_has_ended_is_not_signalled_when_its_terminal_is_closed() {
    let dir = tempfile::tempdir().unwrap();
    let (session, rx) = start(dir.path());
    run(&session, "trap '' HUP; set +m; sleep 30 & echo $! > left; exit");
    while !matches!(rx.recv_timeout(LIMIT).expect("the shell ends"), SessionEvent::Exited) {}
    let left: u32 = std::fs::read_to_string(dir.path().join("left")).unwrap().trim().parse().unwrap();
    assert!(session.is_gone());
    session.end_blocking(Duration::from_secs(3));
    drop(session);
    // Past the kill that follows a hang-up.
    std::thread::sleep(Duration::from_millis(2500));
    let lives = pid_alive(left);
    let _ = std::process::Command::new("kill").args(["-KILL", &left.to_string()]).status();
    assert!(lives, "the group of the ended shell was signalled");
}

// Bug: a shell whose start ends while the window closes outlives it when it ignores the hang-up.
#[test]
fn a_shell_ended_with_no_tab_is_killed_when_the_opener_closes_over_it() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let (script, pid_file) = (dir.path().join("shell"), dir.path().join("pid"));
    let text = format!("#!/bin/sh\ntrap '' HUP\necho $$ > '{}'\nexec sleep 30\n", pid_file.display());
    std::fs::write(&script, text).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let written = move || std::fs::read_to_string(&pid_file).ok().filter(|pid| pid.ends_with('\n'));
    let start = {
        let (folder, written) = (dir.path().to_path_buf(), written.clone());
        move |(): (), _: &dyn Fn() -> bool| {
            let session = Session::start(config(script.to_str().unwrap(), &folder), |_| {}).expect("the shell starts");
            wait_until("the hang-up to be ignored", || written().is_some());
            session
        }
    };
    let opener = Opener::new(start, |session: Session| session.into_gone());
    let _ticket = opener.ask(());
    wait_until("the shell", || written().is_some());
    let pid: u32 = written().unwrap().trim().parse().unwrap();
    opener.close(Instant::now() + Duration::from_millis(200));
    let closed = Instant::now();
    while pid_alive(pid) && closed.elapsed() < Duration::from_millis(500) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!pid_alive(pid), "the shell outlived the close");
}
