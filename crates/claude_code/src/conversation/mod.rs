//! The conversation of a session: the user's messages, Claude's replies, tool lines and what the conversation cannot
//! place, built from records. Bookkeeping records are never entries.

use std::collections::{HashMap, HashSet};
use std::mem::size_of;
use std::time::SystemTime;

use crate::record::{short, Record, Span, ToolAct, ToolResult};

mod attachment;
mod command;
mod pathref;
mod subagent;

pub use attachment::{Attachment, FileRole, Group};
pub use command::{Command, CommandSource};
pub use pathref::{check_paths, path_refs, PathRef};
pub use subagent::{Subagent, Unavailable};

/// One entry of the conversation. Memory stays bounded: a tool result is kept as its span and a short summary.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Entry {
    /// What the user wrote, cleaned for display; `image_ids` are the `[Image #n]` numbers removed from it.
    Message { text: String, image_ids: Vec<u32>, at: Option<SystemTime>, span: Span },
    /// Claude's answer text, as Markdown source.
    Reply { text: String, at: Option<SystemTime>, span: Span },
    /// A tool call: its verb (the tool's name), its target (a file, a command), a short summary of its result and the
    /// span of the result's line (none while no result was read). `span` is the call's line.
    Tool { verb: String, target: String, summary: String, result: Option<Span>, at: Option<SystemTime>, span: Span },
    /// A subagent's call with its result: one entry, the subagent's own lines are not in the conversation.
    Subagent(Subagent),
    /// A record the conversation cannot place.
    Unknown { kind: String, span: Span },
}

impl Entry {
    /// The span of the entry's own line.
    pub fn span(&self) -> Span {
        match self {
            Entry::Message { span, .. } | Entry::Reply { span, .. } | Entry::Tool { span, .. } | Entry::Unknown { span, .. } => *span,
            Entry::Subagent(subagent) => subagent.span,
        }
    }

    /// The memory the entry keeps, in bytes: its own size and every string and list it owns.
    pub fn kept_bytes(&self) -> usize {
        let owned = match self {
            Entry::Message { text, image_ids, .. } => text.len() + image_ids.len() * size_of::<u32>(),
            Entry::Reply { text, .. } => text.len(),
            Entry::Tool { verb, target, summary, .. } => verb.len() + target.len() + summary.len(),
            Entry::Subagent(subagent) => subagent.kept_bytes() - size_of::<Subagent>(),
            Entry::Unknown { kind, .. } => kind.len(),
        };
        size_of::<Entry>() + owned
    }
}

/// The entries of a session in file order.
#[derive(Debug, Default)]
pub struct Conversation {
    entries: Vec<Entry>,
    newer: bool,
    /// The index of the entry of each tool call, by the call's id, to join its result.
    calls: HashMap<String, usize>,
    /// Results whose call lies in an earlier block that was not read yet, with the span of their line.
    waiting: HashMap<String, (ToolResult, Span)>,
    /// Images and files in file order; a file Claude touched twice is listed twice here, once by `attachments`.
    attached: Vec<Attachment>,
    commands: Vec<Command>,
    /// A meta row's image path read before its image row (the image lies in an earlier block): applied by `prepend`.
    pending_name: Option<String>,
}

impl From<Vec<Record>> for Conversation {
    fn from(records: Vec<Record>) -> Self {
        let mut conversation = Self::default();
        conversation.extend(records);
        conversation
    }
}

impl Conversation {
    /// Adds the records `Reader::follow` returned after the last entries.
    pub fn extend(&mut self, records: Vec<Record>) {
        for record in records {
            self.newer |= record.meta().is_some_and(|meta| meta.newer);
            match record {
                Record::User { text, image_ids, images, from_user: true, meta, span, .. } if !text.is_empty() || !image_ids.is_empty() => {
                    let images = images.into_iter().enumerate();
                    self.attached.extend(images.map(|(nth, media_type)| Attachment::Image { media_type, named: None, nth, span }));
                    self.entries.push(Entry::Message { text, image_ids, at: meta.at, span });
                }
                Record::User { image_source: Some(path), from_user: false, .. } => self.name_last_image(path),
                Record::User { tool_result: Some(result), span, .. } => self.join_result(result, span),
                Record::Assistant { text, tools, meta, span } => {
                    if !text.is_empty() {
                        self.commands.extend(command::shell_blocks(&text).into_iter().map(|text| Command { text, source: CommandSource::Block, span }));
                        self.entries.push(Entry::Reply { text, at: meta.at, span });
                    }
                    for call in tools {
                        self.calls.insert(call.id.clone(), self.entries.len());
                        let entry = self.entry_of_call(call, meta.at, span);
                        self.entries.push(entry);
                    }
                }
                Record::Attached { path, .. } => self.attached.push(Attachment::File { path, role: FileRole::Attached }),
                Record::Unknown { kind, span } => self.entries.push(Entry::Unknown { kind, span }),
                _ => {}
            }
        }
    }

