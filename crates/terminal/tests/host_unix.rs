//! The terminal host in-process with real `/bin/sh` shells (idle is `host_idle_unix.rs`).
//! Every test starts its own host in a temporary runtime folder and waits only for states that exist after the
//! action (an output-only marker such as `$((1+1))`, a pid gone, a connection closed), each bounded.
#![cfg(unix)]

mod host_common;
mod temp_home;

use std::time::{Duration, Instant};

use temp_home::temp_home_env;
use host_common::{BIG_OUTPUT_LIMIT, Control, Data, Host, LIMIT, own_uid, pid_alive, size, spawn_message, wait_dead};
use terminal::host::HostConfig;
use terminal::Running;
use terminal::protocol::{Message, PROTOCOL, Role};

fn folder() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

/// The lines that are a number alone. macOS's terminal driver writes "\r\r\n" for a newline that finds its output queue
/// full after the "\r" (`ttyoutput` in XNU's `bsd/kern/tty.c`), so a line may end in more than one "\r".
fn digit_lines(text: &str) -> Vec<u64> {
    let lines = text.split('\n').filter_map(|line| line.strip_suffix('\r')).map(|line| line.trim_end_matches('\r'));
    lines.filter(|l| !l.is_empty() && l.bytes().all(|b| b.is_ascii_digit())).map(|l| l.parse().unwrap()).collect()
}

/// Fails with the output's bytes around the first number that is not the next one.
fn assert_counts_up(text: &str, first: u64, last: u64) {
    let numbers = digit_lines(text);
    let Some(at) = (0..numbers.len().max((last + 1 - first) as usize))
        .find(|&i| numbers.get(i) != Some(&(first + i as u64)) || first + i as u64 > last)
    else {
        return;
    };
    let before = if at == 0 { String::new() } else { format!("\n{}\r", numbers[at - 1]) };
    let from = text.find(&before).unwrap_or(0);
    let near: String = text[from..].chars().take(80).collect();
    let (expected, came, count) = (first + at as u64, numbers.get(at), numbers.len());
    panic!("{expected} is expected, {came:?} came, {count} numbers in all; the output there: {near:?}");
}

#[test]
fn a_doubled_carriage_return_is_no_lost_line_and_a_lost_doubled_or_moved_number_is_seen() {
    assert_counts_up("x\r\n1\r\n2\r\r\n3\r\n", 1, 3);
    for wrong in ["1\r\n3\r\n", "1\r\n2\r\n2\r\n3\r\n", "1\r\n3\r\n2\r\n", "1\r\n2\r\n", "1\r\n23\r\n", "1\r\n2\r\n3\r\n4\r\n"] {
        assert!(std::panic::catch_unwind(|| assert_counts_up(wrong, 1, 3)).is_err(), "{wrong:?} passed");
    }
}

// Break: a relay that drops or reorders output under a flood (a non-blocking write that gives up on a full socket) is
// a bug. 30000 numbered lines must arrive complete and in order, and typed bytes must reach the shell.
#[test]
fn bytes_typed_through_a_data_connection_reach_the_shell_and_a_flood_returns_whole() {
    let host = Host::start();
    let dir = folder();
    let mut control = Control::open(&host, Role::Open);
    control.spawn(1, dir.path(), temp_home_env(dir.path()));
    control.shell_pid(&host, 1);
    let mut data = Data::attach(&host, 1);
    let out = data.run("echo typed-$((20+22))", "typed-42");
    assert!(out.contains("typed-42"));
    // The empty line first: the prompt after `typed-42` may come after this command's echo and would share a line with 1.
    let out = data.run("echo; seq 1 30000; echo done-$((1+1))", "done-2");
    assert_counts_up(&out, 1, 30000);
}

