//! The content of user and assistant rows: text blocks, tool calls and results, and the tool-input table.

use serde_json::Value;

use super::{clean_text, meta, Record, Span, ToolAct, ToolCall, ToolResult};

/// The input fields that name what a tool works on, the first present one is the target (Claude Code's tool inputs).
const TARGET_FIELDS: &[&str] = &["file_path", "notebook_path", "path", "command", "pattern", "url", "query"];
/// A target or a result summary is cut to this many characters: the entry stays small whatever the body is.
const SHORT_CHARS: usize = 200;

/// The user's rows have none of the markers of the rows Claude Code writes itself.
fn has_own_marker(value: &Value) -> bool {
    ["toolUseResult", "rowSource", "isMeta", "isCompactSummary"].iter().any(|key| value.get(key).is_some())
}

pub(super) fn user(value: &Value, span: Span) -> Option<Record> {
    let content = value.get("message")?.get("content")?;
    let tool_result = blocks(content).iter().find_map(tool_result);
    let text = joined(content, clean_text);
    let image_ids = value
        .get("imagePasteIds")
        .and_then(Value::as_array)
        .map(|ids| ids.iter().filter_map(|id| u32::try_from(id.as_u64()?).ok()).collect())
        .unwrap_or_default();
    let images = blocks(content).iter().filter(|block| is_image(block)).map(|block| media_type(block).to_string()).collect();
    let image_source = joined(content, str::to_string).strip_prefix("[Image: source: ").and_then(|rest| rest.strip_suffix(']')).map(str::to_string);
    let from_user = tool_result.is_none() && !has_own_marker(value);
    let tool_result = tool_result.map(|result| ToolResult { agent_id: agent_id(value), ..result });
    Some(Record::User { text, image_ids, images, image_source, from_user, tool_result, meta: meta(value), span })
}

/// An `attachment` row: a `file` one is a file the user attached (the shape is assumed), every other is bookkeeping.
pub(super) fn attachment(value: &Value, span: Span) -> Record {
    let attached = value.get("attachment").filter(|row| row.get("type").and_then(Value::as_str) == Some("file"));
    match attached.and_then(|row| row.get("filename")?.as_str()) {
        Some(path) => Record::Attached { path: path.to_string(), meta: meta(value), span },
        None => Record::Bookkeeping { kind: "attachment".to_string(), meta: meta(value), span },
    }
}

fn is_image(block: &Value) -> bool {
    block.get("type").and_then(Value::as_str) == Some("image")
}

fn media_type(block: &Value) -> &str {
    block.get("source").and_then(|source| source.get("media_type")?.as_str()).unwrap_or_default()
}

/// The base64 text of the `nth` image block of a user row's line.
pub(crate) fn image_data(line: &str, nth: usize) -> Option<String> {
    let value: Value = serde_json::from_str(line).ok()?;
    let content = value.get("message")?.get("content")?;
    let block = blocks(content).iter().filter(|block| is_image(block)).nth(nth)?;
    Some(block.get("source")?.get("data")?.as_str()?.to_string())
}

/// The subagent's id of a result row (the shape is assumed): 1-64 of `[A-Za-z0-9_-]`, so it cannot leave `subagents/`.
fn agent_id(value: &Value) -> Option<String> {
    let id = value.get("toolUseResult")?.get("agentId")?.as_str()?;
    is_agent_id(id).then(|| id.to_string())
}

/// Whether `id` is a plain name: 1-64 of `[A-Za-z0-9_-]`.
pub(crate) fn is_agent_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// The one table of Claude Code's tool names: what a call does.
fn act(name: &str, input: Option<&Value>) -> ToolAct {
    match name {
        "Read" | "NotebookRead" => ToolAct::Read,
        "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => ToolAct::Wrote,
        "Bash" => ToolAct::Shell,
        "Agent" | "Task" => ToolAct::Subagent { description: input.and_then(|i| i.get("description")?.as_str()).unwrap_or_default().to_string() },
        _ => ToolAct::Other,
    }
}

pub(super) fn assistant(value: &Value, span: Span) -> Option<Record> {
    let content = value.get("message")?.get("content")?;
    let text = joined(content, str::to_string);
    let tools = blocks(content).iter().filter_map(tool_call).collect();
    Some(Record::Assistant { text, tools, meta: meta(value), span })
}

/// `content` as a list of blocks (a plain string has none).
fn blocks(content: &Value) -> &[Value] {
    content.as_array().map_or(&[], Vec::as_slice)
}

/// The text of a content (a string, or its text blocks), each made by `shown` and the non-empty ones joined.
fn joined(content: &Value, shown: fn(&str) -> String) -> String {
    if let Some(text) = content.as_str() {
        return shown(text);
    }
    let texts: Vec<String> = blocks(content)
        .iter()
        .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|block| block.get("text")?.as_str())
        .map(shown)
        .filter(|text| !text.is_empty())
        .collect();
    texts.join("\n\n")
}

fn tool_call(block: &Value) -> Option<ToolCall> {
    if block.get("type")?.as_str()? != "tool_use" {
        return None;
    }
    let input = block.get("input");
    let target = TARGET_FIELDS.iter().find_map(|field| input?.get(field)?.as_str()).unwrap_or_default();
    let verb = block.get("name")?.as_str()?;
    let act = act(verb, input);
    Some(ToolCall { id: block.get("id")?.as_str()?.to_string(), verb: verb.to_string(), target: target.to_string(), act })
}

fn tool_result(block: &Value) -> Option<ToolResult> {
    if block.get("type")?.as_str()? != "tool_result" {
        return None;
    }
    let body = block.get("content")?;
    let first_text = body.as_str().or_else(|| body.as_array()?.iter().find_map(|part| part.get("text")?.as_str()));
    let line = first_text.and_then(|text| text.lines().find(|line| !line.trim().is_empty())).unwrap_or_default();
    Some(ToolResult { id: block.get("tool_use_id")?.as_str()?.to_string(), summary: short(line.trim()), agent_id: None })
}

pub(crate) fn short(text: &str) -> String {
    text.chars().take(SHORT_CHARS).collect()
}
