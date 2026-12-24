//! Subagent calls in the conversation. The call's shape is invented in the 2.1.341
//! style, as no recorded transcript holds one: an assistant `Task` tool call, and its result row carrying
//! `toolUseResult.agentId`; the subagent's lines are in `<transcript stem>/subagents/agent-<id>.jsonl`.
mod common;

use std::fs;
use std::path::PathBuf;

use claude_code::conversation::{Conversation, Entry, Unavailable};
use common::*;
use serde_json::json;

/// The main transcript: a prompt, the `Task` call, its result and a closing reply (lines 1-4).
fn main_lines() -> Vec<String> {
    main_lines_with("a1")
}

fn main_lines_with(agent_id: &str) -> Vec<String> {
    vec![
        user_346("Run the search", json!({})),
        tool_call("toolu_1", "Task", json!({"description": "Search the tests", "subagent_type": "Explore", "prompt": "find them"})),
        jline(&json!({
            "type": "user", "uuid": "r-made", "sessionId": "s", "timestamp": LATER, "cwd": "/p", "version": "2.1.346",
            "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "toolu_1", "content": "Found 3 tests"}]},
            "toolUseResult": {"status": "completed", "agentId": agent_id, "content": [{"type": "text", "text": "Found 3 tests"}]}
        })),
        assistant_blocks(json!([{"type": "text", "text": "Done"}])),
    ]
}

/// The subagent's file: `n` lines, user and assistant in turn, each text `pad` bytes long after its tag.
fn subagent_lines(n: usize, pad: usize) -> String {
    (0..n)
        .map(|i| {
            let text = format!("{}{i}{}", if i % 2 == 0 { "q" } else { "a" }, "x".repeat(pad));
            if i % 2 == 0 { user_line("s", FIRST, "/p", &text) } else { assistant_line("s", FIRST, "/p", &text) }
        })
        .collect()
}

struct Session {
    _tmp: tempfile::TempDir,
    transcript: PathBuf,
}

/// A transcript with `main_lines` and, when `sub` is given, the subagent's file beside it.
fn session(sub: Option<String>) -> Session {
    let tmp = tempfile::tempdir().unwrap();
    let transcript = tmp.path().join("s.jsonl");
    fs::write(&transcript, main_lines().concat()).unwrap();
    if let Some(text) = sub {
        let dir = tmp.path().join("s/subagents");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("agent-a1.jsonl"), text).unwrap();
    }
    Session { _tmp: tmp, transcript }
}

fn the_call(conversation: &Conversation) -> &claude_code::conversation::Subagent {
    let calls: Vec<_> = conversation.entries().iter().filter_map(|e| if let Entry::Subagent(s) = e { Some(s) } else { None }).collect();
    assert_eq!(calls.len(), 1, "{:?}", conversation.entries());
    calls[0]
}

/// Break (bug): the subagent's lines drowning the main conversation, or the call shown as a plain tool line
/// plus a loose result. Also pins the call's id, description and result summary (the call joined to its result).
#[test]
fn a_subagent_call_is_one_entry_and_its_twenty_lines_are_not_in_the_conversation() {
    let s = session(Some(subagent_lines(20, 0)));
    let conversation = read_conversation(&s.transcript);
    let entries = conversation.entries();
    assert_eq!(entries.len(), 3, "the prompt, the call with its result, the reply: {entries:?}");
    assert!(matches!(entries[0], Entry::Message { .. }) && matches!(entries[2], Entry::Reply { .. }), "{entries:?}");
    let call = the_call(&conversation);
    assert_eq!((call.agent_id.as_str(), call.description.as_str(), call.summary.as_str()), ("a1", "Search the tests", "Found 3 tests"));
    assert_eq!(call.span, line_span(&s.transcript, 2));
    assert_eq!(call.result, Some(line_span(&s.transcript, 3)));
    assert!(!entries.iter().any(|e| matches!(e, Entry::Tool { .. })), "no loose tool line for the call: {entries:?}");
}

/// Break (bug): `open` returning nothing, or only part of the file, or the lines in another order.
#[test]
fn opening_a_subagent_returns_its_twenty_lines_in_order() {
    let s = session(Some(subagent_lines(20, 0)));
    let conversation = read_conversation(&s.transcript);
    let opened = the_call(&conversation).open(&s.transcript).expect("the file is there");
    let texts: Vec<String> = opened
        .entries()
        .iter()
        .map(|e| match e {
            Entry::Message { text, .. } | Entry::Reply { text, .. } => text.clone(),
            other => panic!("only messages and replies in the file: {other:?}"),
        })
        .collect();
    let expected: Vec<String> = (0..20).map(|i| format!("{}{i}", if i % 2 == 0 { "q" } else { "a" })).collect();
    assert_eq!(texts, expected);
}