// Break: a seam at the join of the kept log and live output (a chunk in both, or one in neither) is a bug; so is a
// prefix that is missing or comes after the log; so is `log_cut` not set once the log dropped its oldest output.
#[test]
fn an_attach_after_more_output_than_the_log_keeps_gets_prefix_then_log_then_live_in_order() {
    let host = Host::start();
    let dir = folder();
    let mut control = Control::open(&host, Role::Open);
    control.spawn(1, dir.path(), temp_home_env(dir.path()));
    control.shell_pid(&host, 1);
    let mut first = Data::attach(&host, 1);
    first.run_within("printf '\\033[?1004h'; seq 1 900000; echo end-$((1+1))", "end-2", BIG_OUTPUT_LIMIT);
    drop(first);
    let mut second = Data::attach(&host, 1);
    assert!(second.log_cut(), "6.8 MB went through a 4 MB log: {:?}", second.attached);
    second.send("echo live-$((3+4))\n");
    second.read_until("live-7\r", LIMIT);
    let text = String::from_utf8_lossy(&second.seen).into_owned();
    assert!(text.starts_with('\x1b'), "the mode prefix comes first: {:?}", &text[..text.len().min(40)]);
    assert!(text.as_bytes()[..128].windows(4).any(|w| w == b"1004"), "the prefix restores focus events (1004)");
    let end_at = text.find("end-2\r").expect("the kept log reaches the last line");
    let live_at = text.find("live-7\r").expect("live output follows");
    assert!(end_at < live_at);
    assert_eq!(text.matches("end-2\r").count(), 1, "no duplicate at the join");
    assert_eq!(text.matches("live-7\r").count(), 1);
    let numbers = digit_lines(&text[..end_at]);
    let kept = &numbers[1..]; // the first kept line may be cut in two
    assert!(kept.len() > 100_000, "a 4 MB log keeps far more than this");
    assert!(kept[0] > 1, "the oldest output is gone");
    assert_eq!(*kept.last().unwrap(), 900_000);
    assert!(kept.windows(2).all(|w| w[1] == w[0] + 1), "a gap or a duplicate inside the replay");
}

// Break: `log_cut` always set (or the log not kept at all while no client is attached) is a bug; a short session
// replays whole.
#[test]
fn an_attach_to_a_short_session_replays_everything_and_reports_no_cut() {
    let host = Host::start();
    let dir = folder();
    let mut control = Control::open(&host, Role::Open);
    control.spawn(1, dir.path(), temp_home_env(dir.path()));
    control.shell_pid(&host, 1);
    let mut first = Data::attach(&host, 1);
    first.run("echo small-$((2+3))", "small-5");
    drop(first);
    let mut second = Data::attach(&host, 1);
    assert!(!second.log_cut());
    second.read_until("small-5\r", LIMIT);
    assert_eq!(String::from_utf8_lossy(&second.seen).matches("small-5\r").count(), 1);
}

// Break: a `Take` that starts a new shell (new pid, empty history) instead of moving the old one is a bug, and so
// is one that ends the shells because the first window's control connection dropped.
#[test]
fn a_second_client_takes_the_same_sessions_and_the_same_shell() {
    let host = Host::start();
    let dir = folder();
    let mut first = Control::open(&host, Role::Open);
    first.spawn(1, dir.path(), temp_home_env(dir.path()));
    first.spawn(2, dir.path(), temp_home_env(dir.path()));
    let pid1 = first.shell_pid(&host, 1);
    let pid2 = first.shell_pid(&host, 2);
    let mut data = Data::attach(&host, 1);
    assert_eq!(data.echo_pid("before"), pid1);
    let mut second = Control::open(&host, Role::Attach);
    second.send(&Message::Take);
    let list = second.wait_for("Sessions", |m| if let Message::Sessions(list) = m { Some(list.clone()) } else { None });
    host.owner.set(second.connection);
    drop(data);
    drop(first);
    assert!(host.still_running_after(Duration::from_millis(700)), "the shells outlive the window they were taken from");
    let ids: Vec<(u32, u32)> = list.iter().map(|s| (s.id, s.shell_pid)).collect();
    assert_eq!(ids.len(), 2);
    assert!(ids.contains(&(1, pid1)) && ids.contains(&(2, pid2)), "{ids:?}");
    let mut data = Data::attach(&host, 1);
    let replay = String::from_utf8_lossy(&data.read_until("before-2", LIMIT)).into_owned();
    assert!(replay.contains(&format!("before[{pid1}]")), "the old history is replayed: {replay:?}");
    assert_eq!(data.echo_pid("after"), pid1, "the same shell answers");
}

