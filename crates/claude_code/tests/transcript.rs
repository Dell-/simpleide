//! The transcript reader's blocks and its follow.
mod common;

use std::fs;
use std::io::Write;

use claude_code::conversation::{Conversation, Entry};
use claude_code::record::{Record, Span};
use claude_code::transcript::{Reader, BLOCK_BYTES};
use common::*;
use serde_json::json;

fn span_of(record: &Record) -> Span {
    match record {
        Record::User { span, .. } => *span,
        other => panic!("not a user record: {other:?}"),
    }
}

/// `count` user lines of varying lengths (so block edges fall inside lines) and the span each must be read with.
fn varied_lines(count: usize, text_base: usize) -> (String, Vec<Span>) {
    let mut text = String::new();
    let mut spans = Vec::new();
    for i in 0..count {
        let line = user_line("s", FIRST, "/p", &"a".repeat(text_base + (i * 37) % 301));
        spans.push(Span { offset: text.len() as u64, len: (line.len() - 1) as u32 });
        text.push_str(&line);
    }
    (text, spans)
}

/// Break (bug): a record cut in two (or dropped, or doubled) at a block edge; a block not cut at a line
/// start; blocks in the wrong order; `tail` reading more than one block.
#[test]
fn blocks_are_cut_at_line_starts_and_joined_they_are_the_files_records() {
    let _serial = serial(); // the counting test of this binary reads /proc/self/io: no other test reads beside it
    let (text, spans) = varied_lines(3000, 200); // about 1 MiB
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.jsonl");
    fs::write(&path, &text).unwrap();
    let block = 50_000u64;

    let mut reader = Reader::with_block(&path, block);
    let last = reader.tail().unwrap();
    assert!(!last.is_empty());
    let first_offset = span_of(&last[0]).offset;
    assert!(first_offset >= text.len() as u64 - block, "tail starts inside the last block: {first_offset}");
    assert!(first_offset == 0 || text.as_bytes()[first_offset as usize - 1] == b'\n', "a block starts at a line start");
    assert_eq!(span_of(last.last().unwrap()), *spans.last().unwrap());

    let joined = read_records(&path, block);
    let got: Vec<Span> = joined.iter().map(span_of).collect();
    assert_eq!(got, spans, "no record cut, lost, doubled or reordered");
    // One read with a block bigger than the file gives the same records.
    assert_eq!(read_records(&path, 64 << 20), joined);
}

/// Break (bug): a half line returned (then returned again whole: doubled), a line returned twice, or the
/// complete line after a half one lost.
#[test]
fn follow_returns_each_appended_line_once_and_holds_back_a_half_line() {
    let _serial = serial(); // the counting test of this binary reads /proc/self/io: no other test reads beside it
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.jsonl");
    let (a, b, c) = (user_line("s", FIRST, "/p", "one"), user_line("s", FIRST, "/p", "two"), user_line("s", FIRST, "/p", "three"));
    fs::write(&path, &a).unwrap();
    let mut reader = Reader::open(&path);
    assert_eq!(reader.tail().unwrap().len(), 1);
    assert!(reader.follow().unwrap().is_empty(), "nothing appended");

    let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
    let (c_head, c_tail) = c.split_at(c.len() / 2);
    file.write_all(format!("{b}{c_head}").as_bytes()).unwrap();
    let got = reader.follow().unwrap();
    assert_eq!(got.iter().map(span_of).collect::<Vec<_>>(), vec![Span { offset: a.len() as u64, len: (b.len() - 1) as u32 }]);
    file.write_all(c_tail.as_bytes()).unwrap();
    let got = reader.follow().unwrap();
    let c_at = (a.len() + b.len()) as u64;
    assert_eq!(got.iter().map(span_of).collect::<Vec<_>>(), vec![Span { offset: c_at, len: (c.len() - 1) as u32 }]);
    assert!(reader.follow().unwrap().is_empty(), "the third line comes once");
}

