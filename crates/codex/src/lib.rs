//! Headless adapter for retained Codex sessions.

mod catalog;
mod os;
mod reader;
mod record;
mod source;

use std::collections::HashMap;
use std::io;
use std::sync::Mutex;

use catalog::{Catalog, Summary, Verification, fault};
use os::Stamp;
use reader::Reader;
use source::{Source, folder, invalid, uuid};
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};

use agent_sessions::{
    Capabilities, ConversationReader, DeleteError, SessionKey, SessionListing, SessionObservation, SessionProvider,
    SessionState,
};

pub struct CodexProvider {
    root: PathBuf,
    page_lines: usize,
    summaries: Mutex<HashMap<String, Summary>>,
    verification: Mutex<HashMap<SessionKey, Verification>>,
}

impl CodexProvider {
    /// Uses an explicitly supplied Codex storage root.
    pub fn new(root: PathBuf) -> Self {
        Self { root, page_lines: 64, summaries: Mutex::default(), verification: Mutex::default() }
    }

    /// Bounds a conversation page by the number of physical records examined.
    pub fn with_page_lines(mut self, page_lines: NonZeroUsize) -> Self {
        self.page_lines = page_lines.get().min(128);
        self
    }

    fn target(&self, project: &Path, key: &SessionKey) -> io::Result<(PathBuf, Source)> {
        if key.provider() != self.id() || !uuid(key.native()) {
            return Err(invalid("invalid Codex session key"));
        }
        let project = folder(project).ok_or_else(|| invalid("invalid project scope"))?;
        let catalog = Catalog::read(&self.root);
        let path = catalog.authoritative_path(key.native())?;
        let source = Source::open(path, key.native())?;
        if !source.header.cwd.starts_with(project) {
            return Err(invalid("Codex session is outside the project"));
        }
        Ok((path.to_owned(), source))
    }
}

/// Trusted evidence furnished by the caller. Retained history cannot attest any of these fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumeEvidence {
    pub key: SessionKey,
    pub root: PathBuf,
    pub generation: u64,
    pub state: SessionState,
    pub executable: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResumeRefusal {
    InvalidTarget,
    EvidenceChanged,
    UnverifiedState,
    UnverifiedHistory,
    MissingExecutable,
}

/// Structured request for a later authorized launcher. Preflight does not start a process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumeRequest {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub root: PathBuf,
}

/// Immutable path, scope and source generation verified by the adapter before synthetic preflight.
#[derive(Debug)]
pub struct ResumeSelection {
    project: PathBuf,
    key: SessionKey,
    root: PathBuf,
    path: PathBuf,
    stamp: Stamp,
    cwd: PathBuf,
}

impl CodexProvider {
    /// Advances a bounded verification of the source. An unverified long history may need another call.
    pub fn select_resume(&self, project: &Path, key: &SessionKey) -> Result<ResumeSelection, ResumeRefusal> {
        let (path, mut source) = self.target(project, key).map_err(|_| ResumeRefusal::InvalidTarget)?;
        let mut pending = self.verification.lock().map_err(|_| ResumeRefusal::UnverifiedHistory)?;
        // Open selections carry their own verified generation. Bound storage for abandoned attempts.
        if pending.len() >= 256 && !pending.contains_key(key) {
            pending.clear();
        }
        let progress = pending.entry(key.clone()).or_insert_with(|| Verification::new(&source));
        if progress.stamp != source.stamp {
            *progress = Verification::new(&source);
        }
        if !progress.advance(&mut source, key.native()).map_err(|_| ResumeRefusal::InvalidTarget)? {
            return Err(ResumeRefusal::UnverifiedHistory);
        }
        Ok(ResumeSelection {
            project: project.to_owned(),
            key: key.clone(),
            root: self.root.clone(),
            path,
            stamp: source.stamp,
            cwd: source.header.cwd,
        })
    }

