//! Paging: the parts across block boundaries, a long path, a hostile id.
mod common;

use std::fs;

use claude_code::conversation::{Attachment, Command, CommandSource, Conversation, Subagent, Unavailable};
use claude_code::record::Span;
use claude_code::transcript::Reader;
use common::*;
use serde_json::json;

fn image_row() -> String {
    user_346(
        "",
        json!({"message": {"role": "user", "content": [
            {"type": "text", "text": "[Image #1] look"},
            {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "iVBORw0KGgo="}}]},
            "imagePasteIds": [1]}),
    )
}

fn meta_row() -> String {
    jline(&json!({
        "type": "user", "uuid": "m-made", "sessionId": "s", "timestamp": LATER, "cwd": "/p", "version": "2.1.346",
        "isMeta": true, "rowSource": "local",
        "message": {"role": "user", "content": [{"type": "text", "text": "[Image: source: /p/pic.png]"}]}
    }))
}

/// Tail of a file in blocks small enough that the first line is cut off (its start is not inside the tail block),
/// then every earlier block prepended.
fn paged(lines: &[String]) -> (tempfile::TempDir, std::path::PathBuf, Conversation, Conversation) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.jsonl");
    fs::write(&path, lines.concat()).unwrap();
    let whole = read_conversation(&path);
    let total = fs::metadata(&path).unwrap().len();
    let first = line_span(&path, 1);
    // The block starts in the middle of line 1: the tail block holds lines 2.., `before` holds line 1.
    let block = total - u64::from(first.len) / 2;
    let mut reader = Reader::with_block(&path, block);
    let mut conversation = Conversation::from(reader.tail().unwrap());
    for _ in 0..50 {
        let earlier = reader.before().unwrap();
        if earlier.is_empty() {
            return (dir, path, conversation, whole);
        }
        conversation.prepend(earlier);
    }
    panic!("`before` never reached the start");
}

/// Break (bug): the meta row `[Image: source: <path>]` read first (newest block) finds no image and its path is
/// dropped, so the older image is listed unnamed; or `prepend` drops the older block's attachments.
#[test]
fn an_image_keeps_its_named_path_when_the_meta_row_is_in_a_newer_block() {
    let filler = |t: &str| user_346(t, json!({}));
    let lines = vec![image_row(), filler("one"), filler("two"), filler("three"), meta_row()];
    let (_dir, path, paged, whole) = paged(&lines);
    let expected = vec![Attachment::Image { media_type: "image/png".to_string(), named: Some("/p/pic.png".to_string()), nth: 0, span: line_span(&path, 1) }];
    assert_eq!(whole.attachments(), expected, "one block");
    assert_eq!(paged.attachments(), expected, "paged");
}

/// Break (bug): the name carried to an image two blocks away, or given to the wrong one: here an
/// older image of line 1 has its meta row at the end, and a newer image at line 3 has none.
#[test]
fn a_name_pending_from_a_newer_block_goes_to_the_nearest_older_image() {
    let filler = |t: &str| user_346(t, json!({}));
    let lines = vec![image_row(), filler("one"), image_row(), meta_row()];
    let (_dir, path, paged, whole) = paged(&lines);
    let names = |c: &Conversation| -> Vec<(Option<String>, Span)> {
        c.attachments().iter().map(|a| if let Attachment::Image { named, span, .. } = a { (named.clone(), *span) } else { panic!("{a:?}") }).collect()
    };
    let expected = vec![(None, line_span(&path, 1)), (Some("/p/pic.png".to_string()), line_span(&path, 3))];
    assert_eq!(names(&whole), expected);
    assert_eq!(names(&paged), expected);
}

/// Break (bug): `prepend` dropping or misordering the older block's commands and files:
/// a reply with a bash block (line 1) and a Read (line 2) are older than a Bash and a Write call.
#[test]
fn commands_and_files_keep_file_order_across_prepend() {
    let lines = vec![
        assistant_blocks(json!([{"type": "text", "text": "```bash\necho old\n```"}, {"type": "tool_use", "id": "t1", "name": "Read", "input": {"file_path": "old.rs"}}])),
        tool_result("t1", "x"),
        tool_call("t2", "Bash", json!({"command": "echo new"})),
        tool_result("t2", "ok"),
        tool_call("t3", "Write", json!({"file_path": "new.rs", "content": "c"})),
        tool_result("t3", "ok"),
    ];
    let (_dir, path, paged, whole) = paged(&lines);
    let commands = |c: &Conversation| c.commands().into_iter().map(|c: Command| (c.text, c.source)).collect::<Vec<_>>();
    let want = vec![("echo old".to_string(), CommandSource::Block), ("echo new".to_string(), CommandSource::ToolCall)];
    assert_eq!(commands(&whole), want);
    assert_eq!(commands(&paged), want);
    let files = |c: &Conversation| c.attachments().iter().map(|a| format!("{a:?}")).collect::<Vec<_>>();
    assert_eq!(files(&paged), files(&whole));
    assert_eq!(paged.attachments().len(), 2, "{:?}", paged.attachments());
    let _ = path;
}

/// Break (bug): a file path cut to the tool line's 200-character bound on its way to the attachments list
/// (a different file, or none, opens from it).
#[test]
fn a_path_longer_than_two_hundred_characters_reaches_the_attachments_whole() {
    let long = format!("src/{}/a.rs", "d".repeat(300));
    let lines = vec![tool_call("t1", "Read", json!({"file_path": long})), tool_result("t1", "x"), tool_call("t2", "Write", json!({"file_path": long})), tool_result("t2", "ok")];
    let (_dir, _path, conversation) = conversation_of(&lines);
    let paths: Vec<String> = conversation
        .attachments()
        .into_iter()
        .map(|a| if let Attachment::File { path, .. } = a { path } else { panic!("{a:?}") })
        .collect();
    assert_eq!(paths, [long.clone(), long]);
}

/// Break (bug): `open` building the file name from any id (`../x` leaves `subagents/`): the file `agent-../x.jsonl`
/// exists, so only the check on the id makes it unavailable. `Subagent`'s fields are public: the id is set directly.
#[test]
fn opening_a_subagent_with_a_hostile_id_reads_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let transcript = tmp.path().join("s.jsonl");
    fs::write(&transcript, user_line("s", FIRST, "/p", "hi")).unwrap();
    let subagents = tmp.path().join("s/subagents");
    fs::create_dir_all(subagents.join("agent-..")).unwrap();
    fs::write(subagents.join("agent-../x.jsonl"), user_line("s", FIRST, "/p", "secret")).unwrap();
    fs::write(subagents.join(format!("agent-{}.jsonl", "a".repeat(65))), user_line("s", FIRST, "/p", "secret")).unwrap();
    for id in ["../x".to_string(), "a".repeat(65), String::new(), "a/b".to_string()] {
        let call = Subagent {
            agent_id: id.clone(),
            description: "d".to_string(),
            summary: String::new(),
            result: None,
            span: Span { offset: 0, len: 1 },
        };
        assert_eq!(call.open(&transcript).map(|c| c.entries().len()), Err(Unavailable), "{id:?}");
    }
}