// Break: the default mode leaving shells alive after the window's control connection dropped is a bug.
#[test]
fn a_lost_control_connection_ends_every_shell_by_default_and_the_host_exits() {
    let host = Host::start();
    let dir = folder();
    let mut control = Control::open(&host, Role::Open);
    control.spawn(1, dir.path(), temp_home_env(dir.path()));
    let pid = control.shell_pid(&host, 1);
    drop(control);
    assert!(wait_dead(pid, Duration::from_secs(6)), "the shell outlived the lost control connection");
    assert!(host.finished_within(Duration::from_secs(6)), "no shell and no window: the host exits");
}

// Break: orphan mode that ends the shells anyway, or a kept shell nobody can attach to again.
#[test]
fn with_orphan_config_a_lost_control_connection_keeps_the_shells_running_for_a_new_window() {
    let host = Host::start_with(|c: &mut HostConfig| c.orphan = Some(Duration::from_secs(600)));
    let dir = folder();
    let mut control = Control::open(&host, Role::Open);
    control.spawn(1, dir.path(), temp_home_env(dir.path()));
    let pid = control.shell_pid(&host, 1);
    drop(control);
    assert!(host.still_running_after(Duration::from_millis(1500)), "the host stays while a shell runs");
    assert!(pid_alive(pid), "the shell runs on");
    let mut again = Control::open(&host, Role::Attach);
    assert_eq!(again.sessions().iter().map(|s| (s.id, s.shell_pid)).collect::<Vec<_>>(), vec![(1, pid)]);
    // `Attach` alone changes nothing: a data connection needs the owner's number, which `Take` gives.
    again.send(&Message::Take);
    again.wait_for("Sessions", |m| matches!(m, Message::Sessions(_)).then_some(()));
    host.owner.set(again.connection);
    let mut data = Data::attach(&host, 1);
    data.run("echo orphan-$((1+1))", "orphan-2");
}

// Break: a host that outlives its window's stop request, or a handler that signals the test binary: the
// shell and its foreground program are both gone when `run` returns (within 2 s).
#[test]
fn a_requested_stop_ends_the_shells_and_their_programs_and_run_returns_within_two_seconds() {
    let host = Host::start();
    let dir = folder();
    let mut control = Control::open(&host, Role::Open);
    control.spawn(1, dir.path(), temp_home_env(dir.path()));
    let shell = control.shell_pid(&host, 1);
    let mut data = Data::attach(&host, 1);
    let child = data.start_sleeper("kid");
    host.track(child);
    assert!(pid_alive(shell) && pid_alive(child));
    let asked = Instant::now();
    host.stop.request();
    assert!(host.finished_within(Duration::from_secs(2)), "run did not return within 2 s of the stop");
    assert!(asked.elapsed() < Duration::from_millis(2500));
    assert!(wait_dead(shell, Duration::from_secs(1)), "the shell is still alive");
    assert!(wait_dead(child, Duration::from_secs(1)), "its program is still alive");
    assert!(std::process::id() > 0, "the test process is still here: no signal reached it");
}

// Break: a newer app talking to an older host with undefined behaviour; the host names its own version and closes.
#[test]
fn a_hello_of_another_protocol_is_answered_with_the_hosts_version_and_closed() {
    let host = Host::start();
    let mut control = Control::raw(host.connect());
    control.send(&Message::Hello { protocol: PROTOCOL + 1, role: Role::Open });
    let answer = control.next();
    assert!(matches!(answer, Some(Message::HostHello { protocol: PROTOCOL, .. })), "{answer:?}");
    assert!(control.closed_by_host());
    let mut fine = Control::open(&host, Role::Inspect);
    assert!(fine.sessions().is_empty(), "the host serves on");
}

// Break: a socket usable by another account: a peer whose user id is not the expected one gets no answer.
#[test]
fn a_peer_of_another_user_is_refused() {
    let wrong = own_uid() + 1;
    let host = Host::start_with(|c: &mut HostConfig| c.peer_uid = Some(wrong));
    let mut stranger = Control::raw(host.connect());
    stranger.try_send(&Message::Hello { protocol: PROTOCOL, role: Role::Open });
    assert!(stranger.closed_by_host(), "a refused peer's connection is closed");
}

