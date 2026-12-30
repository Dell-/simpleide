//! A window takes a running terminal over (`adopt`, `Session::attach`). Its screen is back, and the
//! program gets no byte and the window no event for what was printed before. Each program is a script of the test's
//! own, with the test's folder as its HOME.
#![cfg(unix)]

mod host_common;
mod temp_home;

use std::io::Read;
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

use host_common::owner::{Folder, ids, many, raw_data, read_attached, read_to, wait_blocked, wait_reaped, wait_until};
use host_common::replay::*;
use host_common::{Control, Host, LIMIT, find, size};
use terminal::SessionEvent;
use terminal::protocol::{Message, Role, decode};

/// Long enough for an answer or an event that should not be there to arrive.
const QUIET: Duration = Duration::from_millis(500);

/// A script that records what is typed into it in `got`, prints `before`, and prints `after` once `go` is there.
fn recorder(folder: &Folder, before: &str, after: &str) -> String {
    let body = format!(
        "stty raw -echo\n: >got\ncat </dev/tty >>got &\n{before}\n\
         while [ ! -e go ]; do sleep 0.02; done\n{after}\nwait"
    );
    folder.script("recorder", &body)
}

/// The script runs in session 1 of a former window that answers nothing, and the host has kept `marker`.
fn kept(script: impl Fn(&Folder) -> String, marker: &[u8]) -> (Host, Folder, Control) {
    let host = Host::start();
    let folder = Folder::new();
    let mut former = Control::open(&host, Role::Open);
    let shell = script(&folder);
    former.start_script(&host, 1, &folder, &shell);
    wait_kept(&host, &former, 1, marker);
    (host, folder, former)
}

/// One answer to `ESC[6n`: `ESC [ row ; column R` and nothing else.
fn is_one_cursor_report(bytes: &[u8]) -> bool {
    let number = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    std::str::from_utf8(bytes)
        .ok()
        .and_then(|text| text.strip_prefix("\x1b[")?.strip_suffix('R')?.split_once(';'))
        .is_some_and(|(row, column)| number(row) && number(column))
}

/// `go` makes the program ask where the cursor is (the live half of a query, or a whole one): exactly one answer
/// comes after what `got` held before.
fn one_live_answer(folder: &Folder, held: usize) {
    folder.touch("go");
    wait_until("the answer to the live query", || folder.read("got")[held..].ends_with(b"R"));
    std::thread::sleep(QUIET);
    let typed = folder.read("got")[held..].to_vec();
    assert!(is_one_cursor_report(&typed), "typed into the program: {:?}", String::from_utf8_lossy(&typed));
}

const THREE_QUERIES: &str = "printf '\\033[c\\033[6n\\033]11;?\\033\\\\'";

// Bug: the replay is given to the loop, or parsed by an emulator whose listener already answers: a restart types the
// old answers into Claude Code, an editor or a prompt.
#[test]
fn a_query_answered_before_the_restart_is_not_answered_again() {
    let host = Host::start();
    let folder = Folder::new();
    let shell = recorder(&folder, &format!("{THREE_QUERIES}\nprintf 'asked\\r\\n'"), "printf '\\033[6n'");
    let former = start_window(&host, &folder, &shell, size(80, 24));
    let answered = || {
        let got = folder.read("got");
        [&b"\x1b[?"[..], b"R", b"rgb:"].iter().all(|answer| find(&got, answer).is_some()) && got.ends_with(b"\x1b\\")
    };
    wait_until("the three answers of the first window", answered);
    wait_shows(&former, "asked");
    let held = folder.read("got").len();

    let (link, _) = adopt(&host);
    wait_until("the first window to hear it is taken", || former.taken());
    drop(former);
    let (session, _events) = attach(&link, 1);
    assert!(shows(&session, "asked"), "the kept output is on the screen: {:?}", rows(&session));
    std::thread::sleep(QUIET);
    assert_eq!(folder.read("got").len(), held, "{:?}", String::from_utf8_lossy(&folder.read("got")[held..]));
    one_live_answer(&folder, held);
}

// Bug: after a cut the replay goes another way (through the loop, or muted only for its first part), so the queries
// of a long session are answered again; `log_cut` is lost on the way to the window.
#[test]
fn after_a_cut_log_the_kept_queries_are_not_answered() {
    let script = |folder: &Folder| {
        let before = format!("{FLOOD}\n{THREE_QUERIES}\nprintf 'asked\\r\\n'");
        recorder(folder, &before, "printf '\\033[6n'")
    };
    let (host, folder, _former) = kept(script, b"asked\r\n");
    let (link, list) = adopt(&host);
    assert!(list[0].log_cut, "5.5 MB went through a 4 MB ring");
    let (session, _events) = attach(&link, 1);
    assert!(session.log_cut());
    assert!(shows(&session, "asked"), "{:?}", rows(&session));
    std::thread::sleep(QUIET);
    assert_eq!(folder.read("got"), b"", "the program received a byte for the replay");
    one_live_answer(&folder, 0);
}

