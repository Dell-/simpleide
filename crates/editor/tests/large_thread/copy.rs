//! The copy of the tab's thread: the text between two ends, its two bounds, its turns and its look at the file.

use editor::large::{Copied, Looked, Open, Reach, Refresh, TextEnd};

use super::disk::{opening, thread_opening};
use super::*;

const MIB: usize = 1 << 20;
const ALL: (TextEnd, TextEnd) = (TextEnd::Byte(0), TextEnd::Byte(u64::MAX));

/// A thread over `bytes`, and what opens the same file again.
pub(super) struct File {
    gate: Arc<Gate>,
    bytes: Vec<u8>,
    thread: LargeThread,
    replies: mpsc::Receiver<Reply>,
}

impl File {
    pub(super) fn new(bytes: impl Into<Vec<u8>>, block: usize) -> File {
        let (gate, bytes) = (Arc::new(Gate::default()), bytes.into());
        let (thread, replies) = thread_opening(opening(&gate, &bytes, 1), block);
        File { gate, bytes, thread, replies }
    }

    fn copy(&self, seq: u64, (from, to): (TextEnd, TextEnd)) {
        self.copy_opening(seq, (from, to), opening(&self.gate, &self.bytes, 1));
    }

    fn copy_opening(&self, seq: u64, (from, to): (TextEnd, TextEnd), open: Open) {
        self.thread.request(Request::Copy { seq, from, to, open });
    }

    /// The next answer to a copy.
    fn copied(&self) -> (u64, Option<Copied>) {
        loop {
            match self.replies.recv_timeout(CAP).expect("no answer to the copy") {
                Reply::Copied { seq, copied } => return (seq, copied),
                Reply::Failed(what, error) => panic!("the thread failed: {what:?}: {error}"),
                _ => {}
            }
        }
    }

    pub(super) fn reach(&self, from: TextEnd, what: Reach) -> (TextEnd, TextEnd) {
        let (sent, got) = mpsc::channel();
        let answer = Box::new(move |start, end| {
            let _ = sent.send((start, end));
        });
        self.thread.request(Request::Reach { from, what, answer });
        got.recv_timeout(CAP).expect("no answer to the reach")
    }

    fn text(&self, seq: u64, ends: (TextEnd, TextEnd)) -> String {
        self.copy(seq, ends);
        let (answered, copied) = self.copied();
        assert_eq!(answered, seq);
        let copied = copied.expect("the file is as it was");
        assert!(!copied.cut);
        copied.text
    }

    /// The rows are shown and the lines counted, so that only a copy reads from then on.
    fn scanned(&self) {
        self.thread.request(rows_at(Anchor::Byte(0), 0, 1));
        scan_done(&self.replies);
        self.gate.reads.lock().unwrap().clear();
    }
}

fn utf_16(text: &str) -> Vec<u8> {
    format!("\u{FEFF}{text}").encode_utf16().flat_map(u16::to_le_bytes).collect()
}

pub(super) fn chars(byte: u64, chars: usize) -> TextEnd {
    TextEnd::Chars { row: Place { byte, continuation: false }, chars }
}

// Breaks (bug): a character split by a block; `\r` lost; a BOM copied; invalid input dropped or ending the text.
#[test]
fn a_copy_across_block_borders_is_the_files_text() {
    // The blocks are 64 bytes: a three-byte, a four-byte character and a surrogate pair stand on a border.
    let lines = format!("ab{}\r\ncd{}\r\n", "€".repeat(40), "𝄞".repeat(30));
    let pairs = format!("x{}\r\nend", "𝄞".repeat(40));
    let broken = [&b"ab\xFF"[..], &[b'c'; 60], b"\xE2\x82", b"d\r\n"].concat();
    let decoded = format!("ab\u{FFFD}{}\u{FFFD}d\r\n", "c".repeat(60));
    for (bytes, text) in [
        (lines.clone().into_bytes(), lines.clone()),
        (format!("\u{FEFF}{lines}").into_bytes(), lines),
        (utf_16(&pairs), pairs),
        (broken, decoded),
    ] {
        assert_eq!(File::new(bytes, BLOCK).text(1, ALL), text);
    }
}

