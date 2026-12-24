//! Headless session identities and provider operations.

pub mod mixed;

use std::any::Any;
use std::fmt::Write;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SessionKey {
    provider: String,
    native: String,
}

impl SessionKey {
    pub fn new(provider: &str, native: &str) -> Self {
        Self { provider: provider.to_owned(), native: native.to_owned() }
    }

    pub fn provider(&self) -> &str {
        &self.provider
    }

    pub fn native(&self) -> &str {
        &self.native
    }

    /// One safe, reversible filename component. This encoding is for local storage.
    pub fn storage_name(&self) -> String {
        let mut name = String::from("v1_");
        encode_hex(&mut name, &self.provider);
        name.push('_');
        encode_hex(&mut name, &self.native);
        name
    }

    pub fn from_storage_name(name: &str) -> Option<Self> {
        let (provider, native) = name.strip_prefix("v1_")?.split_once('_')?;
        Some(Self { provider: decode_hex(provider)?, native: decode_hex(native)? })
    }
}

fn encode_hex(output: &mut String, value: &str) {
    for byte in value.bytes() {
        let _ = write!(output, "{byte:02x}");
    }
}

fn decode_hex(value: &str) -> Option<String> {
    if !value.len().is_multiple_of(2)
        || !value.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return None;
    }
    let bytes: Option<Vec<_>> =
        (0..value.len()).step_by(2).map(|index| u8::from_str_radix(&value[index..index + 2], 16).ok()).collect();
    String::from_utf8(bytes?).ok()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionState {
    Unknown,
    Ended,
    Idle,
    Working,
    Waiting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionAction {
    Resume,
    Send,
    Delete,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Capabilities {
    pub resume: bool,
    pub send: bool,
    pub delete: bool,
}

impl Capabilities {
    pub fn permits(&self, action: SessionAction, state: SessionState) -> bool {
        match action {
            SessionAction::Resume => self.resume && state == SessionState::Ended,
            SessionAction::Send => self.send && state == SessionState::Idle,
            SessionAction::Delete => self.delete && state == SessionState::Ended,
        }
    }
}

/// Process evidence supplied by the adapter caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessStart {
    Known(u64),
    Missing,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionSummary {
    pub key: SessionKey,
    pub folder: PathBuf,
    pub title: Option<String>,
    pub first: Option<SystemTime>,
    pub last: Option<SystemTime>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionObservation {
    pub state: SessionState,
    pub pid: Option<u32>,
    pub at: Option<SystemTime>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionFault {
    pub key: Option<SessionKey>,
    pub reason: String,
}

#[derive(Debug, Default)]
pub struct SessionListing {
    pub sessions: Vec<SessionSummary>,
    pub faults: Vec<SessionFault>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConversationEntry {
    Message { text: String, at: Option<SystemTime> },
    Reply { text: String, at: Option<SystemTime> },
    Tool { verb: String, target: String, summary: String, detail: Option<String>, at: Option<SystemTime> },
    Subagent { label: String, detail: Option<String> },
    Unknown { kind: String },
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ConversationPage {
    /// The new page, appended by follow or prepended by before.
    pub entries: Vec<ConversationEntry>,
    /// Replacements addressed in the loaded entries before appending `entries`.
    pub updates: Vec<(usize, ConversationEntry)>,
    /// The source was replaced or truncated. Discard loaded entries and use this page.
    pub restarted: bool,
}

pub trait ConversationReader {
    fn tail(&mut self) -> io::Result<ConversationPage>;
    fn before(&mut self) -> io::Result<ConversationPage>;
    fn follow(&mut self) -> io::Result<ConversationPage>;
    fn detail(&self, token: &str) -> io::Result<String>;
}

#[derive(Debug, PartialEq, Eq)]
pub enum DeleteError {
    Unavailable,
    InvalidTarget,
    NotFound,
    StateChanged(SessionState),
    Partial { remaining: Vec<PathBuf>, reason: String },
}

pub trait SessionProvider {
    fn id(&self) -> &str;
    fn list(&self, folder: &Path) -> SessionListing;
    fn observe(&self, folder: &Path, key: &SessionKey) -> SessionObservation;
    fn capabilities(&self, key: &SessionKey) -> Capabilities;
    fn conversation(&self, folder: &Path, key: &SessionKey) -> io::Result<Box<dyn ConversationReader>>;
    fn forget_confirmed(&self, folder: &Path, key: &SessionKey) -> Result<(), DeleteError>;

    /// Freshly observes a session whose creation directory matches the exact listed directory.
    fn observe_exact(&self, _project: &Path, _key: &SessionKey, _cwd: &Path) -> Option<SessionObservation> {
        None
    }

    /// Captures the exact source and creation directory before the caller asks for confirmation.
    fn select_forget(&self, _project: &Path, _key: &SessionKey, _cwd: &Path) -> Result<Box<dyn Any>, DeleteError> {
        Err(DeleteError::Unavailable)
    }

    /// Consumes a selection after rechecking its source and current state, before any removal.
    fn forget_selected(&self, _folder: &Path, _key: &SessionKey, _selection: Box<dyn Any>) -> Result<(), DeleteError> {
        Err(DeleteError::Unavailable)
    }
}