// Bug: the replay's parser is dropped with the unfinished sequence in it, so the loop's parser gets the sequence's end
// alone: the query is never answered and its last letter is printed. Or the whole is handled twice: two answers.
#[test]
fn a_query_cut_by_the_attach_is_answered_once_and_leaves_no_stray_text() {
    let script = |folder: &Folder| recorder(folder, "printf 'part:\\033[6'", "printf 'n'");
    let (host, folder, _former) = kept(script, b"part:\x1b[6");
    let (link, _) = adopt(&host);
    let (session, _events) = attach(&link, 1);
    assert_eq!(rows(&session)[0], "part:");
    assert_eq!(folder.read("got"), b"");
    one_live_answer(&folder, 0);
    assert_eq!(rows(&session)[0], "part:", "the end of the sequence was printed as text");
}

// Bug: the parser answers at the `ESC` of a query's end, the former window's did too, and the whole query is held back
// for the loop: it is answered a second time.
#[test]
fn a_query_cut_inside_its_end_is_not_answered_again() {
    let script = |folder: &Folder| recorder(folder, "printf 'part:\\033]11;?\\033'", "printf '\\134done'");
    let (host, folder, _former) = kept(script, b"part:\x1b]11;?\x1b");
    let (link, _) = adopt(&host);
    let (session, _events) = attach(&link, 1);
    folder.touch("go");
    wait_shows(&session, "done");
    std::thread::sleep(QUIET);
    assert_eq!(folder.read("got"), b"");
    assert_eq!(rows(&session)[0], "part:done");
}

// Bug: the same join inside a character of several bytes: a broken character or stray ones after a restart.
#[test]
fn a_character_cut_by_the_attach_is_whole_on_the_screen() {
    let script = |folder: &Folder| recorder(folder, "printf 'AB\\342\\202'", "printf '\\254CD'");
    let (host, folder, _former) = kept(script, b"AB\xe2\x82");
    let (link, _) = adopt(&host);
    let (session, _events) = attach(&link, 1);
    assert_eq!(rows(&session)[0], "AB");
    folder.touch("go");
    wait_shows(&session, "CD");
    assert_eq!(rows(&session)[0], "AB\u{20ac}CD");
}

// Bug: a synchronized update still open at the replay's end stays in the parser: the screen of Claude Code is lost
// until the next frame, or the loop gets the block and answers the old query in it.
#[test]
fn an_open_synchronized_update_reaches_the_screen_without_an_answer() {
    let script = |folder: &Folder| {
        let before = "printf 'before\\r\\n\\033[?2026hheld-text\\033[6n'";
        recorder(folder, before, "printf '\\033[?2026l\\033[6n'")
    };
    let (host, folder, _former) = kept(script, b"held-text\x1b[6n");
    let (link, _) = adopt(&host);
    let (session, _events) = attach(&link, 1);
    assert!(shows(&session, "held-text"), "{:?}", rows(&session));
    std::thread::sleep(QUIET);
    assert_eq!(folder.read("got"), b"", "the query inside the kept block was answered");
    one_live_answer(&folder, 0);
}

// Bug: the replay runs through the session's loop, or its listener reports while it parses: a restart wakes the view
// for old output, or an old bell or clipboard code acts again. The last title is kept: a program that waits for its
// user does not write it again, so the tab would lose the name.
#[test]
fn the_kept_output_makes_no_event() {
    let script = |folder: &Folder| {
        let titles = "\\033]0;first\\007\\033]0;second\\007\\033]0;\\007\\033]0;last\\007";
        let before = format!("printf '{titles}\\007\\033]52;c;aGVsbG8=\\007kept-text\\r\\n'");
        recorder(folder, &before, "printf 'live-text'")
    };
    let (host, folder, _former) = kept(script, b"kept-text\r\n");
    let (link, _) = adopt(&host);
    let (session, events) = attach(&link, 1);
    assert!(shows(&session, "kept-text"), "{:?}", rows(&session));
    assert_eq!(session.title(), "last", "the name is not lost with its event");
    assert_eq!(events.recv_timeout(QUIET), Err(RecvTimeoutError::Timeout), "an event for the replay");
    folder.touch("go");
    assert_eq!(events.recv_timeout(LIMIT), Ok(SessionEvent::Output));
    wait_shows(&session, "live-text");
}