// Breaks (bug): an end counted in characters taken as bytes or UTF-16 units; the line ending copied with the end of a
// row, or left out between two rows.
#[test]
fn an_end_in_a_row_counts_its_characters() {
    // "zero", then é, an invalid byte, b, 𝄞, c at byte 5, then "tail" at byte 16.
    let file = File::new(b"zero\n\xC3\xA9\xFFb\xF0\x9D\x84\x9Ec\r\ntail\n".to_vec(), BLOCK);
    assert_eq!(file.text(1, (chars(5, 1), chars(16, 2))), "\u{FFFD}b𝄞c\r\nta");
    assert_eq!(file.text(2, (chars(5, 0), chars(5, 5))), "é\u{FFFD}b𝄞c");

    // UTF-16: the rows start at bytes 2 and 12.
    let file = File::new(utf_16("é𝄞b\ncd𝄞e"), BLOCK);
    assert_eq!(file.text(1, (chars(2, 1), chars(12, 3))), "𝄞b\ncd𝄞");

    // A line cut into rows: the second starts at byte 4096 and no line ending stands between them.
    let file = File::new("0123456789".repeat(900).into_bytes(), BLOCK);
    let next = |chars| TextEnd::Chars { row: Place { byte: 4096, continuation: true }, chars };
    assert_eq!(file.text(1, (next(5), next(15))), "1234567890");
    assert_eq!(file.text(2, (chars(0, 4094), next(3))), "45678");
}

// Breaks (bug): a silent cut; a clipboard with no bound; a bound on one of the file's bytes and the text only; a
// character cut in two; the exact size taken for too much.
#[test]
fn a_copy_is_cut_at_16_mib_of_the_file_or_of_the_text_at_a_whole_character() {
    let cut = |bytes: Vec<u8>, from: u64| {
        let file = File::new(bytes, MIB);
        file.copy(1, (TextEnd::Byte(from), TextEnd::Byte(u64::MAX)));
        let copied = file.copied().1.expect("a copy");
        (copied.text, copied.cut)
    };
    let (text, was_cut) = cut(vec![b'a'; 17 * MIB], 0);
    assert_eq!((text.len(), was_cut), (16 * MIB, true));
    let (text, was_cut) = cut(vec![b'a'; 16 * MIB], 0);
    assert_eq!((text.len(), was_cut), (16 * MIB, false), "exactly the bound");

    // 16 MiB is one byte more than whole three-byte characters.
    let (text, was_cut) = cut("€".repeat(6_000_000).into_bytes(), 0);
    assert!(was_cut && text == "€".repeat(5_592_405), "{} bytes", text.len());

    // Each invalid byte is three bytes of text: the text's bound.
    let (text, was_cut) = cut(vec![0xFF; 6 * MIB], 0);
    assert!(was_cut && text == "\u{FFFD}".repeat(5_592_405), "{} bytes", text.len());

    // UTF-16 ASCII is half its file: the file's bound.
    let (text, was_cut) = cut(utf_16(&"a".repeat(9 * MIB)), 2);
    assert!(was_cut && text == "a".repeat(8 * MIB), "{} bytes", text.len());
}

// Breaks (bug): a view frozen until a long copy ends.
#[test]
fn rows_asked_for_while_a_copy_runs_are_answered_before_it_ends() {
    let file = File::new(numbered(0..200), BLOCK);
    file.scanned();
    let held = 20 * BLOCK as u64;
    file.gate.hold(held);
    file.copy(5, ALL);
    file.gate.wait_for_read(held);
    file.thread.request(rows_at(Anchor::Byte(800), 0, 2));
    file.gate.release(held);
    loop {
        match file.replies.recv_timeout(CAP).expect("no reply") {
            Reply::Rows { top, .. } if top.byte == 800 => break,
            Reply::Copied { .. } => panic!("the copy ended first"),
            Reply::Failed(what, error) => panic!("the thread failed: {what:?}: {error}"),
            _ => {}
        }
    }
    let (seq, copied) = file.copied();
    assert_eq!((seq, copied.map(|copied| copied.text.into_bytes())), (5, Some(numbered(0..200))));
}

fn numbered(lines: std::ops::Range<u32>) -> Vec<u8> {
    lines.flat_map(|n| format!("{n:<7}\n").into_bytes()).collect()
}

// Breaks (bug): the older copy answered after, or instead of, the newer one: stale text on the clipboard.
#[test]
fn a_newer_copy_replaces_the_one_pending() {
    let file = File::new(numbered(0..200), BLOCK);
    file.scanned();
    let held = 20 * BLOCK as u64;
    file.gate.hold(held);
    file.copy(1, ALL);
    file.gate.wait_for_read(held);
    file.copy(2, (TextEnd::Byte(0), TextEnd::Byte(16)));
    file.gate.release(held);
    assert_eq!(file.text_of_next(), (2, "0      \n1      \n".to_string()));
    // Nothing of the first is left to come.
    assert_eq!(file.text(3, (TextEnd::Byte(8), TextEnd::Byte(16))), "1      \n");
}

