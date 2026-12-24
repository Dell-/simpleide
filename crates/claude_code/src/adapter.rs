//! Claude Code's provider interface for the shared session domain.

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fs::{File, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use agent_sessions::{
    Capabilities, ConversationReader, DeleteError, ProcessStart, SessionFault, SessionKey, SessionListing,
    SessionObservation, SessionProvider, SessionState, SessionSummary,
};

use crate::home::ClaudeHome;
use crate::state::Status;
use crate::{forget, os, registry, sessions};

mod conversation;

const PROVIDER: &str = "claude_code";

struct ListedProject {
    folder: PathBuf,
    known: sessions::Known,
    paths: HashMap<String, Option<PathBuf>>,
}

struct ForgetSelection {
    adapter: Rc<()>,
    project: PathBuf,
    key: SessionKey,
    path: PathBuf,
    cwd: PathBuf,
    metadata: Metadata,
    // Keep the original inode allocated through dispatch.
    _file: File,
}

pub struct ClaudeAdapter<'a> {
    home: ClaudeHome,
    app_home: PathBuf,
    listed: RefCell<Option<ListedProject>>,
    process_start: &'a dyn Fn(u32) -> ProcessStart,
    deletion_owner: Rc<()>,
}

impl<'a> ClaudeAdapter<'a> {
    pub fn new(home: ClaudeHome, app_home: PathBuf, process_start: &'a dyn Fn(u32) -> ProcessStart) -> Self {
        Self { home, app_home, listed: RefCell::new(None), process_start, deletion_owner: Rc::new(()) }
    }

    fn transcript(&self, folder: &Path, key: &SessionKey) -> io::Result<sessions::OwnedTranscript> {
        if !valid_key(key) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid Claude Code session key"));
        }
        sessions::transcript(&self.home, folder, key.native())
    }

    fn registry_state(&self, key: &SessionKey) -> SessionObservation {
        let unknown = SessionObservation { state: SessionState::Unknown, pid: None, at: None };
        let Ok(entries) = registry::checked_entries(&self.home) else { return unknown };
        let mut current = None;
        for entry in entries.iter().filter(|entry| entry.session == key.native()) {
            match (self.process_start)(entry.pid) {
                ProcessStart::Known(start) if start == entry.proc_start => {
                    if current.is_some() {
                        return unknown;
                    }
                    let state = match &entry.status {
                        Status::Working => SessionState::Working,
                        Status::Waiting(_) => SessionState::Waiting,
                        Status::Idle => SessionState::Idle,
                    };
                    current = Some(SessionObservation { state, pid: Some(entry.pid), at: entry.updated });
                }
                ProcessStart::Unknown => return unknown,
                ProcessStart::Missing | ProcessStart::Known(_) => {}
            }
        }
        current.unwrap_or(SessionObservation { state: SessionState::Ended, pid: None, at: None })
    }
}

fn valid_key(key: &SessionKey) -> bool {
    key.provider() == PROVIDER && forget::is_uuid(key.native())
}