// Bug: the reader thread never hands the new size to what the host keeps, or the window parses every part at one
// size: a two-line prompt or a progress line written before a resize comes back wrapped and doubled.
#[test]
fn a_screen_written_at_two_sizes_comes_back_line_for_line() {
    let host = Host::start();
    let folder = Folder::new();
    // At 80 columns a line of 100 takes two rows, so the cursor's way up over them depends on the width.
    let body = "long=$(printf '%0100d' 0)\n\
        for i in $(seq 1 260); do printf 'row %s %s\\n' $i $long; done\n\
        printf '%s\\n\\033[2A\\r\\033[Knarrow-redrawn\\n\\n' $long\n\
        printf 'narrow-done\\n'\n\
        until [ \"$(stty size)\" = '41 117' ]; do sleep 0.02; done\n\
        for i in $(seq 1 20); do printf 'wide %s %s\\n' $i $long; done\n\
        printf 'user@host %s\\n$ ' $long\n\
        printf '\\r\\033[1A\\033[Juser@host ~/project\\n$ '\n\
        printf 'copying 10%%\\ncopying 50%%\\033[1A\\r\\033[Kcopied 100%%\\nprompt-ready'\n\
        while :; do sleep 0.02; done";
    let shell = folder.script("redraws", body);
    let former = start_window(&host, &folder, &shell, size(80, 24));
    wait_shows(&former, "narrow-done");
    former.resize(size(117, 41));
    wait_shows(&former, "prompt-ready");
    let before = history(&former);
    assert!(before.iter().any(|line| line.contains("narrow-redrawn")), "the scenario reaches the first size");

    let (link, _) = adopt(&host);
    wait_until("the first window to hear it is taken", || former.taken());
    drop(former);
    let (session, _events) = attach(&link, 1);
    assert_eq!(session.size(), size(117, 41));
    assert_eq!((session.frame().cols, session.frame().lines), (117, 41));
    assert_eq!(history(&session), before);
}

// Bug: the host nudges on the main screen (or the window sends a size of its own): every restart makes a shell
// redraw and doubles lines in the scrollback.
#[test]
fn a_shell_on_the_main_screen_gets_no_signal_even_with_a_cut_log() {
    let script = |folder: &Folder| {
        let body = format!(
            "trap 'echo W' WINCH\n{FLOOD}\nprintf 'ready\\r\\n'\n\
             while [ ! -e go ]; do sleep 0.02; done\necho after-go\nwhile :; do sleep 0.02; done"
        );
        folder.script("trapped", &body)
    };
    let (host, folder, _former) = kept(script, b"ready");
    let (link, _) = adopt(&host);
    let (session, _events) = attach(&link, 1);
    assert!(session.log_cut(), "the main ring was cut");
    assert!(shows(&session, "ready"), "{:?}", rows(&session));
    session.resize(session.size());
    // Past the nudge's pause, then output that would follow a signal's trace.
    std::thread::sleep(Duration::from_secs(1));
    folder.touch("go");
    wait_shows(&session, "after-go");
    let lines = history(&session);
    assert!(!lines.iter().any(|line| line.trim() == "W"), "the shell was signalled: {:?}", &lines[lines.len() - 30..]);
}

// Bug: a shell that ends after the `Take` and before its attach is held and replayed: the new window takes the attach
// for a success, hears of the end a moment later and closes the tab, so the terminal is gone without a word.
#[test]
fn a_taken_shell_that_ends_before_its_attach_is_reported_at_once_and_not_attached() {
    let script = |folder: &Folder| recorder(folder, "printf 'last-words'", "exit 7");
    let (host, folder, _former) = kept(script, b"last-words");
    let mut taker = Control::open(&host, Role::Attach);
    assert_eq!(ids(&taker.take(&host)), [1]);
    folder.touch("go");
    assert_eq!(taker.exited(), (1, 7));
    assert!(taker.sessions().is_empty(), "the ended shell is still listed");
    assert!(read_to(&mut raw_data(&host, 1, taker.connection), None).is_empty(), "the ended shell was attached");
}

// Bug: the rule of a taken shell ends when its data connection arrives, not when the attach has succeeded: after a
// first try that the window gave up, an end is held, and the next try replays it and closes the tab without a word.
#[test]
fn a_taken_shell_whose_first_attach_failed_is_reported_at_its_end_once() {
    for ends_during_the_attach in [false, true] {
        let script = |folder: &Folder| recorder(folder, &format!("{FLOOD}\nprintf 'last-words'"), "exit 7");
        let (host, folder, mut former) = kept(script, b"last-words");
        let pid = former.sessions()[0].shell_pid;
        let mut taker = Control::open(&host, Role::Attach);
        assert_eq!(ids(&taker.take(&host)), [1]);
        // One byte of a replay that no socket holds unread: the host is in the middle of the attach.
        let mut data = raw_data(&host, 1, taker.connection);
        data.set_read_timeout(Some(LIMIT)).unwrap();
        data.read_exact(&mut [0]).expect("the start of the replay");
        if ends_during_the_attach {
            folder.touch("go");
            wait_reaped(pid);
            drop(data);
        } else {
            drop(data);
            folder.touch("go");
        }
        assert_eq!(taker.exited(), (1, 7), "ends during the attach: {ends_during_the_attach}");
        taker.silent_for(QUIET);
        assert!(taker.sessions().is_empty(), "the ended shell is still listed");
    }
}

