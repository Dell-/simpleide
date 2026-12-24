//! The messages of the protocol: JSON-RPC 2.0 as MCP uses it.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};

use crate::{Place, Shown};

/// The protocol revision answered when the client names none.
const PROTOCOL: &str = "2025-03-26";
const METHOD_NOT_FOUND: i32 = -32601;

/// The notification that puts a file and its selection into the chat's context; with no file it empties it.
pub(crate) fn selection_changed(shown: Option<&Shown>) -> String {
    let place = |place: Place| json!({ "line": place.line, "character": place.character });
    let params = match shown {
        Some(Shown { path, selection: Some(selection) }) => json!({
            "filePath": path.to_string_lossy(),
            "text": selection.text.as_deref().unwrap_or_default(),
            "selection": { "start": place(selection.start), "end": place(selection.end), "isEmpty": false },
        }),
        Some(Shown { path, selection: None }) => {
            let start = place(Place { line: 0, character: 0 });
            json!({
                "filePath": path.to_string_lossy(),
                "text": "",
                "selection": { "start": start, "end": start, "isEmpty": true },
            })
        }
        // An empty range with no file: Claude Code 2.1.356 passes over a null one and keeps the file and the selection.
        None => {
            let start = place(Place { line: 0, character: 0 });
            json!({ "text": "", "selection": { "start": start, "end": start, "isEmpty": true } })
        }
    };
    json!({ "jsonrpc": "2.0", "method": "selection_changed", "params": params }).to_string()
}

/// Puts `@path` into the prompt, with the lines, counted from 0 and both included.
pub(crate) fn at_mentioned(path: &Path, lines: Option<(u32, u32)>) -> String {
    let mut params = json!({ "filePath": path.to_string_lossy() });
    if let Some((start, end)) = lines {
        params["lineStart"] = start.into();
        params["lineEnd"] = end.into();
    }
    json!({ "jsonrpc": "2.0", "method": "at_mentioned", "params": params }).to_string()
}

/// What a message of the client asks for.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    /// Send this back.
    Answer(String),
    /// Show a change and answer the request `id` once the user did.
    Diff { id: Value, diff: Diff },
    /// Send this back: a change was to be shown, but the request does not say which.
    UnknownDiff(String),
    /// Send this back: the tab of this name is over.
    Close(String, String),
    /// Send this back: the user sent a prompt just now.
    Prompted(String),
    /// The client is set up and takes notifications.
    /// With the number of its process, if told.
    Ready(Option<u32>),
    Nothing,
}

/// The change of an `openDiff`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Diff {
    pub(crate) tab: String,
    pub(crate) path: PathBuf,
    pub(crate) text: Arc<str>,
}

impl Diff {
    fn read(arguments: &Value) -> Option<Self> {
        let text = |name: &str| arguments[name].as_str();
        let path = PathBuf::from(text("new_file_path")?);
        // Another file at the left: a comparison this program has no words for.
        let same = text("old_file_path").is_none_or(|old| Path::new(old) == path);
        let diff = Self { tab: text("tab_name")?.into(), path, text: text("new_file_contents")?.into() };
        (same && diff.path.is_absolute()).then_some(diff)
    }
}

/// The user accepted the change with this text. Claude Code writes it.
pub(crate) fn accepted(id: &Value, text: &str) -> String {
    texts(id, &["FILE_SAVED", text])
}

pub(crate) fn rejected(id: &Value) -> String {
    texts(id, &["DIFF_REJECTED"])
}

fn texts(id: &Value, texts: &[&str]) -> String {
    let content: Vec<Value> = texts.iter().map(|text| json!({ "type": "text", "text": text })).collect();
    json!({ "jsonrpc": "2.0", "id": id, "result": { "content": content } }).to_string()
}

/// Only an error keeps the question in the terminal: any other answer accepts or rejects the change for the user.
pub(crate) fn not_answered(id: &Value) -> String {
    error(id, "the change was not answered here")
}

fn error(id: &Value, message: &str) -> String {
    let error = json!({ "code": METHOD_NOT_FOUND, "message": message });
    json!({ "jsonrpc": "2.0", "id": id, "error": error }).to_string()
}

pub(crate) fn read(text: &str) -> Asked {
    let Ok(message) = serde_json::from_str::<Value>(text) else { return Asked::Nothing };
    let Some(method) = message["method"].as_str() else { return Asked::Nothing };
    let Some(id) = message.get("id") else {
        return match method {
            "ide_connected" => {
                Asked::Ready(message["params"]["pid"].as_u64().and_then(|process| process.try_into().ok()))
            }
            "notifications/initialized" => Asked::Ready(None),
            _ => Asked::Nothing,
        };
    };
    let result = match method {
        "initialize" => json!({
            "protocolVersion": message["params"]["protocolVersion"].as_str().unwrap_or(PROTOCOL),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "simple-ide", "version": env!("CARGO_PKG_VERSION") },
        }),
        "ping" => json!({}),
        "tools/list" => json!({ "tools": [] }),
        _ => {
            let answer = error(id, &format!("no method {method}"));
            let arguments = &message["params"]["arguments"];
            // Asked for although `tools/list` is empty.
            return match message["params"]["name"].as_str().filter(|_| method == "tools/call") {
                Some("openDiff") => match Diff::read(arguments) {
                    Some(diff) => Asked::Diff { id: id.clone(), diff },
                    None => Asked::UnknownDiff(answer),
                },
                Some("close_tab") => {
                    Asked::Close(answer, arguments["tab_name"].as_str().unwrap_or_default().to_string())
                }
                // Called with each prompt; nothing else tells of one (seen in 2.1.356).
                Some("closeAllDiffTabs") => Asked::Prompted(answer),
                _ => Asked::Answer(answer),
            };
        }
    };
    Asked::Answer(json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string())
}