/// Break (bug): after the file shrank, or was replaced by a longer one through a rename (a new inode),
/// `follow` stays at the old offset: the conversation frozen, or reads from the middle of a line.
#[test]
fn a_shrunk_or_replaced_file_is_read_again_from_its_start() {
    let _serial = serial(); // the counting test of this binary reads /proc/self/io: no other test reads beside it
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.jsonl");
    let lines: Vec<String> = (0..4).map(|i| user_line("s", FIRST, "/p", &format!("old line {i}"))).collect();
    fs::write(&path, lines.concat()).unwrap();
    let mut reader = Reader::open(&path);
    assert_eq!(reader.tail().unwrap().len(), 4);

    // Shrunk: rewritten with two shorter lines.
    let short: Vec<String> = (0..2).map(|i| user_line("s", FIRST, "/p", &format!("s{i}"))).collect();
    fs::write(&path, short.concat()).unwrap();
    assert!(!reader.restarted(), "nothing was followed since the tail");
    let got = reader.follow().unwrap();
    assert!(reader.restarted(), "a shrunk file: the caller must start over, not append");
    assert_eq!(got.iter().map(span_of).map(|s| s.offset).collect::<Vec<_>>(), vec![0, short[0].len() as u64]);
    assert!(reader.follow().unwrap().is_empty());
    assert!(!reader.restarted(), "an ordinary follow after the restart");

    // Replaced: a new file renamed over it, longer than the old one.
    let long: Vec<String> = (0..8).map(|i| user_line("s", FIRST, "/p", &format!("the replacement, longer line {i}"))).collect();
    let other = dir.path().join("new.jsonl");
    fs::write(&other, long.concat()).unwrap();
    fs::rename(&other, &path).unwrap();
    let got = reader.follow().unwrap();
    assert!(reader.restarted(), "a replaced file: the caller must start over, not append");
    assert_eq!(got.len(), 8, "all lines of the replacement");
    assert_eq!(span_of(&got[0]).offset, 0);
    assert!(reader.follow().unwrap().is_empty());
}

/// Break (bug): the 48 MB session held in memory (the tool results' bodies and the image kept beside their
/// spans), or the first `tail` reading more than 4 MiB.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "counts bytes through /proc/self/io")]
fn a_48_mb_session_is_read_in_blocks_and_keeps_far_less_than_it_is() {
    let _serial = serial();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("big.jsonl");
    let mut out = std::io::BufWriter::new(fs::File::create(&path).unwrap());
    let filler = jline(&json!({"type": "api-request", "sessionId": "s", "blob": "f".repeat(40_000)}));
    let mut written = 0u64;
    fn put(out: &mut std::io::BufWriter<fs::File>, written: &mut u64, line: &str) {
        out.write_all(line.as_bytes()).unwrap();
        *written += line.len() as u64;
    }
    let mut bodies = 0usize;
    for i in 0..200 {
        put(&mut out, &mut written, &user_346(&format!("question {i}"), json!({})));
        put(&mut out, &mut written, &assistant_blocks(json!([{"type": "text", "text": format!("answer {i}")}])));
        for _ in 0..5 {
            put(&mut out, &mut written, &filler);
        }
        if i % 25 == 0 && bodies < 8 {
            let id = format!("toolu_{i}");
            put(&mut out, &mut written, &tool_call(&id, "Read", json!({"file_path": format!("/p/f{i}.txt")})));
            put(&mut out, &mut written, &tool_result(&id, &"b".repeat(1 << 20)));
            bodies += 1;
        }
        if i == 100 {
            let image = json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "A".repeat(1 << 20)}});
            put(&mut out, &mut written, &user_346("look", json!({"message": {"role": "user", "content": [{"type": "text", "text": "look"}, image]}})));
        }
    }
    while written < 48_000_000 {
        put(&mut out, &mut written, &filler);
    }
    out.flush().unwrap();
    drop(out);
    let file_len = fs::metadata(&path).unwrap().len();
    assert_eq!(bodies, 8);

    let mut reader = Reader::open(&path);
    let before_read = bytes_read();
    let last = reader.tail().unwrap();
    let first_read = bytes_read() - before_read;
    assert!(first_read <= BLOCK_BYTES + SLACK, "the first tail read {first_read} bytes");
    let mut conversation = Conversation::from(last);
    let mut reached_start = false;
    for _ in 0..40 {
        let earlier = reader.before().unwrap();
        if earlier.is_empty() {
            reached_start = true;
            break;
        }
        conversation.prepend(earlier);
    }
    assert!(reached_start, "`before` ends at the file's start");

    let text_kept: usize = conversation
        .entries()
        .iter()
        .map(|e| match e {
            Entry::Message { text, .. } | Entry::Reply { text, .. } => text.len(),
            Entry::Tool { verb, target, summary, .. } => verb.len() + target.len() + summary.len(),
            Entry::Unknown { kind, .. } => kind.len(),
            _ => 0,
        })
        .sum();
    let kept = conversation.kept_bytes();
    assert!(conversation.entries().len() >= 400, "the questions and answers are there");
    assert!(kept < 3 * file_len as usize, "kept {kept} of {file_len}");
    let bound = text_kept + 8 * 1024 * conversation.entries().len();
    assert!(kept < bound, "kept {kept}, the text {text_kept} plus 8 KiB per entry is {bound}: the 9 MiB of bodies are not kept");
}