impl File {
    fn text_of_next(&self) -> (u64, String) {
        let (seq, copied) = self.copied();
        (seq, copied.expect("a copy").text)
    }
}

/// Opens nothing: the file is not at its path.
fn missing() -> Open {
    Box::new(|| Err(io::ErrorKind::NotFound.into()))
}

// Breaks (bug): bytes of a rewritten file, cut at the old offsets, copied before the watch tells of the rewrite; a copy
// of a file that is gone; a copy dropped at every line of a growing log.
#[test]
fn a_copy_looks_at_the_file_before_it_is_answered() {
    let old = numbered(0..200);
    let file = File::new(old.clone(), BLOCK);
    file.scanned();
    let ends = (TextEnd::Byte(8), TextEnd::Byte(24));
    let appended = numbered(0..300);
    let rewritten = numbered(500..650);
    let looked = |seq, bytes: &[u8]| {
        file.copy_opening(seq, ends, opening(&file.gate, bytes, 1));
        let mut looks = Vec::new();
        loop {
            match file.replies.recv_timeout(CAP).expect("no answer to the copy") {
                Reply::Looked(looked) => looks.push(looked),
                Reply::Copied { seq: answered, copied } => {
                    assert_eq!(answered, seq);
                    return (looks, copied.map(|copied| copied.text));
                }
                Reply::Failed(what, error) => panic!("the thread failed: {what:?}: {error}"),
                _ => {}
            }
        }
    };
    let (looks, text) = looked(1, &appended);
    assert_eq!(text.as_deref(), Some("1      \n2      \n"), "appended: the copy goes on");
    assert!(matches!(looks[..], [Looked::Changed { refresh: Refresh::Extended, len: 2400 }]), "{looks:?}");

    let (looks, text) = looked(2, &rewritten);
    assert_eq!(text, None, "rewritten");
    assert!(matches!(looks[..], [Looked::Changed { refresh: Refresh::Rebuilt, len: 1200 }]), "{looks:?}");

    file.copy_opening(3, ends, missing());
    assert_eq!(file.copied(), (3, None), "gone");
    file.copy_opening(4, ends, missing());
    assert_eq!(file.copied(), (4, None), "still gone");
}

// Breaks (bug): a failed read that copies what was read before it, or says nothing.
#[test]
fn a_copy_that_cannot_be_read_says_so_and_gives_no_text() {
    let file = File::new(numbered(0..200), BLOCK);
    file.scanned();
    *file.gate.fail_from.lock().unwrap() = Some(20 * BLOCK as u64);
    file.copy(1, ALL);
    loop {
        match file.replies.recv_timeout(CAP).expect("no answer to the copy") {
            Reply::Failed(what, error) => {
                assert_eq!((what, error), (What::Copy(1), io::ErrorKind::Other));
                break;
            }
            Reply::Copied { .. } => panic!("copied"),
            _ => {}
        }
    }
    assert_eq!(file.text(2, (TextEnd::Byte(0), TextEnd::Byte(8))), "0      \n");
}

/// A line over 2 MiB behind 100 bytes: going on from the start it is cut at 100 + 4096 n, coming back from far down it at
/// 4096 n, so the rows of the two overlap.
fn cut_two_ways() -> (String, File) {
    let text = format!("{}\n{}\n", "h".repeat(99), "0123456789".repeat(300_000));
    let file = File::new(text.clone(), MIB);
    (text, file)
}

const FORWARD: u64 = 2_097_252;
const BACK: u64 = 2_097_152;

fn within(byte: u64, chars: usize) -> TextEnd {
    TextEnd::Chars { row: Place { byte, continuation: true }, chars }
}

// Breaks (bug): ends ordered by their rows where the rows overlap, so that nothing is copied over what the clipboard
// held.
#[test]
fn ends_in_overlapping_rows_are_copied_by_their_bytes() {
    let (text, file) = cut_two_ways();
    assert_eq!(file.text(1, (within(BACK, 2_000), within(FORWARD, 0))), text[2_097_252..2_099_152]);
    file.copy(2, (within(BACK, 100), within(FORWARD, 0)));
    assert_eq!(file.copied(), (2, None), "the same byte named twice: no empty text");
}

// Breaks (bug): a place or a word counted back into the part of the row before that the current row holds too.
#[test]
fn going_back_a_row_stops_where_the_row_began() {
    let (_, file) = cut_two_ways();
    let up = file.reach(within(FORWARD, 2_000), Reach::Rows(-1));
    assert_eq!(up, (within(BACK, 100), within(BACK, 100)));
    assert_eq!(file.reach(within(FORWARD, 0), Reach::Word), (within(BACK, 0), within(FORWARD, 129)));
}
