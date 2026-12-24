//! The conversation built from a transcript.
mod common;

use claude_code::conversation::Entry;
use claude_code::record::Span;
use common::*;
use serde_json::json;

const PROMPT: &str = "Reply with the single word OK.";

fn spans_of_messages(conversation: &claude_code::conversation::Conversation) -> Vec<Span> {
    conversation.entries().iter().filter(|e| matches!(e, Entry::Message { .. })).map(Entry::span).collect()
}

/// Break (bug): every bookkeeping row (`api-request`, `cost-state`, `attachment`, `queue-operation`,
/// `system`, ...) drawn as an unknown entry, or as an entry at all. A bug: 46 records in, 2 out.
#[test]
fn a_one_prompt_session_is_the_prompt_and_the_answer_and_nothing_else() {
    let conversation = read_conversation(&fixture_session("2.1.346", ONE_PROMPT));
    let entries = conversation.entries();
    assert_eq!(entries.len(), 2, "46 records in, 2 entries out: {entries:?}");
    assert!(matches!(&entries[0], Entry::Message { text, .. } if text == PROMPT), "{:?}", entries[0]);
    assert!(matches!(&entries[1], Entry::Reply { text, .. } if text == "OK"), "{:?}", entries[1]);
}

/// Break (bug): `queue-operation`, `compact_boundary`, `turn_duration` rows or a harness row
/// become `Unknown`; a prompt is lost. The user's messages are the typed and the queued prompts only.
#[test]
fn the_other_fixture_sessions_have_no_unknown_entries_and_their_prompts_only_as_messages() {
    let bang = read_conversation(&fixture_session("2.1.346", BANG));
    assert_eq!(unknown_kinds(&bang), Vec::<&str>::new());
    assert_eq!(messages(&bang), Vec::<&str>::new(), "`!` rows are local rows, not messages");

    let denied_path = fixture_session("2.1.346", DENIED);
    let denied = read_conversation(&denied_path);
    assert_eq!(unknown_kinds(&denied), Vec::<&str>::new());
    // Lines 9 (typed) and 43 (queued, after two `queue-operation` rows) are the user's; 39 (tool result) and 41
    // (harness) are not.
    assert_eq!(spans_of_messages(&denied), vec![line_span(&denied_path, 9), line_span(&denied_path, 43)]);
    let tools: Vec<_> = denied.entries().iter().filter(|e| matches!(e, Entry::Tool { .. })).collect();
    assert_eq!(tools.len(), 1);
    assert!(matches!(tools[0], Entry::Tool { verb, target, .. } if verb == "Write" && target == "/p/probe.txt"), "{:?}", tools[0]);

    let compacted_path = fixture_session("2.1.346", COMPACTED);
    let compacted = read_conversation(&compacted_path);
    assert_eq!(unknown_kinds(&compacted), Vec::<&str>::new());
    let expected: Vec<Span> = [9, 53, 59, 66, 107].iter().map(|n| line_span(&compacted_path, *n)).collect();
    assert_eq!(spans_of_messages(&compacted), expected);
}

/// Break (bug): one of the three clauses of the user's-message rule missing (`toolUseResult`,
/// `isMeta`, `isCompactSummary`; every recorded row has `rowSource` as well, so only made rows tell them apart), the
/// marker rule not winning over a missing `promptSource`, or a `system` row of an unknown subtype drawn.
#[test]
fn each_marker_alone_makes_a_user_row_no_message_and_no_marker_makes_it_one() {
    for (flag, value) in [("toolUseResult", json!("x")), ("isMeta", json!(true)), ("isCompactSummary", json!(true))] {
        let row = user_346("some text", json!({"promptSource": null, flag: value}));
        let (_d, _p, conversation) = conversation_of(&[row]);
        assert_eq!(messages(&conversation), Vec::<&str>::new(), "a row with `{flag}` alone");
        assert_eq!(unknown_kinds(&conversation), Vec::<&str>::new(), "a row with `{flag}` alone is placed");
    }
    // Text, none of the four flags, no `promptSource`: the user's message.
    let (_d, _p, conversation) = conversation_of(&[user_346("typed by the user", json!({"promptSource": null}))]);
    assert_eq!(messages(&conversation), vec!["typed by the user"]);

    // A `system` row of a subtype outside the table is hidden, not `Unknown`.
    let system = jline(&json!({
        "type": "system", "subtype": "zz-invented-subtype", "uuid": "s1", "sessionId": "s", "timestamp": FIRST,
        "cwd": "/p", "version": "2.1.346", "content": "x"
    }));
    let (_d, _p, conversation) = conversation_of(&[system]);
    assert!(conversation.entries().is_empty(), "{:?}", conversation.entries());
}

