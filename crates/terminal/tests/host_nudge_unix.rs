//! The host's nudge: after an attach to a full-screen program whose kept output was cut, the terminal
//! is one row smaller for 300 ms, so that the program repaints. The program is a script that notes each size it is
//! signalled, with the time. Linux (`/proc`).
#![cfg(target_os = "linux")]

mod host_common;
mod temp_home;

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use host_common::owner::{Folder, wait_until};
use host_common::replay::*;
use host_common::{Control, Data, Host, size};
use terminal::protocol::{Message, Role};

/// The least time between the two signals that still is a pause of 300 ms: the program notes a signal a moment late.
const APART: Duration = Duration::from_millis(200);
/// Longer than the pause and what follows it: a signal that has not come by then does not come.
const NO_MORE: Duration = Duration::from_secs(1);

/// A full-screen program. It notes each size it is signalled in `sizes` and paints `sig<n>;` on its bottom row, at
/// column 10 * n + 10: right of the word it prints first, which a test may look for only after the first signal.
/// `first` runs before it enters the alternate screen, `inside` after.
fn full_screen(folder: &Folder, first: &str, inside: &str) -> String {
    let body = format!(
        "{first}\nn=0\n\
         trap 'n=$((n+1)); echo \"$(stty size) $(date +%s%N)\" >>sizes; \
         printf \"\\033[99;%sHsig%s;\" $((n*10+10)) $n' WINCH\n\
         printf '\\033[?1049h'\n{inside}\nprintf 'full-screen'\n\
         sleep 1000 &\nsleeper=$!\nwhile :; do wait $sleeper; done"
    );
    folder.script("full-screen", &body)
}

/// Session 1 runs it in a terminal of 80 x `lines`, and the host has kept all it printed.
fn running(lines: u16, first: &str, inside: &str) -> (Host, Folder, Control) {
    let host = Host::start_with(|config| config.orphan = true);
    let folder = Folder::new();
    let mut former = Control::open(&host, Role::Open);
    let waits = format!("until [ -e sized ]; do sleep 0.02; done\n{first}");
    let shell = full_screen(&folder, &waits, inside);
    former.start_script(&host, 1, &folder, &shell);
    if lines != 24 {
        former.send(&Message::Resize { session: 1, size: size(80, lines) });
        // `Sessions` comes after the `Resize` is obeyed.
        former.sessions();
    }
    folder.touch("sized");
    wait_kept(&host, &former, 1, b"full-screen");
    (host, folder, former)
}

/// The signals so far: the size ("rows columns") and when.
fn signals(folder: &Folder) -> Vec<(String, Duration)> {
    let text = String::from_utf8(folder.read("sizes")).unwrap();
    text.split_inclusive('\n')
        .filter(|line| line.ends_with('\n'))
        .map(|line| {
            let (size, nanos) = line.trim_end().rsplit_once(' ').unwrap();
            (size.to_string(), Duration::from_nanos(nanos.parse().unwrap()))
        })
        .collect()
}

fn wait_signals(folder: &Folder, count: usize) -> Vec<(String, Duration)> {
    wait_until(&format!("{count} signals of a size"), || signals(folder).len() >= count);
    signals(folder)
}

/// Exactly the sizes `want`, no later one, the first two at least the pause apart.
fn nudged(folder: &Folder, want: [&str; 2]) {
    wait_signals(folder, 2);
    std::thread::sleep(NO_MORE);
    let got = signals(folder);
    assert_eq!(got.iter().map(|(size, _)| size.as_str()).collect::<Vec<_>>(), want);
    let pause = got[1].1.saturating_sub(got[0].1);
    assert!(pause >= APART, "the program's two signals were {pause:?} apart");
}

// Bug: no nudge (a full-screen program stays garbled after a restart); no pause between its two sizes; the nudged
// size kept as the terminal's, so `Attached` names it or a size mark garbles the next replay; `log_cut` set for the
// alternate ring, which would claim lost history above a complete one.
#[test]
fn a_cut_full_screen_program_is_signalled_one_row_less_then_the_owners_size() {
    let (host, folder, _former) = running(24, "", FLOOD);
    let (link, list) = adopt(&host);
    assert!(!list[0].log_cut, "only the alternate screen's output was cut");
    let (session, _events) = attach(&link, 1);
    assert!(session.alt_screen() && shows(&session, "full-screen"), "{:?}", rows(&session));
    assert_eq!(session.size(), size(80, 24));
    assert!(!session.log_cut());
    nudged(&folder, ["23 80", "24 80"]);
    wait_shows(&session, "sig2;");
    let first = rows(&session);

    let (again, _) = adopt(&host);
    let (second, _events) = attach(&again, 1);
    wait_shows(&second, "sig4;");
    let shown = rows(&second);
    assert_eq!(shown[..23], first[..23], "the second window shows another screen");
    // What the program painted while it was one row smaller went to the bottom row, as the first window had it.
    assert!(shown[23].contains("sig1;") && shown[23].contains("sig2;"), "{:?}", &shown[20..]);
}

