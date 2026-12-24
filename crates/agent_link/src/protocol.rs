//! The messages of the Model Context Protocol this program needs: JSON-RPC 2.0, one message a line, tools only.

use serde_json::{Value, json};

/// The revisions this program can speak, the newest last; they do not differ in what it uses.
const REVISIONS: [&str; 4] = ["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"];
const NEWEST: &str = REVISIONS[REVISIONS.len() - 1];
const INVALID_REQUEST: i32 = -32600;
const METHOD_NOT_FOUND: i32 = -32601;
const INVALID_PARAMS: i32 = -32602;
const PARSE_ERROR: i32 = -32700;

/// What the bridge and a window tell each other besides the agent's messages, when several windows hold the folder.
/// The bridge: more than one window hears this agent.
pub(crate) const SEVERAL: &str = "simple-ide/several";
/// The bridge: a tool is wanted, ask the user.
pub(crate) const ASK: &str = "simple-ide/ask";
/// The bridge: the others are gone, it is this window.
pub(crate) const SETTLED: &str = "simple-ide/settled";
/// The window: the user chose it.
pub(crate) const CHOSEN: &str = "simple-ide/chosen";

/// A tool as the agent sees it.
#[derive(Clone, Debug)]
pub struct Tool {
    pub name: &'static str,
    /// For the agent: what the tool does and when to use it.
    pub description: &'static str,
    /// The JSON Schema of the arguments: an object.
    pub input: Value,
    /// It changes nothing.
    pub read_only: bool,
    /// It can end or change what the user has.
    pub destructive: bool,
}

/// What a line of the agent asks for.
#[derive(Debug, PartialEq)]
pub(crate) enum Asked {
    Answer(String),
    /// The agent introduces itself; send the answer back.
    Hello {
        name: String,
        answer: String,
    },
    Call {
        id: Value,
        tool: String,
        arguments: Value,
    },
    Several,
    Ask,
    Settled,
    Nothing,
}

pub(crate) fn read(line: &[u8], tools: &[Tool]) -> Asked {
    let Ok(message) = serde_json::from_slice::<Value>(line) else {
        return Asked::Answer(error(&Value::Null, PARSE_ERROR, "not JSON"));
    };
    if message.is_array() {
        // A batch, which only the revision 2025-03-26 has. Without an answer the agent would wait.
        return Asked::Answer(error(&Value::Null, INVALID_REQUEST, "send one message a line"));
    }
    let Some(id) = message.get("id") else {
        return match message["method"].as_str() {
            Some(SEVERAL) => Asked::Several,
            Some(ASK) => Asked::Ask,
            Some(SETTLED) => Asked::Settled,
            _ => Asked::Nothing,
        };
    };
    let Some(method) = message["method"].as_str() else {
        // An answer to a question this program never asks, or no message at all.
        let answer = message.get("result").or(message.get("error")).is_some();
        return if answer { Asked::Nothing } else { Asked::Answer(error(id, INVALID_REQUEST, "no method")) };
    };
    let params = &message["params"];
    match method {
        "initialize" => {
            let asked = params["protocolVersion"].as_str().unwrap_or_default();
            let revision = if REVISIONS.contains(&asked) { asked } else { NEWEST };
            let answer = result(
                id,
                &json!({
                    "protocolVersion": revision,
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "simple-ide", "version": env!("CARGO_PKG_VERSION") },
                }),
            );
            Asked::Hello { name: shown(params["clientInfo"]["name"].as_str()), answer }
        }
        "ping" => Asked::Answer(result(id, &json!({}))),
        "tools/list" => Asked::Answer(result(id, &json!({ "tools": tools.iter().map(described).collect::<Vec<_>>() }))),
        "tools/call" => match params["name"].as_str() {
            Some(name) if tools.iter().any(|tool| tool.name == name) => {
                let arguments = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
                Asked::Call { id: id.clone(), tool: name.to_string(), arguments }
            }
            name => Asked::Answer(error(id, INVALID_PARAMS, &format!("no tool {}", name.unwrap_or_default()))),
        },
        _ => Asked::Answer(error(id, METHOD_NOT_FOUND, &format!("no method {method}"))),
    }
}

/// The name an agent gives itself, fit for a line of the window: no line breaks, no marks that turn the text around.
fn shown(name: Option<&str>) -> String {
    const LONGEST: usize = 64;
    let turns =
        |c: char| matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let breaks = |c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}');
    let name: String = name.unwrap_or_default().chars().filter(|c| !breaks(*c) && !turns(*c)).take(LONGEST).collect();
    if name.trim().is_empty() { "an agent".into() } else { name }
}

/// The id of a call of a tool, if the line is one.
pub(crate) fn call_of(line: &[u8]) -> Option<Value> {
    let mut message = serde_json::from_slice::<Value>(line).ok()?;
    (message["method"] == "tools/call").then(|| message["id"].take()).filter(|id| !id.is_null())
}

/// A whole line without an answer.
pub(crate) fn notice(method: &str) -> Vec<u8> {
    format!("{}\n", json!({ "jsonrpc": "2.0", "method": method })).into_bytes()
}

pub(crate) fn is(line: &[u8], method: &str) -> bool {
    line == notice(method)
}

fn described(tool: &Tool) -> Value {
    json!({
        "name": tool.name,
        "description": tool.description,
        "inputSchema": tool.input,
        "annotations": { "readOnlyHint": tool.read_only, "destructiveHint": tool.destructive, "openWorldHint": false },
    })
}

/// The answer to a call: its text, or what went wrong in words the agent can act on.
pub(crate) fn called(id: &Value, outcome: &Result<String, String>) -> String {
    let (Ok(text) | Err(text)) = outcome;
    result(id, &json!({ "content": [{ "type": "text", "text": text }], "isError": outcome.is_err() }))
}

fn result(id: &Value, result: &Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string()
}

fn error(id: &Value, code: i32, message: &str) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }).to_string()
}