/// Break (bug): Claude Code's `pasted_content` wrapper, or the blank lines before it,
/// in the user's message; the pasted tabs (four spaces in the file) or the code block changed.
#[test]
fn a_paste_arrives_without_its_wrapper_and_as_the_user_pasted_it() {
    let path = fixture_session("2.1.346", COMPACTED);
    let conversation = read_conversation(&path);
    let at = |line: usize| {
        let span = line_span(&path, line);
        conversation.entries().iter().find_map(|e| match e {
            Entry::Message { text, span: s, .. } if *s == span => Some(text.clone()),
            _ => None,
        })
    };
    let one_line = at(53).expect("line 53 is a message");
    assert!(!one_line.contains("pasted_content"), "{one_line}");
    assert_eq!(one_line, one_line.trim_start(), "no blank lines before the paste");
    assert!(one_line.starts_with("Reply with the single word OK. Filler sentence number 1."), "{one_line}");
    assert!(one_line.trim_end().ends_with("Filler sentence number 35."), "{one_line}");

    let code = at(59).expect("line 59 is a message");
    assert!(!code.contains("pasted_content"), "{code}");
    assert_eq!(code, code.trim_start());
    // The first word is Ukrainian (U+0412 U+0456 ...); the code block keeps its four-space tabs.
    assert!(code.starts_with("\u{412}\u{456}\u{434}\u{43f}"), "{code}");
    assert!(code.contains("\n```rust\nfn main() {\n    println!(\""), "{code}");
    assert!(code.trim_end().ends_with("\");\n        let x = 1;\n}\n```"), "{code}");
}

/// Break (bug): `[Image #1]` left in the shown text, or `imagePasteIds` dropped
/// (attachments need it).
#[test]
fn an_image_mark_is_removed_from_the_text_and_its_number_kept_as_data() {
    let row = user_346(
        "unused",
        json!({
            "imagePasteIds": [1, 2],
            "message": {"role": "user", "content": [
                {"type": "text", "text": "[Image #1][Image #2]> a quoted line\nReply with the single word OK."},
                {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "iVBORw0KGgo="}}
            ]}
        }),
    );
    let (_d, _p, conversation) = conversation_of(&[row]);
    assert_eq!(conversation.entries().len(), 1);
    match &conversation.entries()[0] {
        Entry::Message { text, image_ids, .. } => {
            assert_eq!(text, "> a quoted line\nReply with the single word OK.");
            assert_eq!(image_ids, &vec![1, 2]);
        }
        other => panic!("not a message: {other:?}"),
    }
}

/// Break (bug): the assistant's Markdown changed on the way (trimmed, unescaped, re-wrapped).
#[test]
fn an_answer_keeps_its_markdown_source_byte_for_byte() {
    let markdown = "# A heading\n\n- item one\n- item two\n\n```rust\nfn main() {\n    let s = \"a\\tb\";\n}\n```\n";
    let (_d, _p, conversation) = conversation_of(&[assistant_blocks(json!([{"type": "text", "text": markdown}]))]);
    assert_eq!(conversation.entries().len(), 1);
    assert!(matches!(&conversation.entries()[0], Entry::Reply { text, .. } if text == markdown), "{:?}", conversation.entries());
}

/// Break (bug): the result body kept in memory beside its span; the call and its result
/// not joined; the span not the result's line. A bug: a 1 MiB body must cost under 8 KiB.
#[test]
fn a_tool_line_names_verb_target_and_a_short_result_and_keeps_the_body_on_disk() {
    let body = format!("first line of the file\n{}", "x".repeat(1 << 20));
    let lines = [
        user_346(PROMPT, json!({})),
        tool_call("toolu_1", "Read", json!({"file_path": "/p/src/main.rs"})),
        tool_result("toolu_1", &body),
    ];
    let (_dir, path, conversation) = conversation_of(&lines);
    let tools: Vec<&Entry> = conversation.entries().iter().filter(|e| matches!(e, Entry::Tool { .. })).collect();
    assert_eq!(tools.len(), 1, "{:?}", conversation.entries().len());
    let Entry::Tool { verb, target, summary, result, .. } = tools[0] else { unreachable!() };
    assert_eq!(verb, "Read");
    assert_eq!(target, "/p/src/main.rs");
    assert!(summary.contains("first line of the file"), "the short result: {summary:.100}");
    assert!(summary.len() < 1024, "the short result is short: {} bytes", summary.len());
    assert!(tools[0].kept_bytes() < 8 * 1024, "kept {} bytes for a 1 MiB result", tools[0].kept_bytes());
    // The result row is no entry of its own; the span reaches the full body.
    assert_eq!(conversation.entries().len(), 2);
    let span = result.expect("the result's span");
    let raw = std::fs::read_to_string(&path).unwrap();
    let want = raw.lines().nth(2).unwrap();
    assert_eq!(span, line_span(&path, 3));
    assert_eq!(claude_code::transcript::Reader::open(&path).read_span(span).unwrap(), want);
}