/// Break (bug): a line longer than the block makes `tail` / `before` return nothing, and `before` stalls
/// there, so the lines before it (and, when it is the last line, the whole conversation) are lost silently.
#[test]
fn a_line_longer_than_the_block_is_read_whole_and_nothing_before_it_is_lost() {
    let _serial = serial();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.jsonl");
    let short = |n: usize| user_line("s", FIRST, "/p", &format!("short line {n}"));
    let long = user_line("s", FIRST, "/p", &"L".repeat(5000));
    // (b) A, B (long), C and some more before them.
    let lines = [short(1), short(2), long.clone(), short(3)];
    let mut spans = Vec::new();
    let mut at = 0u64;
    for line in &lines {
        spans.push(Span { offset: at, len: (line.len() - 1) as u32 });
        at += line.len() as u64;
    }
    fs::write(&path, lines.concat()).unwrap();
    let mut reader = Reader::with_block(&path, 1000);
    assert!(!reader.tail().unwrap().is_empty(), "the last block holds the last line");
    let got: Vec<Span> = read_records(&path, 1000).iter().map(span_of).collect();
    assert_eq!(got, spans, "the long line in the middle: all four lines, in order");

    // (a) The long line is the last one.
    let lines = [short(1), short(2), long.clone()];
    let mut spans = Vec::new();
    let mut at = 0u64;
    for line in &lines {
        spans.push(Span { offset: at, len: (line.len() - 1) as u32 });
        at += line.len() as u64;
    }
    fs::write(&path, lines.concat()).unwrap();
    let mut reader = Reader::with_block(&path, 1000);
    let last = reader.tail().unwrap();
    assert!(!last.is_empty(), "the last line is longer than the block: tail still returns it");
    assert_eq!(span_of(last.last().unwrap()), *spans.last().unwrap());
    let got: Vec<Span> = read_records(&path, 1000).iter().map(span_of).collect();
    assert_eq!(got, spans, "the long line last: all three lines, in order");
}

/// A file that shrank to nothing between two reads is no crash: `before` and `tail` return no records.
#[test]
fn a_file_that_shrank_to_empty_before_a_read_gives_no_records_and_no_panic() {
    let _serial = serial();
    let (text, _) = varied_lines(40, 200);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.jsonl");
    fs::write(&path, &text).unwrap();
    let mut reader = Reader::with_block(&path, 2000);
    assert!(!reader.tail().unwrap().is_empty());
    fs::write(&path, "").unwrap();
    assert!(reader.before().unwrap().is_empty());
    assert!(reader.tail().unwrap().is_empty());
}