    /// Adds the records `Reader::before` returned before the first entries.
    pub fn prepend(&mut self, records: Vec<Record>) {
        let mut older = Self::from(records);
        if let Some(path) = self.pending_name.take() {
            self.pending_name = name_last_image(&mut older.attached, path);
        }
        let waiting = std::mem::take(&mut self.waiting);
        for (id, (result, span)) in waiting {
            match older.calls.get(&id) {
                Some(&index) => older.set_result(index, result, span),
                None => {
                    self.waiting.insert(id, (result, span));
                }
            }
        }
        let shift = older.entries.len();
        older.entries.append(&mut self.entries);
        self.entries = older.entries;
        self.calls.values_mut().for_each(|index| *index += shift);
        self.calls.extend(older.calls);
        self.waiting.extend(older.waiting);
        self.newer |= older.newer;
        older.attached.append(&mut self.attached);
        self.attached = older.attached;
        older.commands.append(&mut self.commands);
        self.commands = older.commands;
        if older.pending_name.is_some() {
            self.pending_name = older.pending_name;
        }
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The attachments in file order: the images (by span, never their bytes), the files the user attached and the
    /// files Claude read or wrote.
    pub fn attachments(&self) -> Vec<Attachment> {
        let mut seen = HashSet::new();
        let mut listed = Vec::new();
        for attachment in &self.attached {
            let new = match attachment {
                Attachment::File { path, role } => seen.insert((path.as_str(), *role)),
                _ => true,
            };
            if new {
                listed.push(attachment.clone());
            }
        }
        listed
    }

    /// The commands in file order: shell code blocks of replies and the commands of shell tool calls.
    pub fn commands(&self) -> Vec<Command> {
        self.commands.clone()
    }

    /// True when a record's `version` is above the newest fixture's (2.1.346), compared per numeric part.
    pub fn newer(&self) -> bool {
        self.newer
    }

    /// The sum of `Entry::kept_bytes` of the entries, and the results still waiting for their call.
    pub fn kept_bytes(&self) -> usize {
        let waiting: usize = self.waiting.iter().map(|(id, (result, _))| id.len() + result.summary.len()).sum();
        let attached: usize = self.attached.iter().map(Attachment::kept_bytes).sum();
        let commands: usize = self.commands.iter().map(|command| size_of::<Command>() + command.text.len()).sum();
        self.entries.iter().map(Entry::kept_bytes).sum::<usize>() + waiting + attached + commands
    }

    /// The entry of a tool call; a file tool also adds its file to the attachments and a shell tool its command.
    fn entry_of_call(&mut self, call: crate::record::ToolCall, at: Option<SystemTime>, span: Span) -> Entry {
        match call.act {
            ToolAct::Subagent { description } => {
                return Entry::Subagent(Subagent { agent_id: String::new(), description, summary: String::new(), result: None, span });
            }
            ToolAct::Read => self.attached.push(Attachment::File { path: call.target.clone(), role: FileRole::Read }),
            ToolAct::Wrote => self.attached.push(Attachment::File { path: call.target.clone(), role: FileRole::Wrote }),
            ToolAct::Shell => self.commands.push(Command { text: call.target.clone(), source: CommandSource::ToolCall, span }),
            ToolAct::Other => {}
        }
        Entry::Tool { verb: call.verb, target: short(&call.target), summary: String::new(), result: None, at, span }
    }

    /// A meta row's `[Image: source: <path>]` names the image before it.
    fn name_last_image(&mut self, path: String) {
        if let Some(path) = name_last_image(&mut self.attached, path) {
            self.pending_name = Some(path);
        }
    }

    fn join_result(&mut self, result: ToolResult, span: Span) {
        match self.calls.get(&result.id) {
            Some(&index) => self.set_result(index, result, span),
            None => {
                self.waiting.insert(result.id.clone(), (result, span));
            }
        }
    }

    fn set_result(&mut self, index: usize, result: ToolResult, span: Span) {
        match &mut self.entries[index] {
            Entry::Tool { summary, result: line, .. } => {
                *summary = result.summary;
                *line = Some(span);
            }
            Entry::Subagent(call) => {
                call.summary = result.summary;
                call.agent_id = result.agent_id.unwrap_or_default();
                call.result = Some(span);
            }
            _ => {}
        }
    }
}

/// Names the last image of `attached` when it has none yet; gives the path back when there is no such image.
fn name_last_image(attached: &mut [Attachment], path: String) -> Option<String> {
    match attached.iter_mut().rev().find(|attachment| matches!(attachment, Attachment::Image { .. })) {
        Some(Attachment::Image { named: named @ None, .. }) => {
            *named = Some(path);
            None
        }
        _ => Some(path),
    }
}