// Bug: a shell that the host still held for an attach is listed by a `Take` and replayed, with the same loss of the tab;
// or the rule of a taken shell also reaches one the new owner starts, whose first output is then lost.
#[test]
fn a_take_lists_no_shell_that_had_ended_and_changes_nothing_for_a_later_one() {
    let host = Host::start();
    let folder = Folder::new();
    let mut former = Control::open(&host, Role::Open);
    let quick = folder.script("quick", "exit 7");
    wait_reaped(former.start_script(&host, 1, &folder, &quick));
    former.silent_for(QUIET);
    let mut taker = Control::open(&host, Role::Attach);
    assert!(taker.take(&host).is_empty(), "an ended shell was listed");

    wait_reaped(taker.start_script(&host, 2, &folder, &quick));
    taker.silent_for(QUIET);
    let mut data = raw_data(&host, 2, taker.connection);
    read_attached(&mut data, 2);
    assert_eq!(taker.exited(), (2, 7));
}

// Bug: the relay lock is let go between the kept output and the new connection: what the shell printed meanwhile is
// lost, or comes twice.
#[test]
fn an_attach_while_the_shell_prints_loses_and_repeats_no_line() {
    let host = Host::start();
    let folder = Folder::new();
    let mut former = Control::open(&host, Role::Open);
    // The format: macOS's `seq` writes a million as `1e+06`.
    let counting = folder.script("counting", "exec seq -f %.0f 1 1000000000");
    former.start_script(&host, 1, &folder, &counting);
    wait_until("a full ring", || former.sessions()[0].log_cut);
    let (mut data, mut bytes) = replay_of(&host, &former, 1);
    let live_from = bytes.len();
    while bytes.len() < live_from + (1 << 20) {
        let mut chunk = [0; 65536];
        let count = data.read(&mut chunk).expect("live output");
        assert_ne!(count, 0, "the host closed the data connection");
        bytes.extend_from_slice(&chunk[..count]);
    }
    // The first line begins inside one that was cut, the last is not yet whole.
    let text = String::from_utf8_lossy(&bytes);
    let whole = &text[text.find('\n').unwrap() + 1..text.rfind('\n').unwrap()];
    let mut previous: Option<u64> = None;
    for line in whole.split('\n') {
        let number = line.trim_end_matches('\r').parse().unwrap_or_else(|_| panic!("not a number: {line:?}"));
        if let Some(previous) = previous {
            assert_eq!(number, previous + 1, "a gap or a repeat in the output");
        }
        previous = Some(number);
    }
}

/// The `Attached` of the next data connection of `session`.
fn attached_size(host: &Host, session: u32, owner: u64) -> (u16, u16) {
    let mut stream = raw_data(host, session, owner);
    stream.set_read_timeout(Some(LIMIT)).unwrap();
    let mut buf = Vec::new();
    loop {
        let mut byte = [0; 1];
        stream.read_exact(&mut byte).expect("the Attached frame");
        buf.push(byte[0]);
        if let Ok((Message::Attached { size, .. }, _)) = decode(&buf) {
            return (size.cols, size.lines);
        }
    }
}

// Bug: `Resize` waits for the lock that the relay holds while a window takes nothing: one hung window stops the whole
// host, and the restart with it. It pins that the size does not go that way.
#[test]
fn a_resize_for_a_terminal_whose_window_reads_nothing_holds_nobody_up() {
    let host = Host::start();
    let folder = Folder::new();
    let mut owner = Control::open(&host, Role::Open);
    let flood = folder.script("flood", "exec yes");
    let flooding = owner.start_script(&host, 1, &folder, &flood);
    let mut stuck = raw_data(&host, 1, owner.connection);
    read_attached(&mut stuck, 1);
    wait_blocked(flooding);
    owner.stream().set_write_timeout(Some(LIMIT)).unwrap();
    owner.send_bytes(&many(&Message::Resize { session: 1, size: size(100, 30) }, 1));

    let mut taker = Control::open(&host, Role::Attach);
    // Both frames are bounded: `Control::next` gives up after `LIMIT`.
    assert_eq!(taker.take(&host).len(), 1);
    assert_eq!(attached_size(&host, 1, taker.connection), (100, 30));
}
