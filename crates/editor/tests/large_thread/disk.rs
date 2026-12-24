//! The look of a large tab's thread at its changed file, and the walk of a `Reveal` into a very long line.

use std::time::UNIX_EPOCH;

use editor::large::{Looked, MakeHighlighter, Open, Refresh};

use super::*;

/// Opens `bytes` as the file of identity `id`; the stamp follows the length, so the same bytes have the same stamp.
pub(super) fn opening(gate: &Arc<Gate>, bytes: &[u8], id: u64) -> Open {
    let source = Gated(bytes.to_vec(), gate.clone());
    Box::new(move || {
        let len = source.0.len() as u64;
        let stamp = Stamp { len, modified: UNIX_EPOCH + Duration::from_secs(len), id: Some(id) };
        Ok((Box::new(source) as Box<dyn Source + Send>, stamp))
    })
}

pub(super) fn thread_opening(open: Open, block: usize) -> (LargeThread, mpsc::Receiver<Reply>) {
    thread_opening_in(open, block, Box::new(|| None))
}

fn thread_opening_in(open: Open, block: usize, language: MakeHighlighter) -> (LargeThread, mpsc::Receiver<Reply>) {
    let (send, replies) = mpsc::channel();
    let setup = Setup { block, step: 4, cache_bound: 1 << 20, ..Setup::PRODUCT };
    let thread = LargeThread::spawn(open, setup, language, move |reply| {
        let _ = send.send(reply);
    })
    .unwrap();
    (thread, replies)
}

fn look(thread: &LargeThread, open: Open) {
    thread.request(Request::Look { open });
}

fn looked(replies: &mpsc::Receiver<Reply>) -> Looked {
    for _ in 0..200 {
        if let Reply::Looked(looked) = replies.recv_timeout(CAP).expect("no reply") {
            return looked;
        }
    }
    panic!("no look answered in 200 replies");
}

fn lines_counted(replies: &mpsc::Receiver<Reply>) -> u64 {
    for _ in 0..200 {
        if let Reply::Scanned { lines: Some(lines), .. } = replies.recv_timeout(CAP).expect("no reply") {
            return lines;
        }
    }
    panic!("the scan did not end");
}

fn numbered(lines: std::ops::Range<u32>) -> Vec<u8> {
    lines.flat_map(|n| format!("{n:<7}\n").into_bytes()).collect()
}

// Breaks (bug): a rebuild of a 4 GB log at each appended line; a UTF-16 count off by the unit cut in half at the old
// end.
#[test]
fn a_look_at_a_grown_file_scans_on_from_where_it_was() {
    let text = |lines: u32| -> Vec<u8> {
        let text: String = (0..lines).map(|n| format!("{n:<7}\n")).collect();
        format!("\u{FEFF}{text}").encode_utf16().flat_map(u16::to_le_bytes).collect()
    };
    let gate = Arc::new(Gate::default());
    let new = text(300);
    // The old file ends in the middle of a unit.
    let old = new[..2 + 200 * 16 + 1].to_vec();
    let (thread, replies) = thread_opening(opening(&gate, &old, 1), BLOCK);
    thread.request(rows_at(Anchor::Byte(0), 0, 3));
    assert_eq!(lines_counted(&replies), 201);
    gate.reads.lock().unwrap().clear();
    look(&thread, opening(&gate, &new, 1));
    assert_eq!(looked(&replies), Looked::Changed { refresh: Refresh::Extended, len: new.len() as u64 });
    assert_eq!(lines_counted(&replies), 301);
    let reads = gate.reads.lock().unwrap().clone();
    // The first block again, to tell that the start is the same, then from the old end on.
    assert!(reads.iter().all(|&at| at == 2 || at >= old.len() as u64 - BLOCK as u64), "{reads:?}");
}

// Breaks (bug): a handle held on a deleted file; a file that comes back never read again; the unchanged file opened anew
// for nothing.
#[test]
fn a_look_tells_an_unchanged_a_gone_and_a_returned_file_apart() {
    let gate = Arc::new(Gate::default());
    let bytes = numbered(0..200);
    let (thread, replies) = thread_opening(opening(&gate, &bytes, 1), BLOCK);
    thread.request(rows_at(Anchor::Byte(0), 0, 3));
    assert_eq!(lines_counted(&replies), 201);
    look(&thread, opening(&gate, &bytes, 1));
    assert_eq!(looked(&replies), Looked::Same);
    look(&thread, Box::new(|| Err(io::ErrorKind::PermissionDenied.into())));
    assert_eq!(looked(&replies), Looked::Same, "there is something, which cannot be read");
    look(&thread, Box::new(|| Err(io::ErrorKind::NotFound.into())));
    assert_eq!(looked(&replies), Looked::Gone);

    // A request that was on its way is left without an answer: nothing is shown in its place.
    thread.request(rows_at(Anchor::Byte(800), 0, 3));
    thread.request(reveal(100, 0, 3));
    let silence = replies.recv_timeout(Duration::from_millis(200));
    assert!(silence.is_err(), "{silence:?}");
    look(&thread, opening(&gate, &bytes, 1));
    let next = replies.recv_timeout(CAP).expect("no reply");
    let kept = Looked::Changed { refresh: Refresh::Kept, len: 1600 };
    assert!(matches!(next, Reply::Looked(looked) if looked == kept), "{next:?}");
    thread.request(rows_at(Anchor::Byte(800), 0, 3));
    assert_eq!(view(&replies).texts, ["100", "101", "102"]);
}

