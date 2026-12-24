//! The tolerant line reader: a line is a record or `Record::Unknown`, never fatal.
//! This folder is the one place a Claude Code kind or field is named.

mod clean;
mod content;
mod kinds;
mod lines;
mod time;

use std::time::SystemTime;

use serde_json::Value;

pub(crate) use clean::clean_text;
pub(crate) use content::{image_data, is_agent_id, short};
pub(crate) use lines::{line_record, split_lines};

/// The newest Claude Code version whose files the codec was checked against (2.1.346).
const NEWEST_KNOWN: [u64; 3] = [2, 1, 346];

/// Where a record's line lies in its file: the byte offset of its first byte and its length without the line break.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub offset: u64,
    pub len: u32,
}

/// What every row of a session carries: its time, its folder and whether its version is newer than the newest the
/// codec knows (2.1.346, compared per numeric part).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Meta {
    pub at: Option<SystemTime>,
    pub cwd: Option<String>,
    pub newer: bool,
}

/// What a tool call does, from the one name table of `record` (the conversation names no Claude Code tool).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolAct {
    /// Reads the file in `target` (`Read`, `NotebookRead`).
    Read,
    /// Writes or edits the file in `target` (`Write`, `Edit`, `MultiEdit`, `NotebookEdit`).
    Wrote,
    /// Runs the shell command in `target` (`Bash`): the whole text, not cut.
    Shell,
    /// Starts a subagent (`Agent`, `Task`); `description` is its input's description.
    Subagent {
        description: String,
    },
    Other,
}

/// A tool call of an assistant row: its id, the tool's name and the target taken from its input (a file, a command).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCall {
    pub id: String,
    pub verb: String,
    pub target: String,
    pub act: ToolAct,
}

/// The result of a tool call: the call's id and a short, bounded summary (the body is reached through the row's span).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolResult {
    pub id: String,
    pub summary: String,
    /// The subagent's id from the result's `toolUseResult.agentId`, only when it is 1-64 of `[A-Za-z0-9_-]` (the shape
    /// is assumed); else none.
    pub agent_id: Option<String>,
}

/// One line of a Claude Code file, mapped at once to the crate's own type.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Record {
    /// A user row: its cleaned text (empty when it holds none, e.g. a tool result), the `[Image #n]` numbers removed from
    /// it and the result it carries. `from_user` is false for the rows Claude Code writes itself. `images` are the media
    /// types of the row's image blocks, in order; `image_source` the path a meta row names an image by
    /// (`[Image: source: <path>]`).
    User {
        text: String,
        image_ids: Vec<u32>,
        images: Vec<String>,
        image_source: Option<String>,
        from_user: bool,
        tool_result: Option<ToolResult>,
        meta: Meta,
        span: Span,
    },
    /// An assistant row: its text blocks joined (Markdown source) and its tool calls.
    Assistant { text: String, tools: Vec<ToolCall>, meta: Meta, span: Span },
    /// A record of a known kind that is no part of the conversation (`api-request`, `attachment`, `queue-operation`, any
    /// `system` row, ...): the one table of these kinds is `kinds`. `kind` is its `type`.
    Bookkeeping { kind: String, meta: Meta, span: Span },
    /// An `attachment` row of type `file`: a file the user attached (the shape is assumed). Every other
    /// `attachment` type stays `Bookkeeping`.
    Attached { path: String, meta: Meta, span: Span },
    /// The session's title record; it carries no time.
    Title { text: String, span: Span },
    /// A line that is not JSON, an unknown `type`, or a known record missing a field (`kind` is its `type`, empty
    /// when it has none).
    Unknown { kind: String, span: Span },
}

impl Record {
    /// The envelope of a row that has one (not `Title`, not `Unknown`).
    pub fn meta(&self) -> Option<&Meta> {
        match self {
            Record::User { meta, .. }
            | Record::Assistant { meta, .. }
            | Record::Bookkeeping { meta, .. }
            | Record::Attached { meta, .. } => Some(meta),
            _ => None,
        }
    }

    pub(crate) fn span(&self) -> Span {
        match self {
            Self::User { span, .. }
            | Self::Assistant { span, .. }
            | Self::Bookkeeping { span, .. }
            | Self::Attached { span, .. }
            | Self::Title { span, .. }
            | Self::Unknown { span, .. } => *span,
        }
    }
}

/// The record of one line (without its line break) that starts at `offset` in its file.
pub(crate) fn parse_line(line: &[u8], offset: u64) -> Record {
    let span = Span { offset, len: u32::try_from(line.len()).unwrap_or(u32::MAX) };
    let Ok(value) = serde_json::from_slice::<Value>(line) else {
        return Record::Unknown { kind: String::new(), span };
    };
    let kind = value.get("type").and_then(Value::as_str).unwrap_or_default();
    let known = match kind {
        "user" => content::user(&value, span),
        "assistant" => content::assistant(&value, span),
        "attachment" => Some(content::attachment(&value, span)),
        "ai-title" => {
            value.get("aiTitle").and_then(Value::as_str).map(|text| Record::Title { text: text.to_string(), span })
        }
        _ if kinds::is_bookkeeping(kind) => {
            Some(Record::Bookkeeping { kind: kind.to_string(), meta: meta(&value), span })
        }
        _ => None,
    };
    known.unwrap_or(Record::Unknown { kind: kind.to_string(), span })
}

fn meta(value: &Value) -> Meta {
    Meta {
        at: value.get("timestamp").and_then(Value::as_str).and_then(time::parse_time),
        cwd: value.get("cwd").and_then(Value::as_str).map(str::to_string),
        newer: value.get("version").and_then(Value::as_str).is_some_and(is_newer),
    }
}

/// Whether a `version` like `2.1.1000` is above `NEWEST_KNOWN`, compared per numeric part; a version that is not
/// numbers is not newer.
fn is_newer(version: &str) -> bool {
    let parts: Option<Vec<u64>> = version.split('.').map(|part| part.parse().ok()).collect();
    parts.is_some_and(|parts| parts.as_slice() > NEWEST_KNOWN.as_slice())
}
