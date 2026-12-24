//! The bounded output log: never above its cap, `log_cut` once it cut, begins at a safe point.

use terminal::log::{LOG_CAP, OutputLog};

const MB: usize = 1024 * 1024;

/// Non-repeating printable text without ESC, byte `i` of the stream.
fn text_byte(i: usize) -> u8 {
    let x = (i as u64).wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407) >> 33;
    b'a' + (x % 26) as u8
}

// Breaks: no cap (unbounded `Vec`), a cap above 4 MB, or `log_cut` never set (bugs).
// Bug caught: unbounded memory in a host that runs for days; the view never says "Earlier output was not kept."
#[test]
fn forty_megabytes_in_leave_at_most_four_and_set_log_cut() {
    let mut log = OutputLog::new();
    let mut at = 0usize;
    let mut first_cut_at = None;
    while at < 40 * MB {
        let chunk: Vec<u8> = (at..at + 64 * 1024).map(text_byte).collect();
        log.push(&chunk);
        at += chunk.len();
        assert!(log.len() <= 4 * MB, "{} bytes kept after {at}", log.len());
        if log.log_cut() && first_cut_at.is_none() {
            first_cut_at = Some(at);
        }
    }
    const { assert!(LOG_CAP <= 4 * MB) };
    // The cut shows only after more than 4 MB came in (not before: a log below its cap loses nothing).
    assert!(first_cut_at.unwrap() > 4 * MB);
    assert!(log.log_cut());
    // It keeps the newest bytes and most of the cap, not a token amount: the last 4 KB are exactly the stream's.
    let kept = log.snapshot();
    assert_eq!(kept.len(), log.len());
    assert!(kept.len() >= 3 * MB, "kept only {}", kept.len());
    let tail: Vec<u8> = (at - 4096..at).map(text_byte).collect();
    assert_eq!(&kept[kept.len() - 4096..], &tail[..]);
}

// Breaks: dropping bytes below the cap, reordering, or setting `log_cut` early (bugs).
// Bug caught: a short session replays with a hole and says earlier output was lost.
#[test]
fn below_the_cap_the_log_is_the_output_and_not_cut() {
    let mut log = OutputLog::new();
    log.push(b"hello ");
    log.push(b"\x1b[?1049h");
    log.push(b"world");
    assert_eq!(log.snapshot(), b"hello \x1b[?1049hworld");
    assert_eq!(log.len(), 19);
    assert!(!log.log_cut());
    assert!(!log.is_empty());
}

// Breaks: forgetting a cut once the log is below the cap again, or resetting on the next push (bugs).
// Bug caught: the attach reply says nothing was lost after a cut.
#[test]
fn log_cut_stays_set_after_a_cut() {
    let mut log = OutputLog::with_cap(64);
    log.push(&[b'x'; 200]);
    assert!(log.log_cut());
    log.push(b"y");
    assert!(log.log_cut());
    assert!(log.len() <= 64);
}

// Breaks: a plain byte-count cut (a bug).
// Bug caught: the kept log begins inside `ESC [ ? 1049 h`, so its tail ("049h") is shown as text and the mode
// is lost. The stream is only escape sequences, so every safe point is an ESC.
#[test]
fn a_cut_inside_an_escape_sequence_leaves_a_log_that_begins_at_a_safe_point() {
    let seq = b"\x1b[?1049h"; // 8 bytes
    for cap in [20usize, 21, 22, 23, 24, 25, 26, 27] {
        let mut log = OutputLog::with_cap(cap);
        let mut stream = Vec::new();
        for _ in 0..50 {
            stream.extend_from_slice(seq);
            log.push(seq);
        }
        let kept = log.snapshot();
        assert!(log.log_cut());
        assert!(kept.len() <= cap, "cap {cap}: {} kept", kept.len());
        assert!(kept.len() + seq.len() > cap, "cap {cap}: cut more than a sequence too much ({} kept)", kept.len());
        assert_eq!(kept[0], 0x1b, "cap {cap}: begins inside a sequence");
        assert!(stream.ends_with(&kept), "cap {cap}: not the newest bytes");
    }
}

// Breaks: a cut that ignores a sequence split across two pushes (a bug).
// Bug caught: the safe point is found per chunk, so a sequence cut by a read boundary and by the cap together leaves
// a log starting mid-sequence.
#[test]
fn a_sequence_split_over_two_pushes_is_cut_at_a_safe_point_too() {
    let mut log = OutputLog::with_cap(10);
    log.push(b"\x1b[?1000h\x1b[?10");
    log.push(b"06h\x1b[?2004h");
    let kept = log.snapshot();
    assert!(kept.len() <= 10);
    assert_eq!(kept[0], 0x1b);
    assert!(log.log_cut());
}