// Bug: the nudge follows `log_cut` or every alternate screen: a repaint nobody needs at each restart.
#[test]
fn a_full_screen_program_with_all_its_output_kept_is_not_signalled() {
    let (host, folder, _former) = running(24, FLOOD, "");
    let (link, _) = adopt(&host);
    let (session, _events) = attach(&link, 1);
    assert!(session.log_cut() && shows(&session, "full-screen"), "{:?}", rows(&session));
    std::thread::sleep(NO_MORE);
    assert_eq!(signals(&folder), [], "signalled though the alternate screen's output is whole");
}

// Bug: a terminal of one row is made 0 rows high.
#[test]
fn a_terminal_of_one_row_is_not_nudged() {
    let (host, folder, _former) = running(1, "", FLOOD);
    let (link, _) = adopt(&host);
    let (session, _events) = attach(&link, 1);
    assert!(shows(&session, "full-screen"), "{:?}", rows(&session));
    std::thread::sleep(NO_MORE);
    assert_eq!(signals(&folder), []);
}

/// The new window sends `sent` while the terminal is still one row short, as its first paint does.
fn resized_during_the_pause(sent: (u16, u16), want: [&str; 2]) {
    let (host, folder, _former) = running(24, "", FLOOD);
    let (link, _) = adopt(&host);
    let (session, _events) = attach(&link, 1);
    wait_signals(&folder, 1);
    session.resize(size(sent.0, sent.1));
    nudged(&folder, want);
}

// Bug: a `Resize` during the pause is set at once: the program gets two signals close together, looks then, finds a
// new size only once and may not repaint; or the pause's end sets the size from before the `Resize`.
#[test]
fn another_size_sent_during_the_pause_is_set_at_its_end() {
    resized_during_the_pause((100, 30), ["23 80", "30 100"]);
}

// Bug: the same with the size the terminal has already (a new view's first paint): set at once, it cuts the pause
// short and the program finds its old size, so it never repaints.
#[test]
fn the_same_size_sent_during_the_pause_does_not_cut_it_short() {
    resized_during_the_pause((80, 24), ["23 80", "24 80"]);
}

// Bug: the size is set back only for a client that is still there: a terminal left one row short for ever.
#[test]
fn the_size_is_set_back_after_the_client_has_gone() {
    let (host, folder, former) = running(24, "", FLOOD);
    let data = replayed(&host, &former, 1);
    wait_signals(&folder, 1);
    drop(data);
    drop(former);
    nudged(&folder, ["23 80", "24 80"]);
}

// Bug: the pause is waited under the relay lock or the registry's, or on the control thread: every terminal stands
// still for 300 ms each at a restart.
#[test]
fn a_waiting_nudge_holds_neither_its_own_output_nor_another_terminals_commands() {
    let (host, folder, mut former) = running(24, "", FLOOD);
    former.start_sh(&host, 2, &folder);
    let mut data = replayed(&host, &former, 1);
    wait_signals(&folder, 1);
    // The program's paint at the smaller size is relayed, and session 2 is served, before the pause ends.
    read_marker(&mut data, b"sig1;");
    let relayed = SystemTime::now();
    former.send(&Message::Resize { session: 2, size: size(100, 30) });
    former.send(&Message::AskRunning { session: 2, question: 9 });
    former.wait_for("Running", |m| matches!(m, Message::Running { session: 2, question: 9, .. }).then_some(()));
    let answered = SystemTime::now();
    let ended = UNIX_EPOCH + wait_signals(&folder, 2)[1].1;
    let early = ended - Duration::from_millis(50);
    assert!(relayed < early, "the output of the nudged terminal waited for the pause");
    assert!(answered < early, "another terminal's question waited for the pause");
    let mut two = Data::attach(&host, 2);
    two.run("until [ \"$(stty size | tr ' ' x)\" = 30x100 ]; do sleep 0.02; done; echo sized-$((1+1))", "sized-2");
}
