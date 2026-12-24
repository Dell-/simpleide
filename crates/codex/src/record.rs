use std::io;
use std::time::SystemTime;

use agent_sessions::ConversationEntry;
use serde_json::Value;

use crate::source::{Header, LINE_BYTES, invalid, timestamp, uuid};

pub(crate) struct Record {
    value: Value,
    pub at: SystemTime,
}

impl Record {
    pub fn parse(line: &[u8]) -> io::Result<Self> {
        if line.len() as u64 > LINE_BYTES {
            return Err(invalid("oversized Codex record"));
        }
        let value: Value = serde_json::from_slice(line)?;
        let at = timestamp(&value["timestamp"]).ok_or_else(|| invalid("invalid Codex record timestamp"))?;
        if !value["type"].is_string() || !value["payload"].is_object() {
            return Err(invalid("invalid Codex envelope"));
        }
        Ok(Self { value, at })
    }

    pub fn ordinal(&self) -> Option<u64> {
        self.value["ordinal"].as_u64()
    }

    pub fn inherited_header(&self) -> bool {
        self.value["type"] == "session_meta"
    }

    pub fn is_inherited_context(&self, header: &Header) -> bool {
        header.first_local.is_some_and(|boundary| self.ordinal().is_none_or(|ordinal| ordinal < boundary))
    }

    pub fn valid(&self, header: &Header, id: &str) -> bool {
        let payload = &self.value["payload"];
        if payload.get("thread_id").is_some_and(|thread| thread != id) {
            return false;
        }
        if header.paginated && payload["type"] == "item_completed" {
            let item = &payload["item"];
            return payload["thread_id"] == id
                && item.is_object()
                && item.get("sender_thread_id").is_none_or(|sender| sender == id);
        }
        true
    }

    pub fn history_break(&self) -> bool {
        matches!(self.value["type"].as_str(), Some("compacted"))
            || self.value["payload"]["type"] == "thread_rolled_back"
    }

    fn kind(&self, header: &Header) -> Option<(&str, &Value)> {
        let payload = &self.value["payload"];
        match (header.paginated, self.value["type"].as_str(), payload["type"].as_str()) {
            (false, Some("event_msg"), Some(kind @ ("user_message" | "agent_message"))) => Some((kind, payload)),
            (false, Some("response_item"), Some("function_call")) => Some(("function_call", payload)),
            (true, Some("event_msg"), Some("item_completed")) => {
                let item = &payload["item"];
                let kind = item["type"].as_str()?;
                match kind {
                    "UserMessage" | "AgentMessage" | "CommandExecution" | "CollabAgentToolCall" => Some((kind, item)),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    pub fn prompt(&self, header: &Header) -> Option<String> {
        let (kind, payload) = self.kind(header)?;
        match kind {
            "user_message" => payload["message"].as_str().map(str::to_owned),
            "UserMessage" => content(payload, "text"),
            _ => None,
        }
        .filter(|text| !text.trim().is_empty())
    }

    pub fn entry(&self, header: &Header, detail_token: impl FnOnce() -> String) -> Option<ConversationEntry> {
        let (kind, payload) = self.kind(header)?;
        let at = Some(self.at);
        match kind {
            "user_message" | "UserMessage" => self.prompt(header).map(|text| ConversationEntry::Message { text, at }),
            "agent_message" | "AgentMessage" => {
                let text = if kind == "agent_message" {
                    payload["message"].as_str()?.to_owned()
                } else {
                    content(payload, "Text")?
                };
                Some(ConversationEntry::Reply { text, at })
            }
            "function_call" => {
                let arguments = arguments(payload);
                let target = arguments.as_ref().and_then(|args| args["path"].as_str()).unwrap_or_default();
                Some(ConversationEntry::Tool {
                    verb: payload["name"].as_str()?.to_owned(),
                    target: target.to_owned(),
                    summary: String::new(),
                    detail: arguments.is_some().then(detail_token),
                    at,
                })
            }
            "CommandExecution" => {
                let argv = payload["command"].as_array()?;
                let command: Option<Vec<_>> = argv.iter().map(Value::as_str).collect();
                Some(ConversationEntry::Tool {
                    verb: command?.join(" "),
                    target: payload["cwd"].as_str().unwrap_or_default().to_owned(),
                    summary: payload["status"].as_str().unwrap_or_default().to_owned(),
                    detail: payload["aggregated_output"].is_string().then(detail_token),
                    at,
                })
            }
            "CollabAgentToolCall" => {
                let children: Vec<_> = payload["receiver_thread_ids"]
                    .as_array()?
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|id| uuid(id))
                    .collect();
                if children.is_empty() {
                    return None;
                }
                Some(ConversationEntry::Subagent {
                    label: format!("{}: {}", payload["tool"].as_str()?, children.join(", ")),
                    detail: None,
                })
            }
            _ => None,
        }
    }

    pub fn detail(&self, header: &Header) -> Option<String> {
        let (kind, payload) = self.kind(header)?;
        match kind {
            "function_call" => Some(arguments(payload)?.to_string()),
            "CommandExecution" => Some(payload["aggregated_output"].as_str()?.to_owned()),
            _ => None,
        }
    }
}

fn arguments(payload: &Value) -> Option<Value> {
    let value: Value = serde_json::from_str(payload["arguments"].as_str()?).ok()?;
    value.is_object().then_some(value)
}

fn content(item: &Value, tag: &str) -> Option<String> {
    let text = item["content"]
        .as_array()?
        .iter()
        .filter(|content| content["type"] == tag)
        .filter_map(|content| content["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    (!text.is_empty()).then_some(text)
}
