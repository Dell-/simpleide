//! The mode tracker: modes over byte streams, across chunk cuts, and the attach prefix.
//! No PTY, no GPUI. Streams: `fixtures/` (README there).

use terminal::log::OutputLog;
use terminal::modes::{ModeTracker, Modes};

const FULLSCREEN: &[u8] = include_bytes!("fixtures/fullscreen.stream");
const MAINSCREEN: &[u8] = include_bytes!("fixtures/mainscreen.stream");

fn tracked(bytes: &[u8]) -> Modes {
    let mut t = ModeTracker::new();
    t.feed(bytes);
    t.modes().expect("tracker reports modes")
}

/// Modes of the full-screen fixture, hand-checked against its generator (fixtures/README.md).
fn fullscreen_modes() -> Modes {
    Modes {
        alt_screen: true,
        app_cursor: true,
        app_keypad: true,
        mouse_motion: true,
        mouse_sgr: true,
        focus_events: true,
        bracketed_paste: true,
        alternate_scroll: false,
        ..Modes::initial()
    }
}

fn mainscreen_modes() -> Modes {
    Modes { bracketed_paste: true, ..Modes::initial() }
}

// Breaks: mapping a number to the wrong field, ignoring a reset, losing 1007 / 1005 (bugs). Each row is one
// sequence and the one field it changes from the initial modes; the reset row returns to the initial value.
// Bug caught: a mode that the wheel / mouse / key encoding relies on is not tracked, so a reattached
// program gets the wrong keys.
type Field = fn(&mut Modes) -> &mut bool;
type Row = (&'static str, &'static [u8], &'static [u8], Field);

/// Every listed mode: its name, the sequence that moves it away from its initial value, the one that restores it.
fn mode_rows() -> Vec<Row> {
    vec![
        ("1", b"\x1b[?1h", b"\x1b[?1l", |m| &mut m.app_cursor),
        ("25", b"\x1b[?25l", b"\x1b[?25h", |m| &mut m.cursor_visible),
        ("1049", b"\x1b[?1049h", b"\x1b[?1049l", |m| &mut m.alt_screen),
        ("1000", b"\x1b[?1000h", b"\x1b[?1000l", |m| &mut m.mouse_click),
        ("1002", b"\x1b[?1002h", b"\x1b[?1002l", |m| &mut m.mouse_drag),
        ("1003", b"\x1b[?1003h", b"\x1b[?1003l", |m| &mut m.mouse_motion),
        ("1004", b"\x1b[?1004h", b"\x1b[?1004l", |m| &mut m.focus_events),
        ("1005", b"\x1b[?1005h", b"\x1b[?1005l", |m| &mut m.mouse_utf8),
        ("1006", b"\x1b[?1006h", b"\x1b[?1006l", |m| &mut m.mouse_sgr),
        ("1007", b"\x1b[?1007l", b"\x1b[?1007h", |m| &mut m.alternate_scroll),
        ("2004", b"\x1b[?2004h", b"\x1b[?2004l", |m| &mut m.bracketed_paste),
        ("DECKPAM", b"\x1b=", b"\x1b>", |m| &mut m.app_keypad),
    ]
}

#[test]
fn each_listed_mode_sets_and_resets_its_own_field() {
    for (name, change, back, field) in mode_rows() {
        let mut want = Modes::initial();
        let initial_value = *field(&mut want);
        *field(&mut want) = !initial_value;
        assert_eq!(tracked(change), want, "mode {name} changed");
        assert_eq!(tracked(&[change, back].concat()), Modes::initial(), "mode {name} restored");
    }
}

// Breaks: a mode missing from the prefix writer (a bug; the fixtures end with some modes at their initial values, so
// only a row of its own sees it).
// Bug caught: a reattached program loses that one mode (1002 drag, 1005, 25 hidden cursor, ...) while the fixtures stay green.
#[test]
fn the_prefix_restores_each_listed_mode_on_its_own() {
    for (name, change, _, _) in mode_rows() {
        let mut t = ModeTracker::new();
        t.feed(change);
        let want = t.modes().unwrap();
        assert_ne!(want, Modes::initial(), "mode {name} moved");
        let prefix = t.prefix().unwrap();
        assert_eq!(tracked(&prefix), want, "mode {name} through the prefix {prefix:?}");
    }
}

// Breaks: treating any `?<n>h` text, or a mode outside the list, as a tracked mode (a bug).
// Bug caught: program output that mentions a sequence without ESC (a man page, `echo`) flips the screen.
#[test]
fn unlisted_modes_and_text_without_escape_change_nothing() {
    assert_eq!(tracked(b"\x1b[?7h\x1b[?12h\x1b[?2026h\x1b[?1015h"), Modes::initial());
    // The emulator ignores 47 and 1047: output after them is on the main screen.
    assert_eq!(tracked(b"\x1b[?47h\x1b[?1047h"), Modes::initial());
    assert_eq!(tracked(b"[?1049h [?1000h ?2004h \\e[?1h"), Modes::initial());
    assert_eq!(tracked(b"\x1b[1;5H\x1b[0m\x1b[2J\x1b]0;[?1049h\x07"), Modes::initial());
}

// Breaks: only the first number of a list handled (a bug).
// Bug caught: `ESC [ ? 2004 ; 1004 h` (real programs batch modes) leaves the second mode unset.
#[test]
fn a_list_of_modes_in_one_sequence_sets_each() {
    let got = tracked(b"\x1b[?1000;1006;2004h");
    assert!(got.mouse_click && got.mouse_sgr && got.bracketed_paste);
    let got = tracked(b"\x1b[?1000;1006;2004h\x1b[?1000;2004l");
    assert!(!got.mouse_click && got.mouse_sgr && !got.bracketed_paste);
}

// Breaks: a tracker that restarts its state at a chunk edge (a bug).
// Bug caught: a sequence cut by a read boundary is lost, so a mode is missing after reattach.
#[test]
fn a_sequence_cut_at_every_byte_position_is_tracked_like_the_whole() {
    let stream: &[u8] =
        b"text\x1b[?1049h\x1b[?1h\x1b=\x1b[?25l\x1b[?1000;1006h\x1b[?1002h\x1b[?1003h\x1b[?1004h\x1b[?1005h\x1b[?1007l\x1b[?2004h\x1b[?1002l\x1b[?25htail";
    let want = Modes {
        alt_screen: true,
        app_cursor: true,
        app_keypad: true,
        mouse_motion: true,
        focus_events: true,
        mouse_utf8: true,
        alternate_scroll: false,
        bracketed_paste: true,
        ..Modes::initial()
    };
    assert_eq!(tracked(stream), want);
    for cut in 0..=stream.len() {
        let mut t = ModeTracker::new();
        t.feed(&stream[..cut]);
        t.feed(&stream[cut..]);
        assert_eq!(t.modes().unwrap(), want, "cut at {cut}");
    }
    let mut t = ModeTracker::new();
    for byte in stream {
        t.feed(std::slice::from_ref(byte));
    }
    assert_eq!(t.modes().unwrap(), want, "one byte per read");
}

// Breaks: a state machine that stays inside a sequence after a stray ESC or a non-final byte (a bug).
// Bug caught: one malformed sequence blinds the tracker for the rest of a days-long session.
#[test]
fn a_broken_sequence_does_not_blind_the_tracker() {
    let got = tracked(b"\x1b[?10\x1b[?1049h\x1b[?\x1b[?2004h\x1b[?1000x\x1b[?1006h");
    assert!(got.alt_screen && got.bracketed_paste && got.mouse_sgr);
    assert!(!got.mouse_click);
}

// Breaks: the fixtures' final modes (the independent literals above) differ from the tracker's.
// Bug caught: the tracker misreads a real full-screen or main-screen stream.
#[test]
fn the_recorded_streams_end_in_the_known_modes() {
    assert!(FULLSCREEN.len() <= 64 * 1024 && MAINSCREEN.len() <= 64 * 1024);
    assert_eq!(tracked(FULLSCREEN), fullscreen_modes());
    assert_eq!(tracked(MAINSCREEN), mainscreen_modes());
}

// Breaks: a prefix that does not carry a mode (a bug); a prefix that replays the history (the size is bounded).
// Bug caught: a reattached vim shows the main screen: the prefix lacks the alternate screen.
#[test]
fn the_prefix_brings_a_fresh_tracker_to_the_same_modes_and_is_short() {
    for (stream, want) in [(FULLSCREEN, fullscreen_modes()), (MAINSCREEN, mainscreen_modes()), (&b""[..], Modes::initial())] {
        let mut t = ModeTracker::new();
        t.feed(stream);
        let prefix = t.prefix().expect("prefix");
        assert!(prefix.len() <= 128, "prefix of {} bytes", prefix.len());
        assert_eq!(tracked(&prefix), want);
    }
}

// Breaks: a cut log that begins inside a sequence, or a prefix not applied first (bugs).
// Bug caught: a reattached vim shows the main screen: for the log cut at any size, prefix + kept log gives the
// modes of the uncut stream (the host's attach: prefix, then the kept log).
#[test]
fn prefix_plus_the_cut_log_gives_the_modes_of_the_uncut_stream() {
    for (name, stream, want) in [("fullscreen", FULLSCREEN, fullscreen_modes()), ("mainscreen", MAINSCREEN, mainscreen_modes())] {
        let mut full = ModeTracker::new();
        full.feed(stream);
        let prefix = full.prefix().expect("prefix");
        let mut cap = 1;
        while cap <= stream.len() {
            let mut log = OutputLog::with_cap(cap);
            log.push(stream);
            let mut fresh = ModeTracker::new();
            fresh.feed(&prefix);
            fresh.feed(&log.snapshot());
            assert_eq!(fresh.modes().unwrap(), want, "{name}: log cap {cap}");
            cap += 13;
        }
    }
}
