//! Attachments of a conversation.
mod common;

use claude_code::conversation::{Attachment, FileRole, Group};
use claude_code::transcript::Reader;
use common::*;
use serde_json::json;

const IMAGE_REPLY: &str = "00000000-0000-4000-8000-00000000012c.jsonl";
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

/// Fixture 2.1.346 (line 9 and the meta record at line 17). Break (bug): the image counted twice (the image
/// block and its meta record), its name lost, its bytes kept in memory instead of its span, the media type
/// wrong, or a decode that does not give the PNG back.
#[test]
fn the_image_reply_is_one_image_attachment_by_span_named_by_its_path() {
    let path = fixture_session("2.1.346", IMAGE_REPLY);
    let conversation = read_conversation(&path);
    let attachments = conversation.attachments();
    assert_eq!(attachments.len(), 1, "{attachments:?}");
    let Attachment::Image { media_type, named, nth, span } = &attachments[0] else { panic!("an image: {:?}", attachments[0]) };
    assert_eq!((media_type.as_str(), named.as_deref(), *nth), ("image/png", Some("/p/probe-image.png"), 0));
    assert_eq!(*span, line_span(&path, 9));

    let bytes = attachments[0].read_image(&Reader::open(&path)).unwrap();
    assert_eq!(bytes[..8], PNG_SIGNATURE);
    // The IHDR chunk's width and height: those of the 32 x 32 picture.
    assert_eq!(bytes[16..24], [0, 0, 0, 32, 0, 0, 0, 32]);

    let texts = messages(&conversation);
    assert_eq!(texts.len(), 1);
    assert!(texts[0].contains("a quoted line") && !texts[0].contains("[Image"), "{texts:?}");
}

/// Break (bug): the base64 text kept in the attachment or the entry (the 32 x 32 PNG is
/// too small to show it): a 1 MiB image block counts under 8 KiB, and its bytes are reachable by span.
#[test]
fn a_one_mebibyte_image_costs_under_eight_kib_and_is_read_back_by_span() {
    let data = "A".repeat(1 << 20);
    let row = user_346(
        "",
        json!({"message": {"role": "user", "content": [
            {"type": "text", "text": "[Image #1] look"},
            {"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": data}}]},
            "imagePasteIds": [1]}),
    );
    let (_dir, path, conversation) = conversation_of(&[row]);
    let attachments = conversation.attachments();
    assert_eq!(attachments.len(), 1, "{attachments:?}");
    assert!(matches!(&attachments[0], Attachment::Image { media_type, named: None, .. } if media_type == "image/jpeg"));
    assert!(attachments[0].kept_bytes() < 8 * 1024, "{}", attachments[0].kept_bytes());
    assert!(conversation.kept_bytes() < 8 * 1024, "{}", conversation.kept_bytes());
    // 1 MiB of base64 'A' is 3/4 MiB of zero bytes.
    let bytes = attachments[0].read_image(&Reader::open(&path)).unwrap();
    assert_eq!(bytes.len(), 786_432);
    assert!(bytes.iter().all(|b| *b == 0));
}

fn summary(attachment: &Attachment) -> String {
    match attachment {
        Attachment::Image { .. } => "image".to_string(),
        Attachment::File { path, role } => format!("{}:{path}", format!("{role:?}").to_lowercase()),
        other => panic!("{other:?}"),
    }
}

/// A made session: the user attaches `/p/notes.md` and pastes a picture; Claude reads a PDF and an HTML
/// file, runs a command, writes `src/a.rs` and reads a picture file. Break (bug): a file Claude wrote missing from the
/// attachments, a read or a command (`Bash`) taken for a file, a role mixed up (the written file is the made file),
/// the order not the file's, or a PDF / HTML / picture put in the "other" list.
#[test]
fn attached_read_and_written_files_and_pictures_are_listed_with_their_roles_and_groups() {
    let png = "iVBORw0KGgo=";
    let lines = vec![
        jline(&json!({"type": "attachment", "uuid": "t-1", "timestamp": FIRST, "cwd": "/p", "version": "2.1.346",
            "attachment": {"type": "file", "filename": "/p/notes.md"}})),
        user_346("Look at these", json!({})),
        user_346(
            "",
            json!({"message": {"role": "user", "content": [
                {"type": "text", "text": "[Image #1] and this"},
                {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": png}}]},
                "imagePasteIds": [1]}),
        ),
        tool_call("t1", "Read", json!({"file_path": "docs/guide.pdf"})),
        tool_result("t1", "pdf text"),
        tool_call("t2", "Read", json!({"file_path": "site/index.html"})),
        tool_result("t2", "<html>"),
        tool_call("t3", "Bash", json!({"command": "ls"})),
        tool_result("t3", "a.rs"),
        tool_call("t4", "Write", json!({"file_path": "src/a.rs", "content": "fn a() {}"})),
        tool_result("t4", "written"),
        tool_call("t5", "Read", json!({"file_path": "pics/Shot.PNG"})),
        tool_result("t5", "image"),
    ];
    let (_dir, _path, conversation) = conversation_of(&lines);
    let attachments = conversation.attachments();
    let listed: Vec<String> = attachments.iter().map(summary).collect();
    assert_eq!(
        listed,
        ["attached:/p/notes.md", "image", "read:docs/guide.pdf", "read:site/index.html", "wrote:src/a.rs", "read:pics/Shot.PNG"]
    );
    let groups: Vec<Group> = attachments.iter().map(Attachment::group).collect();
    assert_eq!(groups, [Group::Other, Group::Picture, Group::Pdf, Group::Html, Group::Other, Group::Picture]);
    assert!(matches!(&attachments[4], Attachment::File { role: FileRole::Wrote, .. }));
    assert_eq!(messages(&conversation).len(), 2, "the pasted picture's message stays a message");
}

/// Break (bug): a path Claude read and then wrote listed once (the made file lost) or the roles merged:
/// one entry per path and role, in file order.
#[test]
fn a_path_read_and_written_is_listed_once_per_role() {
    let lines = vec![
        tool_call("t1", "Read", json!({"file_path": "src/b.rs"})),
        tool_result("t1", "x"),
        tool_call("t2", "Edit", json!({"file_path": "src/b.rs", "old_string": "x", "new_string": "y"})),
        tool_result("t2", "ok"),
    ];
    let (_dir, _path, conversation) = conversation_of(&lines);
    let listed: Vec<String> = conversation.attachments().iter().map(summary).collect();
    assert_eq!(listed, ["read:src/b.rs", "wrote:src/b.rs"]);
}