/// Break (bug): one bad line (invented kind, not JSON) loses or reorders the conversation; the
/// unknown entry loses its kind or its span; a truncated last line shown.
#[test]
fn bad_lines_are_unknown_entries_in_place_and_the_messages_around_them_are_unchanged() {
    let first = user_346("first", json!({}));
    let invented = "{\"type\":\"zz-invented-kind\",\"x\":1}\n".to_string();
    let second = user_346("second", json!({}));
    let garbage = "this is not json\n".to_string();
    let reply = assistant_blocks(json!([{"type": "text", "text": "answer"}]));
    let partial = "{\"type\":\"assistant\",\"uuid\":\"u6\",\"times";
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.jsonl");
    std::fs::write(&path, [&first, &invented, &second, &garbage, &reply, &partial.to_string()].map(String::as_str).concat()).unwrap();
    let conversation = read_conversation(&path);
    let entries = conversation.entries();
    assert_eq!(entries.len(), 5, "{entries:?}");
    assert!(matches!(&entries[0], Entry::Message { text, .. } if text == "first"));
    let at = first.len() as u64;
    assert_eq!(entries[1], Entry::Unknown { kind: "zz-invented-kind".into(), span: Span { offset: at, len: (invented.len() - 1) as u32 } });
    assert!(matches!(&entries[2], Entry::Message { text, .. } if text == "second"));
    let at = (first.len() + invented.len() + second.len()) as u64;
    assert_eq!(entries[3], Entry::Unknown { kind: String::new(), span: Span { offset: at, len: (garbage.len() - 1) as u32 } });
    assert!(matches!(&entries[4], Entry::Reply { text, .. } if text == "answer"));
}

/// Break (bug): a string comparison marking 2.1.99 newer, or missing 2.1.1000. Both answers needed.
#[test]
fn a_version_above_the_newest_fixture_marks_the_conversation_newer_by_numeric_parts() {
    let newer_of = |version: &str| {
        let (_d, _p, conversation) = conversation_of(&[user_346("hello", json!({"version": version}))]);
        conversation.newer()
    };
    for version in ["2.1.347", "2.1.1000", "2.2.0", "3.0.0", "10.0.0"] {
        assert!(newer_of(version), "{version} is newer than 2.1.346");
    }
    for version in ["2.1.346", "2.1.345", "2.1.99", "2.1.35", "2.0.9999", "1.99.99", "2.1.341"] {
        assert!(!newer_of(version), "{version} is not newer than 2.1.346");
    }
    let (_d, _p, none) = conversation_of(&[jline(&json!({"type": "user", "message": {"role": "user", "content": "no version"}}))]);
    assert!(!none.newer(), "a record without a version marks nothing");
}

/// Break (bug): a rule that works for 2.1.346 only (no `promptSource` in 2.1.341).
#[test]
fn the_same_rules_serve_2_1_341() {
    let one = read_conversation(&fixture_session("2.1.341", "11111111-1111-4111-8111-111111111111.jsonl"));
    assert_eq!(messages(&one), vec!["Fix the login bug"]);
    let replies: Vec<&str> = one.entries().iter().filter_map(|e| if let Entry::Reply { text, .. } = e { Some(text.as_str()) } else { None }).collect();
    assert_eq!(replies, vec!["Looking at it", "Done"]);
    assert_eq!(unknown_kinds(&one), Vec::<&str>::new(), "the title record is no entry");
    let two = read_conversation(&fixture_session("2.1.341", "22222222-2222-4222-8222-222222222222.jsonl"));
    assert_eq!(messages(&two), vec!["Add a retry to the upload step"]);
    let system_only = read_conversation(&fixture_session("2.1.341", "33333333-3333-4333-8333-333333333333.jsonl"));
    assert!(system_only.entries().is_empty(), "{:?}", system_only.entries());

}