/// Break (bug): reading every subagent file while building the conversation (eager read).
/// 20 lines of 30 KiB are 600 KiB: building reads the main transcript only; `open` reads the file.
#[test]
fn the_subagent_file_is_not_read_until_it_is_opened() {
    let _guard = serial();
    let s = session(Some(subagent_lines(20, 30 * 1024)));
    let size = fs::metadata(s._tmp.path().join("s/subagents/agent-a1.jsonl")).unwrap().len();
    assert!(size > 600_000, "the fixture is big: {size}");

    let before = bytes_read();
    let conversation = read_conversation(&s.transcript);
    let built = bytes_read() - before;
    assert!(built < size / 4, "building read {built} bytes of a {size}-byte subagent file");

    let before = bytes_read();
    let opened = the_call(&conversation).open(&s.transcript).unwrap();
    let opening = bytes_read() - before;
    assert_eq!(opened.entries().len(), 20);
    assert!(opening >= size, "opening read {opening} of {size} bytes");
}

fn assert_intact_but_unavailable(s: &Session) {
    let conversation = read_conversation(&s.transcript);
    assert_eq!(conversation.entries().len(), 3, "the rest of the conversation is intact: {:?}", conversation.entries());
    assert!(matches!(&conversation.entries()[2], Entry::Reply { text, .. } if text == "Done"));
    assert_eq!(the_call(&conversation).open(&s.transcript).map(|c| c.entries().len()), Err(Unavailable));
}

/// Break (bug): a missing subagent file failing the whole session read, or `open` panicking or returning an
/// empty conversation as if it were read.
#[test]
fn a_missing_subagent_file_leaves_the_call_and_the_rest_and_opens_as_unavailable() {
    assert_intact_but_unavailable(&session(None));
}

/// Break (bug): an unreadable subagent file (here a folder in its place) treated as a readable empty one.
#[test]
fn an_unreadable_subagent_file_is_unavailable_too() {
    let s = session(None);
    fs::create_dir_all(s._tmp.path().join("s/subagents/agent-a1.jsonl")).unwrap();
    assert_intact_but_unavailable(&s);
}

/// Break (bug): a result's `agentId` used as a file name unchecked: `../x` or an id longer
/// than 64 characters opens a file outside `subagents/agent-<id>.jsonl` (AR-26's name rule for a read). The file exists in
/// both cases, so only the check makes the call unavailable; the entry itself stays.
#[test]
fn an_agent_id_that_is_not_a_plain_name_never_opens_a_file() {
    for id in ["../x".to_string(), "a".repeat(65), "a/b".to_string(), String::new()] {
        let tmp = tempfile::tempdir().unwrap();
        let transcript = tmp.path().join("s.jsonl");
        fs::write(&transcript, main_lines_with(&id).concat()).unwrap();
        let line = user_line("s", FIRST, "/p", "secret");
        let subagents = tmp.path().join("s/subagents");
        fs::create_dir_all(subagents.join("agent-..")).unwrap();
        fs::write(subagents.join("agent-../x.jsonl"), &line).unwrap();
        fs::write(subagents.join(format!("agent-{}.jsonl", id.replace('/', "_"))), &line).unwrap();
        let conversation = read_conversation(&transcript);
        assert_eq!(conversation.entries().len(), 3, "{id:?}");
        assert_eq!(the_call(&conversation).open(&transcript).map(|c| c.entries().len()), Err(Unavailable), "{id:?}");
    }
}

/// Break (bug): a call whose result has no `agentId` (still running) guessing a file; it is unavailable.
#[test]
fn a_call_without_a_result_is_unavailable() {
    let tmp = tempfile::tempdir().unwrap();
    let transcript = tmp.path().join("s.jsonl");
    let lines = main_lines();
    fs::write(&transcript, [lines[0].clone(), lines[1].clone()].concat()).unwrap();
    let conversation = read_conversation(&transcript);
    let call = the_call(&conversation);
    assert_eq!((call.result, call.summary.as_str()), (None, ""));
    assert_eq!(call.open(&transcript).map(|c| c.entries().len()), Err(Unavailable));
}
