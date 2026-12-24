//! Commands of a conversation.
mod common;

use claude_code::conversation::{Command, CommandSource};
use common::*;
use serde_json::json;

fn reply(text: &str) -> String {
    assistant_blocks(json!([{"type": "text", "text": text}]))
}

/// Break (bug): Run offered for source code (a `rust` block a command), the text changed (trimmed, newlines or a
/// trailing space lost: the user runs what Claude wrote, exactly), or the span not the reply's line.
#[test]
fn a_bash_block_is_a_command_with_its_exact_text_and_a_rust_block_is_not() {
    let text = "Run it:\n\n```bash\nls -la \ncargo test  \n```\n\nthen this:\n\n```rust\nfn main() {}\n```\n";
    let (_dir, path, conversation) = conversation_of(&[reply(text)]);
    let commands = conversation.commands();
    assert_eq!(commands.len(), 1, "{commands:?}");
    assert_eq!(commands[0], Command { text: "ls -la \ncargo test  ".to_string(), source: CommandSource::Block, span: line_span(&path, 1) });
}

/// Break (bug): an empty block or a block of whitespace offered as a command (Run on nothing).
#[test]
fn an_empty_block_and_a_block_of_whitespace_are_no_commands() {
    let text = "```bash\n```\n\nand\n\n```bash\n  \n\n```\n";
    let (_dir, _path, conversation) = conversation_of(&[reply(text)]);
    assert_eq!(conversation.commands(), Vec::<Command>::new());
}

/// Break (bug): a shell tool call not a command, any other tool's input taken for one (a `Read`), the command cut
/// like a tool line's short target (this one is 330 characters on two lines, with a trailing space), or the order not
/// the file's.
#[test]
fn the_command_of_a_shell_tool_call_is_a_command_with_its_whole_text() {
    let long = format!("cd /p && \\\n  cargo test {}", "-p claude_code ".repeat(20));
    assert!(long.chars().count() > 300 && long.ends_with(' '));
    let lines = vec![
        tool_call("t1", "Read", json!({"file_path": "src/a.rs"})),
        tool_result("t1", "x"),
        reply("First:\n```bash\necho one\n```\n"),
        tool_call("t2", "Bash", json!({"command": long})),
        tool_result("t2", "ok"),
    ];
    let (_dir, path, conversation) = conversation_of(&lines);
    let commands = conversation.commands();
    assert_eq!(commands.len(), 2, "{commands:?}");
    assert_eq!((commands[0].text.as_str(), commands[0].source), ("echo one", CommandSource::Block));
    assert_eq!((commands[1].text.as_str(), commands[1].source, commands[1].span), (long.as_str(), CommandSource::ToolCall, line_span(&path, 4)));
}