// Breaks (bug): the old version read forever; the encoding of the old version put on the new one; the old view sent
// again over the new file.
#[test]
fn a_replaced_file_is_read_through_the_new_handle_from_the_start() {
    let gate = Arc::new(Gate::default());
    gate.hold(2 * BLOCK as u64);
    let (thread, replies) = thread_opening(opening(&gate, &numbered(0..200), 1), BLOCK);
    // Rows without numbers, which the thread would send again as the scan passes them.
    thread.request(rows_at(Anchor::End, 0, 3));
    gate.wait_for_read(2 * BLOCK as u64);
    let new: Vec<u8> = "\u{FEFF}one\ntwo\nthree\n".encode_utf16().flat_map(u16::to_le_bytes).collect();
    // Asked of the old version, past the end of the new one.
    thread.request(rows_at(Anchor::Byte(1500), 0, 3));
    look(&thread, opening(&gate, &new, 2));
    gate.release(2 * BLOCK as u64);
    assert_eq!(looked(&replies), Looked::Changed { refresh: Refresh::Rebuilt, len: new.len() as u64 });
    for _ in 0..200 {
        match replies.recv_timeout(CAP).expect("no reply") {
            Reply::Rows { rows, .. } => panic!("rows nobody asked for: {rows:?}"),
            Reply::Failed(what, error) => panic!("a failure nobody asked for: {what:?}: {error}"),
            Reply::Scanned { lines: Some(lines), .. } => {
                assert_eq!(lines, 4);
                thread.request(rows_at(Anchor::Byte(0), 0, 3));
                assert_eq!(view(&replies).texts, ["one", "two", "three"]);
                return;
            }
            _ => {}
        }
    }
    panic!("the scan did not end");
}

// Breaks (bug): a thread busy for the whole of a very long line.
#[test]
fn rows_asked_for_during_the_walk_into_a_long_line_come_first_and_end_it() {
    const WALK_BLOCK: usize = 64 * 1024;
    let gate = Arc::new(Gate::default());
    let mut bytes = vec![b'x'; 8 << 20];
    bytes.push(b'\n');
    let halfway = 4 << 20;
    gate.hold(halfway);
    let (thread, replies) = thread_opening(opening(&gate, &bytes, 1), WALK_BLOCK);
    thread.request(reveal(0, (8 << 20) - 1, 5));
    gate.wait_for_read(halfway);
    thread.request(rows_at(Anchor::Byte(0), 0, 2));
    gate.release(halfway);
    assert_eq!(view(&replies).seq, 1, "the rows, not the reveal");
    for _ in 0..1_000 {
        match replies.recv_timeout(CAP).expect("no reply") {
            Reply::Rows { seq, .. } => assert_eq!(seq, 1),
            Reply::Scanned { lines: Some(_), .. } => return,
            _ => {}
        }
    }
    panic!("the scan did not end");
}

/// Whether each row of the request `seq`, ten rows from line 100, is coloured as a comment.
fn commented(thread: &LargeThread, replies: &mpsc::Receiver<Reply>, seq: u64) -> Vec<bool> {
    thread.request(Request::Rows { seq, at: Anchor::Line(100), move_by: 0, count: 10, full: 10 });
    for _ in 0..200 {
        match replies.recv_timeout(CAP).expect("no reply") {
            Reply::Rows { seq: answered, spans, .. } if answered == seq => {
                return spans.iter().map(|row| row.iter().any(|span| span.class == "comment")).collect();
            }
            _ => {}
        }
    }
    panic!("no rows in 200 replies");
}

// Breaks (bug): the colours of the new version started from the state kept for a line of the old one.
#[test]
fn the_colours_start_anew_with_a_replaced_file() {
    let rust = || -> MakeHighlighter {
        Box::new(|| {
            let all = Box::leak(Box::new(languages()));
            let rust = all.iter().find(|language| language.files.extensions.contains(&"rs"));
            rust.map(|language| Box::new(language) as Box<dyn LineHighlight>)
        })
    };
    let code = "let a = 1;\n".repeat(200);
    let gate = Arc::new(Gate::default());
    let old = format!("/*\n{code}");
    let (thread, replies) = thread_opening_in(opening(&gate, old.as_bytes(), 1), BLOCK, rust());
    thread.request(rows_at(Anchor::Byte(0), 0, 3));
    scan_done(&replies);
    assert_eq!(commented(&thread, &replies, 2), [true; 10], "inside the unclosed comment");
    look(&thread, opening(&gate, code.as_bytes(), 2));
    assert!(matches!(looked(&replies), Looked::Changed { refresh: Refresh::Rebuilt, .. }));
    scan_done(&replies);
    assert_eq!(commented(&thread, &replies, 3), [false; 10]);
}