    /// Revalidates the immutable source and compares selected and current trusted lifecycle evidence.
    pub fn preflight_resume(
        &self,
        selection: &ResumeSelection,
        selected: &ResumeEvidence,
        current: &ResumeEvidence,
    ) -> Result<ResumeRequest, ResumeRefusal> {
        if selected.key != selection.key || selected.root != selection.root || selection.root != self.root {
            return Err(ResumeRefusal::InvalidTarget);
        }
        if current.executable.is_none() {
            return Err(ResumeRefusal::MissingExecutable);
        }
        if selected != current {
            return Err(ResumeRefusal::EvidenceChanged);
        }
        if current.state != SessionState::Ended {
            return Err(ResumeRefusal::UnverifiedState);
        }
        let program = current
            .executable
            .as_ref()
            .filter(|path| path.is_absolute() && path.file_name().is_some())
            .ok_or(ResumeRefusal::MissingExecutable)?;
        let (path, source) =
            self.target(&selection.project, &selection.key).map_err(|_| ResumeRefusal::EvidenceChanged)?;
        if path != selection.path || source.stamp != selection.stamp || source.header.cwd != selection.cwd {
            return Err(ResumeRefusal::EvidenceChanged);
        }
        source.stable().map_err(|_| ResumeRefusal::EvidenceChanged)?;
        Ok(ResumeRequest {
            program: program.clone(),
            args: vec!["resume".to_owned(), selection.key.native().to_owned()],
            cwd: selection.cwd.clone(),
            root: self.root.clone(),
        })
    }
}

impl SessionProvider for CodexProvider {
    fn id(&self) -> &str {
        "codex"
    }

    fn list(&self, project: &Path) -> SessionListing {
        let Some(project) = folder(project) else {
            return SessionListing { faults: vec![fault(None, "invalid project scope")], ..SessionListing::default() };
        };
        let catalog = Catalog::read(&self.root);
        let mut faults = catalog.faults.clone();
        let names = catalog::names(&self.root).unwrap_or_else(|_| {
            faults.push(fault(None, "Codex name index unavailable"));
            HashMap::new()
        });
        let Ok(mut cache) = self.summaries.lock() else {
            return SessionListing {
                faults: vec![fault(None, "Codex listing cache unavailable")],
                ..SessionListing::default()
            };
        };
        let mut sessions = Vec::new();
        cache.retain(|id, _| catalog.paths.contains_key(id));
        for id in catalog.paths.keys() {
            let result = catalog.resolve(id).and_then(|path| update_summary(&mut cache, id, path));
            match result {
                Ok(summary) if summary.header.cwd.starts_with(&project) => {
                    if summary.limited() {
                        faults.push(fault(Some(id), "Codex activity or history is incomplete"));
                    }
                    sessions.push(summary.row(id, names.get(id)));
                }
                Ok(_) => {}
                Err(error) => faults.push(fault(Some(id), &error.to_string())),
            }
        }
        sessions.sort_unstable_by(|left, right| {
            right.last.cmp(&left.last).then_with(|| left.key.native().cmp(right.key.native()))
        });
        SessionListing { sessions, faults }
    }

    fn observe(&self, _folder: &Path, _key: &SessionKey) -> SessionObservation {
        SessionObservation { state: SessionState::Unknown, pid: None, at: None }
    }

    fn capabilities(&self, _key: &SessionKey) -> Capabilities {
        Capabilities::default()
    }

    fn conversation(&self, project: &Path, key: &SessionKey) -> io::Result<Box<dyn ConversationReader>> {
        let (path, source) = self.target(project, key)?;
        Ok(Box::new(Reader::new(self.root.clone(), path, key.native().to_owned(), source, self.page_lines)?))
    }

    fn forget_confirmed(&self, _folder: &Path, key: &SessionKey) -> Result<(), DeleteError> {
        if key.provider() != self.id() || !uuid(key.native()) {
            return Err(DeleteError::InvalidTarget);
        }
        Err(DeleteError::Unavailable)
    }
}

fn update_summary<'a>(cache: &'a mut HashMap<String, Summary>, id: &str, path: &Path) -> io::Result<&'a Summary> {
    let file = os::open_file(path)?;
    let stamp = os::stamp(&file.metadata()?)?;
    if cache.get(id).is_some_and(|existing| existing.checkpoint.stamp == stamp) {
        return Ok(&cache[id]);
    }
    let mut source = Source::from_file(file, stamp, id, catalog::SUMMARY_HEADER)?;
    let summary = Summary::update(&mut source, id, cache.remove(id))?;
    Ok(cache.entry(id.to_owned()).or_insert(summary))
}
