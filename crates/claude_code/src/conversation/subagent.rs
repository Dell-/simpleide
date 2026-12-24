//! A subagent's call with its result; the subagent's own lines are read only when opened.

use std::fmt;
use std::mem::size_of;
use std::path::Path;

use super::Conversation;
use crate::record::{is_agent_id, Span};
use crate::transcript::Reader;

/// The call of a subagent (a `Task` tool call) joined with its result: what the conversation shows in one entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subagent {
    /// The subagent's id: its lines are in `<session folder>/subagents/agent-<id>.jsonl`.
    pub agent_id: String,
    /// The call's description (what the user sees as the subagent's title).
    pub description: String,
    /// A short summary of the result (none while no result was read: empty).
    pub summary: String,
    /// The span of the result's line in the main transcript, none while no result was read.
    pub result: Option<Span>,
    /// The span of the call's line.
    pub span: Span,
}

/// The subagent's file is missing or cannot be read: the call's entry stays, the rest of the conversation too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unavailable;

impl fmt::Display for Unavailable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the subagent's file is unavailable")
    }
}

impl Subagent {
    /// Reads the subagent's file `<transcript without ".jsonl">/subagents/agent-<id>.jsonl` (the main transcript's path
    /// is given) and returns its conversation. Blocking: the component calls it on the executor.
    pub fn open(&self, transcript: &Path) -> Result<Conversation, Unavailable> {
        if !is_agent_id(&self.agent_id) {
            return Err(Unavailable);
        }
        let file = transcript.with_extension("").join("subagents").join(format!("agent-{}.jsonl", self.agent_id));
        let records = Reader::open(&file).tail().map_err(|_| Unavailable)?;
        Ok(Conversation::from(records))
    }

    /// The memory the entry keeps, in bytes.
    pub fn kept_bytes(&self) -> usize {
        size_of::<Self>() + self.agent_id.len() + self.description.len() + self.summary.len()
    }
}
