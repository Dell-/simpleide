use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use agent_sessions::{ConversationEntry, ConversationPage, ConversationReader};

use crate::conversation::{Conversation, Entry};
use crate::record::Span;
use crate::transcript::Reader;

static SOURCE: AtomicU64 = AtomicU64::new(0);

pub(super) struct ClaudeReader {
    reader: Reader,
    conversation: Conversation,
    source: u64,
}

impl ClaudeReader {
    pub(super) fn new(path: &Path, folder: &Path) -> Self {
        Self {
            reader: Reader::for_provider(path, folder),
            conversation: Conversation::default(),
            source: next_source(),
        }
    }

    fn entry(&self, entry: &Entry) -> ConversationEntry {
        let token = |span: Span| format!("{}:{}:{}", self.source, span.offset, span.len);
        match entry {
            Entry::Message { text, at, .. } => ConversationEntry::Message { text: text.clone(), at: *at },
            Entry::Reply { text, at, .. } => ConversationEntry::Reply { text: text.clone(), at: *at },
            Entry::Tool { verb, target, summary, result, at, .. } => ConversationEntry::Tool {
                verb: verb.clone(),
                target: target.clone(),
                summary: summary.clone(),
                detail: result.map(token),
                at: *at,
            },
            Entry::Subagent(subagent) => {
                ConversationEntry::Subagent { label: subagent.description.clone(), detail: subagent.result.map(token) }
            }
            Entry::Unknown { kind, .. } => ConversationEntry::Unknown { kind: kind.clone() },
        }
    }
}

fn next_source() -> u64 {
    SOURCE.fetch_add(1, Ordering::Relaxed)
}

fn result(entry: &Entry) -> Option<Span> {
    match entry {
        Entry::Tool { result, .. } => *result,
        Entry::Subagent(agent) => agent.result,
        _ => None,
    }
}

impl ConversationReader for ClaudeReader {
    fn tail(&mut self) -> io::Result<ConversationPage> {
        self.conversation = self.reader.tail()?.into();
        self.source = next_source();
        Ok(ConversationPage {
            entries: self.conversation.entries().iter().map(|entry| self.entry(entry)).collect(),
            ..ConversationPage::default()
        })
    }

    fn before(&mut self) -> io::Result<ConversationPage> {
        let records = self.reader.before()?;
        let count = self.conversation.entries().len();
        self.conversation.prepend(records);
        let all = self.conversation.entries();
        Ok(ConversationPage {
            entries: all[..all.len() - count].iter().map(|entry| self.entry(entry)).collect(),
            ..ConversationPage::default()
        })
    }

    fn follow(&mut self) -> io::Result<ConversationPage> {
        let records = self.reader.follow()?;
        if self.reader.restarted() {
            self.source = next_source();
            self.conversation = records.into();
            return Ok(ConversationPage {
                entries: self.conversation.entries().iter().map(|entry| self.entry(entry)).collect(),
                restarted: true,
                ..ConversationPage::default()
            });
        }
        let previous: Vec<_> = self.conversation.entries().iter().map(result).collect();
        self.conversation.extend(records);
        let all = self.conversation.entries();
        let (loaded, appended) = all.split_at(previous.len());
        let updates = loaded
            .iter()
            .zip(previous)
            .enumerate()
            .filter(|(_, (entry, old))| result(entry) != *old)
            .map(|(index, (entry, _))| (index, self.entry(entry)))
            .collect();
        Ok(ConversationPage {
            entries: appended.iter().map(|entry| self.entry(entry)).collect(),
            updates,
            restarted: false,
        })
    }

    fn detail(&self, token: &str) -> io::Result<String> {
        let invalid = || io::Error::new(io::ErrorKind::InvalidInput, "unknown Claude Code conversation detail");
        let (source, span) = token.split_once(':').ok_or_else(invalid)?;
        let (offset, len) = span.split_once(':').ok_or_else(invalid)?;
        if source.parse::<u64>().ok() != Some(self.source) {
            return Err(invalid());
        }
        let span = Span { offset: offset.parse().map_err(|_| invalid())?, len: len.parse().map_err(|_| invalid())? };
        if !self.conversation.entries().iter().any(|entry| result(entry) == Some(span)) {
            return Err(invalid());
        }
        self.reader.read_current_span(span)
    }
}