impl SessionProvider for ClaudeAdapter<'_> {
    fn id(&self) -> &str {
        PROVIDER
    }

    fn list(&self, folder: &Path) -> SessionListing {
        let mut cache = self.listed.borrow_mut();
        let empty = sessions::Known::new();
        let known = cache.as_ref().filter(|listed| listed.folder == folder).map_or(&empty, |listed| &listed.known);
        let listed = sessions::list_owned(&self.home, folder, known);
        let mut paths = HashMap::new();
        for (id, path) in listed.transcripts() {
            paths.entry(id.to_owned()).and_modify(|stored| *stored = None).or_insert_with(|| Some(path.to_path_buf()));
        }
        *cache = Some(ListedProject { folder: folder.to_path_buf(), known: listed.known(), paths });
        SessionListing {
            sessions: listed
                .cards
                .into_iter()
                .map(|card| SessionSummary {
                    key: SessionKey::new(PROVIDER, &card.id),
                    folder: card.subfolder.map_or_else(|| folder.to_path_buf(), |sub| folder.join(sub)),
                    title: card.title,
                    first: card.first,
                    last: card.last,
                })
                .collect(),
            faults: listed
                .faults
                .into_iter()
                .map(|fault| SessionFault {
                    key: Some(SessionKey::new(PROVIDER, &fault.session)),
                    reason: fault.reason,
                })
                .collect(),
        }
    }

    fn observe(&self, folder: &Path, key: &SessionKey) -> SessionObservation {
        let cached = self
            .listed
            .borrow()
            .as_ref()
            .filter(|listed| listed.folder == folder)
            .and_then(|listed| {
                let path = listed.paths.get(key.native())?.as_ref()?;
                let file = crate::os::owned_file(path).ok()?;
                listed.known.owns(path, &file).ok()
            })
            .unwrap_or(false);
        if !valid_key(key) || !cached && self.transcript(folder, key).is_err() {
            return SessionObservation { state: SessionState::Unknown, pid: None, at: None };
        }
        self.registry_state(key)
    }

    fn capabilities(&self, key: &SessionKey) -> Capabilities {
        let supported = valid_key(key);
        Capabilities { resume: supported, send: supported, delete: supported }
    }

    fn conversation(&self, folder: &Path, key: &SessionKey) -> io::Result<Box<dyn ConversationReader>> {
        Ok(Box::new(conversation::ClaudeReader::new(&self.transcript(folder, key)?.path, folder)))
    }

    fn observe_exact(&self, project: &Path, key: &SessionKey, cwd: &Path) -> Option<SessionObservation> {
        let source = self.transcript(project, key).ok()?;
        (source.cwd == cwd).then(|| self.registry_state(key))
    }

    fn forget_confirmed(&self, folder: &Path, key: &SessionKey) -> Result<(), DeleteError> {
        self.forget_in_scope(folder, key, None)
    }

    fn select_forget(&self, project: &Path, key: &SessionKey, cwd: &Path) -> Result<Box<dyn Any>, DeleteError> {
        let source = self.deletion_source(project, key)?;
        if source.cwd != cwd {
            return Err(DeleteError::InvalidTarget);
        }
        let metadata = source.file.metadata().map_err(|_| DeleteError::InvalidTarget)?;
        if os::file_change(&metadata).is_none() {
            return Err(DeleteError::Unavailable);
        }
        Ok(Box::new(ForgetSelection {
            adapter: self.deletion_owner.clone(),
            project: project.to_path_buf(),
            key: key.clone(),
            path: source.path,
            cwd: source.cwd,
            metadata,
            _file: source.file,
        }))
    }

    fn forget_selected(&self, folder: &Path, key: &SessionKey, selection: Box<dyn Any>) -> Result<(), DeleteError> {
        let selection = selection.downcast::<ForgetSelection>().map_err(|_| DeleteError::InvalidTarget)?;
        if !Rc::ptr_eq(&selection.adapter, &self.deletion_owner) || selection.project != folder || &selection.key != key
        {
            return Err(DeleteError::InvalidTarget);
        }
        self.forget_in_scope(folder, key, Some(&selection))
    }
}

impl ClaudeAdapter<'_> {
    fn deletion_source(&self, folder: &Path, key: &SessionKey) -> Result<sessions::OwnedTranscript, DeleteError> {
        self.transcript(folder, key).map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => DeleteError::NotFound,
            _ => DeleteError::InvalidTarget,
        })
    }

    fn forget_in_scope(
        &self,
        folder: &Path,
        key: &SessionKey,
        selection: Option<&ForgetSelection>,
    ) -> Result<(), DeleteError> {
        let source = self.deletion_source(folder, key)?;
        let state = self.registry_state(key).state;
        if state != SessionState::Ended {
            return Err(DeleteError::StateChanged(state));
        }
        if let Some(selection) = selection {
            if source.path != selection.path || source.cwd != selection.cwd {
                return Err(DeleteError::InvalidTarget);
            }
            let current = source.file.metadata().map_err(|_| DeleteError::InvalidTarget)?;
            if !os::same_file(&selection.metadata, &current)
                || os::file_change(&selection.metadata) != os::file_change(&current)
                || selection.metadata.len() != current.len()
            {
                return Err(DeleteError::InvalidTarget);
            }
        }
        forget::forget_transcript(&self.home, &self.app_home, &source.path, key.native()).map_err(|error| match error {
            forget::ForgetError::Failed { path, left, reason } => {
                DeleteError::Partial { remaining: std::iter::once(path).chain(left).collect(), reason }
            }
            forget::ForgetError::NotFound => DeleteError::NotFound,
            forget::ForgetError::Running => DeleteError::StateChanged(SessionState::Working),
            forget::ForgetError::NotAnId => DeleteError::InvalidTarget,
        })
    }
}