// Break: `Running` reading a stale or wrong group (the restart question reads it).
#[test]
fn running_names_the_program_in_front_of_the_shell_and_sessions_lists_live_ids_and_pids() {
    let host = Host::start();
    let dir = folder();
    let canonical = dir.path().canonicalize().unwrap();
    let mut control = Control::open(&host, Role::Open);
    control.spawn(1, &canonical, temp_home_env(&canonical));
    control.spawn(2, &canonical, temp_home_env(&canonical));
    let mut data = Data::attach(&host, 1);
    let own = data.echo_pid("who");
    let mut list = control.sessions();
    list.sort_by_key(|s| s.id);
    assert_eq!(list.iter().map(|s| s.id).collect::<Vec<_>>(), vec![1, 2]);
    assert_eq!(list[0].shell_pid, own);
    assert_ne!(list[0].shell_pid, list[1].shell_pid);
    assert_eq!(list[0].folder, canonical.to_str().unwrap().as_bytes());
    host.track(list[0].shell_pid);
    host.track(list[1].shell_pid);
    let mut question = 0;
    let mut running = |control: &mut Control, want: Running| {
        let started = Instant::now();
        loop {
            question += 1;
            control.send(&Message::AskRunning { session: 1, question });
            let kind = control.wait_for("Running", |m| match m {
                Message::Running { session: 1, question: q, kind } if *q == question => Some(kind.clone()),
                _ => None,
            });
            if kind == want {
                return;
            }
            assert!(started.elapsed() < LIMIT, "running stays {kind:?}, wanted {want:?}");
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    running(&mut control, Running::Idle);
    data.send("sleep 1000\n");
    running(&mut control, Running::Front(Some("sleep".into())));
    data.send("\x03");
    running(&mut control, Running::Idle);
}

// Break: a Resize that never reaches the pseudo terminal (the shell keeps 80x24).
#[test]
fn a_resize_reaches_the_shell() {
    let host = Host::start();
    let dir = folder();
    let mut control = Control::open(&host, Role::Open);
    control.spawn(1, dir.path(), temp_home_env(dir.path()));
    control.shell_pid(&host, 1);
    let mut data = Data::attach(&host, 1);
    control.send(&Message::Resize { session: 1, size: size(100, 30) });
    let started = Instant::now();
    loop {
        // `stty size` prints "<rows> <cols>"; the control message has no acknowledgement, so ask again until it shows.
        let out = data.run("stty size; echo sz-$((1+1))", "sz-2");
        if out.contains("30 100\r") {
            break;
        }
        assert!(started.elapsed() < LIMIT, "the shell still reports {out:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

// Break: End of one session ending nothing, or everything: the shell and its child go within 2 s, the other session
// and the list stay.
#[test]
fn end_of_one_session_ends_that_shell_and_its_child_and_leaves_the_others() {
    let host = Host::start();
    let dir = folder();
    let mut control = Control::open(&host, Role::Open);
    control.spawn(1, dir.path(), temp_home_env(dir.path()));
    control.spawn(2, dir.path(), temp_home_env(dir.path()));
    let shell = control.shell_pid(&host, 1);
    control.shell_pid(&host, 2);
    let mut one = Data::attach(&host, 1);
    let mut two = Data::attach(&host, 2);
    let child = one.start_sleeper("kid");
    host.track(child);
    control.send(&Message::End { session: 1 });
    control.wait_for("Exited", |m| matches!(m, Message::Exited { session: 1, .. }).then_some(()));
    assert!(wait_dead(shell, Duration::from_secs(2)), "the shell is still alive");
    assert!(wait_dead(child, Duration::from_secs(2)), "its child is still alive");
    assert_eq!(control.sessions().iter().map(|s| s.id).collect::<Vec<_>>(), vec![2]);
    two.run("echo other-$((1+1))", "other-2");
}

// Break: one bad Spawn (a missing shell) ending the window's other sessions or the control connection.
#[test]
fn a_spawn_that_fails_leaves_the_other_sessions_relaying() {
    let host = Host::start();
    let dir = folder();
    let mut control = Control::open(&host, Role::Open);
    control.spawn(1, dir.path(), temp_home_env(dir.path()));
    control.shell_pid(&host, 1);
    let mut data = Data::attach(&host, 1);
    control.send(&spawn_message(2, "/nonexistent/no-such-shell", dir.path(), temp_home_env(dir.path())));
    let ids: Vec<u32> = control.sessions().iter().map(|s| s.id).collect();
    assert_eq!(ids, vec![1], "the failed session is not listed, the control connection serves on");
    data.run("echo still-$((1+1))", "still-2");
}

// Break: a malformed frame on one connection ending every shell of the window: the offending connection is
// closed, the first window keeps relaying; a connection that opens with garbage is closed too.
#[test]
fn a_malformed_frame_closes_only_its_connection() {
    let host = Host::start();
    let dir = folder();
    let mut control = Control::open(&host, Role::Open);
    control.spawn(1, dir.path(), temp_home_env(dir.path()));
    control.shell_pid(&host, 1);
    let mut data = Data::attach(&host, 1);
    let mut bad = Control::open(&host, Role::Inspect);
    bad.send_bytes(&[5, 0, 0, 0, 0xEE, 1, 2, 3, 4]);
    assert!(bad.closed_by_host(), "the connection that sent garbage is closed");
    let mut first_frame_bad = Control::raw(host.connect());
    first_frame_bad.send_bytes(&[0xFF, 0xFF, 0xFF, 0x7F, 1, 2, 3]);
    assert!(first_frame_bad.closed_by_host());
    data.run("echo alive-$((1+1))", "alive-2");
    assert_eq!(control.sessions().len(), 1);
}

// Break: a dropped data connection taking the other sessions down.
#[test]
fn a_dropped_data_connection_leaves_the_other_sessions_relaying() {
    let host = Host::start();
    let dir = folder();
    let mut control = Control::open(&host, Role::Open);
    control.spawn(1, dir.path(), temp_home_env(dir.path()));
    control.spawn(2, dir.path(), temp_home_env(dir.path()));
    control.shell_pid(&host, 1);
    control.shell_pid(&host, 2);
    let one = Data::attach(&host, 1);
    let mut two = Data::attach(&host, 2);
    drop(one);
    two.run("echo second-$((1+1))", "second-2");
    assert!(control.sessions().iter().any(|s| s.id == 2));
}

// Break: a host that exits under an attached window when its last shell ended, or one that stays for ever once the
// window is gone and no shell is left.
#[test]
fn the_host_exits_with_its_last_shell_and_no_window_and_not_before() {
    let host = Host::start();
    let dir = folder();
    let mut control = Control::open(&host, Role::Open);
    control.spawn(1, dir.path(), temp_home_env(dir.path()));
    control.shell_pid(&host, 1);
    let mut data = Data::attach(&host, 1);
    data.send("exit\n");
    control.wait_for("Exited", |m| matches!(m, Message::Exited { session: 1, .. }).then_some(()));
    assert!(host.still_running_after(Duration::from_millis(800)), "the window is still attached");
    assert!(control.sessions().is_empty());
    drop(data);
    drop(control);
    assert!(host.finished_within(Duration::from_secs(5)), "no shell and no window: the host exits");
}

/// `run`'s answer for `runtime`; a host that listens there instead is stopped.
fn refusal(runtime: std::path::PathBuf) -> Result<(), terminal::host::HostError> {
    let config = HostConfig::new(runtime);
    let stop = config.stop.clone();
    let (tx, done) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(terminal::host::run(config)));
    done.recv_timeout(LIMIT).unwrap_or_else(|_| {
        stop.request();
        done.recv_timeout(LIMIT).expect("the host stops when asked")
    })
}

// Break: a socket where another user can reach it: a folder others can enter, a link someone could retarget,
// a path that means another folder from another working directory.
#[test]
fn a_runtime_folder_that_is_not_private_is_refused_and_gets_no_socket() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let root = tempfile::tempdir().unwrap();
    let make = |name: &str, mode: u32| {
        let path = root.path().join(name);
        std::fs::create_dir(&path).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        path
    };
    let private = make("private", 0o700);
    let open = make("open", 0o755);
    let link = root.path().join("link");
    symlink(&private, &link).unwrap();
    let up: std::path::PathBuf = std::env::current_dir().unwrap().components().skip(1).map(|_| "..").collect();
    let relative = up.join(private.strip_prefix("/").unwrap());
    for runtime in [relative, root.path().join("missing"), open.clone(), link] {
        let got = refusal(runtime.clone());
        assert!(matches!(got, Err(terminal::host::HostError::Runtime(_))), "{}: {got:?}", runtime.display());
    }
    for folder in [&private, &open] {
        assert_eq!(std::fs::read_dir(folder).unwrap().count(), 0, "a socket in {}", folder.display());
    }
}
