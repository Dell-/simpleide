//! Headless, per-window composition of independent session providers.

use std::any::Any;
use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::{
    ConversationEntry, ConversationPage, ConversationReader, DeleteError, SessionAction, SessionFault, SessionKey,
    SessionListing, SessionObservation, SessionProvider, SessionState, SessionSummary,
};

pub struct MixedSessions<'a> {
    providers: BTreeMap<String, Provider<'a>>,
    window: u64,
    project: Option<PathBuf>,
    readers: HashMap<SessionKey, OpenReader>,
    selected: Option<Selection>,
}

// The allocation itself identifies pending work. A ticket keeps it alive, so a
// new request or selection cannot reuse its identity, even in another model.
struct Provider<'a> {
    adapter: &'a dyn SessionProvider,
    request: Option<Arc<()>>,
    rows: HashMap<SessionKey, MixedRow>,
    faults: Vec<SessionFault>,
}

struct OpenReader {
    folder: PathBuf,
    generation: Arc<()>,
    entries: Vec<ConversationEntry>,
}

#[derive(Clone)]
struct Selection {
    key: SessionKey,
    folder: PathBuf,
    generation: Arc<()>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct DuplicateProvider(pub String);

pub struct ListTicket {
    provider: String,
    request: Arc<()>,
}

pub struct ReadTicket {
    key: SessionKey,
    generation: Arc<()>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageKind {
    Tail,
    Before,
    Follow,
}

#[derive(Debug, PartialEq, Eq)]
pub struct MixedRow {
    pub summary: SessionSummary,
    pub state: SessionState,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub live: Vec<MixedRow>,
    pub ended: Vec<MixedRow>,
    pub unknown: Vec<MixedRow>,
    pub faults: Vec<(String, SessionFault)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalLink {
    pub key: SessionKey,
    pub window: u64,
    pub terminal: u64,
    pub incarnation: u64,
    pub pid: u32,
    pub process_start: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub struct LaunchRequest {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub environment: Vec<(String, String)>,
}

pub trait ActionPorts {
    /// Returns current verified ownership of an exact terminal and process, if available.
    fn link(&self, key: &SessionKey) -> Option<TerminalLink>;
    /// The effect edge must reject a target that changed since validation.
    fn focus(&mut self, link: &TerminalLink) -> bool;
    /// The effect edge must reject a target that changed since validation.
    fn send(&mut self, link: &TerminalLink, text: &str) -> bool;
    /// Capture the owning edge's immutable, provider-specific selection data.
    fn select_resume(&self, project: &Path, row: &SessionSummary) -> Option<Box<dyn Any>>;
    /// Prepare at use time, revalidating the original selection against fresh evidence.
    fn prepare_resume(&self, project: &Path, row: &SessionSummary, selected: &dyn Any) -> Option<LaunchRequest>;
    fn start(&mut self, key: &SessionKey, request: LaunchRequest) -> bool;
}

pub enum Action {
    Focus,
    Send(String),
    Resume,
    ForgetConfirmed,
}

pub struct ActionIntent {
    target: Selection,
    action: PendingAction,
}

enum PendingAction {
    Focus(TerminalLink),
    Send(TerminalLink, String),
    Resume(Box<dyn Any>),
    ForgetConfirmed(Box<dyn Any>),
}

#[derive(Debug, PartialEq, Eq)]
pub enum ActionRefusal {
    MissingTarget,
    StaleTarget,
    Unavailable,
    EffectRefused,
    Delete(DeleteError),
}

impl<'a> MixedSessions<'a> {
    pub fn new(window: u64, providers: Vec<&'a dyn SessionProvider>) -> Result<Self, DuplicateProvider> {
        let mut registered = BTreeMap::new();
        for adapter in providers {
            let source = Provider { adapter, request: None, rows: HashMap::new(), faults: Vec::new() };
            if registered.insert(adapter.id().to_owned(), source).is_some() {
                return Err(DuplicateProvider(adapter.id().to_owned()));
            }
        }
        Ok(Self { providers: registered, window, project: None, readers: HashMap::new(), selected: None })
    }

    pub fn activate(&mut self, project: PathBuf) {
        self.project = Some(project);
        self.selected = None;
        self.readers.clear();
        for source in self.providers.values_mut() {
            source.clear();
        }
    }

    pub fn invalidate_source(&mut self, provider: &str) {
        if let Some(source) = self.providers.get_mut(provider) {
            source.clear();
            self.retain_targets(provider);
        }
    }

    pub fn replace_provider(&mut self, provider: &'a dyn SessionProvider) -> bool {
        let id = provider.id();
        let Some(source) = self.providers.get_mut(id) else {
            return false;
        };
        source.adapter = provider;
        self.invalidate_source(id);
        true
    }

    pub fn begin_list(&mut self, provider: &str) -> Option<ListTicket> {
        self.project.as_ref()?;
        let source = self.providers.get_mut(provider)?;
        let request = Arc::new(());
        source.request = Some(request.clone());
        Some(ListTicket { provider: provider.to_owned(), request })
    }

    /// An outright read failure is distinct from an optional warning in a successful listing.
    pub fn apply_list(&mut self, ticket: ListTicket, result: Result<SessionListing, SessionFault>) -> bool {
        let Some(project) = self.project.as_deref() else {
            return false;
        };
        let Some(source) = self.providers.get_mut(&ticket.provider) else {
            return false;
        };
        if !source.request.as_ref().is_some_and(|request| Arc::ptr_eq(request, &ticket.request)) {
            return false;
        }
        source.request = None;

        let listing = result.unwrap_or_else(|fault| SessionListing { sessions: Vec::new(), faults: vec![fault] });
        source.rows = listing
            .sessions
            .into_iter()
            .filter(|summary| summary.key.provider() == ticket.provider && summary.folder.starts_with(project))
            .map(|summary| {
                let state = source.adapter.observe(project, &summary.key).state;
                (summary.key.clone(), MixedRow { summary, state })
            })
            .collect();
        source.faults = listing
            .faults
            .into_iter()
            .filter(|fault| fault.key.as_ref().is_none_or(|key| key.provider() == ticket.provider))
            .collect();
        self.retain_targets(&ticket.provider);
        true
    }

    pub fn snapshot(&self, folder_filter: Option<&Path>) -> Snapshot {
        let mut snapshot = Snapshot::default();
        for (provider, source) in &self.providers {
            snapshot.faults.extend(source.faults.iter().map(|fault| (provider.clone(), fault.clone())));
            for row in source.rows.values() {
                if folder_filter.is_some_and(|filter| !row.summary.folder.starts_with(filter)) {
                    continue;
                }
                let group = match row.state {
                    SessionState::Idle | SessionState::Working | SessionState::Waiting => &mut snapshot.live,
                    SessionState::Ended => &mut snapshot.ended,
                    SessionState::Unknown => &mut snapshot.unknown,
                };
                group.push(MixedRow { summary: row.summary.clone(), state: row.state });
            }
        }
        for group in [&mut snapshot.live, &mut snapshot.ended, &mut snapshot.unknown] {
            group.sort_unstable_by(|left, right| {
                let (left, right) = (&left.summary, &right.summary);
                right
                    .last
                    .cmp(&left.last)
                    .then_with(|| left.key.provider().cmp(right.key.provider()))
                    .then_with(|| left.key.native().cmp(right.key.native()))
            });
        }
        snapshot
    }

    pub fn open_conversation(&mut self, key: &SessionKey) -> io::Result<Box<dyn ConversationReader>> {
        self.close_conversation(key);
        let (project, source, row) = self
            .target(key)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "session is not in the current listing"))?;
        let reader = source.adapter.conversation(project, key)?;
        self.readers.insert(
            key.clone(),
            OpenReader { folder: row.summary.folder.clone(), generation: Arc::new(()), entries: Vec::new() },
        );
        Ok(reader)
    }

    pub fn close_conversation(&mut self, key: &SessionKey) {
        self.readers.remove(key);
    }

    /// Dependent page reads and their application are serialized by the reader's caller.
    pub fn begin_read(&mut self, key: &SessionKey) -> Option<ReadTicket> {
        let reader = self.readers.get(key)?;
        Some(ReadTicket { key: key.clone(), generation: reader.generation.clone() })
    }

    pub fn apply_page(&mut self, ticket: ReadTicket, kind: PageKind, page: ConversationPage) -> bool {
        let Some(reader) = self.readers.get_mut(&ticket.key) else {
            return false;
        };
        if !Arc::ptr_eq(&reader.generation, &ticket.generation) {
            return false;
        }
        if page.restarted || kind == PageKind::Tail {
            reader.generation = Arc::new(());
            reader.entries = page.entries;
            if page.restarted {
                let source = self.providers.get_mut(ticket.key.provider()).expect("reader provider is registered");
                source.request = None;
                if let Some(selection) = &mut self.selected
                    && selection.key == ticket.key
                {
                    selection.generation = Arc::new(());
                }
            }
            return true;
        }
        if page.updates.iter().any(|(index, _)| *index >= reader.entries.len()) {
            return false;
        }
        for (index, entry) in page.updates {
            reader.entries[index] = entry;
        }
        match kind {
            PageKind::Before => {
                reader.entries.splice(..0, page.entries);
            }
            _ => reader.entries.extend(page.entries),
        }
        true
    }

    pub fn accept_detail(&self, ticket: ReadTicket, detail: io::Result<String>) -> Option<io::Result<String>> {
        let reader = self.readers.get(&ticket.key)?;
        Arc::ptr_eq(&reader.generation, &ticket.generation).then_some(detail)
    }

    pub fn entries(&self, key: &SessionKey) -> Option<&[ConversationEntry]> {
        Some(&self.readers.get(key)?.entries)
    }

    pub fn select(&mut self, key: Option<&SessionKey>) -> bool {
        let Some(key) = key else {
            self.selected = None;
            return true;
        };
        let Some((_, _, row)) = self.target(key) else {
            self.selected = None;
            return false;
        };
        if self.selected.as_ref().is_none_or(|selection| &selection.key != key) {
            self.selected =
                Some(Selection { key: key.clone(), folder: row.summary.folder.clone(), generation: Arc::new(()) });
        }
        true
    }

    pub fn intent(&self, action: Action, ports: &dyn ActionPorts) -> Result<ActionIntent, ActionRefusal> {
        let target = self.selected.as_ref().ok_or(ActionRefusal::MissingTarget)?;
        let key = &target.key;
        let (project, source, row) = self.target(key).ok_or(ActionRefusal::MissingTarget)?;
        let observation =
            source.adapter.observe_exact(project, key, &target.folder).ok_or(ActionRefusal::Unavailable)?;
        let capabilities = source.adapter.capabilities(key);
        let action = match action {
            Action::Focus => {
                PendingAction::Focus(self.current_link(key, &observation, ports).ok_or(ActionRefusal::Unavailable)?)
            }
            Action::Send(text) if capabilities.permits(SessionAction::Send, observation.state) => {
                let link = self.current_link(key, &observation, ports).ok_or(ActionRefusal::Unavailable)?;
                PendingAction::Send(link, text)
            }
            Action::Resume if capabilities.permits(SessionAction::Resume, observation.state) => {
                let seal = ports.select_resume(project, &row.summary).ok_or(ActionRefusal::Unavailable)?;
                PendingAction::Resume(seal)
            }
            Action::ForgetConfirmed if capabilities.permits(SessionAction::Delete, observation.state) => {
                let seal = source.adapter.select_forget(project, key, &target.folder).map_err(ActionRefusal::Delete)?;
                PendingAction::ForgetConfirmed(seal)
            }
            _ => return Err(ActionRefusal::Unavailable),
        };
        Ok(ActionIntent { target: target.clone(), action })
    }

    /// The intent is consumed whether dispatch succeeds or refuses.
    pub fn dispatch(&mut self, intent: ActionIntent, ports: &mut dyn ActionPorts) -> Result<(), ActionRefusal> {
        let ActionIntent { target, action } = intent;
        let key = &target.key;
        if !self.selected.as_ref().is_some_and(|selected| Arc::ptr_eq(&selected.generation, &target.generation)) {
            return Err(ActionRefusal::StaleTarget);
        }
        let (project, source, row) = self.target(key).ok_or(ActionRefusal::StaleTarget)?;
        if row.summary.folder != target.folder {
            return Err(ActionRefusal::StaleTarget);
        }
        let observation =
            source.adapter.observe_exact(project, key, &target.folder).ok_or(ActionRefusal::StaleTarget)?;
        let capabilities = source.adapter.capabilities(key);
        let accepted = match action {
            PendingAction::Focus(link) => {
                self.revalidate_link(&link, &observation, ports)?;
                ports.focus(&link)
            }
            PendingAction::Send(link, text) if capabilities.permits(SessionAction::Send, observation.state) => {
                self.revalidate_link(&link, &observation, ports)?;
                ports.send(&link, &text)
            }
            PendingAction::Resume(seal) if capabilities.permits(SessionAction::Resume, observation.state) => {
                let request =
                    ports.prepare_resume(project, &row.summary, seal.as_ref()).ok_or(ActionRefusal::Unavailable)?;
                if request.cwd != target.folder {
                    return Err(ActionRefusal::StaleTarget);
                }
                ports.start(key, request)
            }
            PendingAction::ForgetConfirmed(seal) if capabilities.permits(SessionAction::Delete, observation.state) => {
                source.adapter.forget_selected(project, key, seal).map_err(ActionRefusal::Delete)?;
                let source = self.providers.get_mut(key.provider()).expect("selected provider is registered");
                // A listing captured before deletion could bring the retired row back.
                source.request = None;
                source.rows.remove(key);
                self.close_conversation(key);
                self.selected = None;
                true
            }
            _ => return Err(ActionRefusal::Unavailable),
        };
        accepted.then_some(()).ok_or(ActionRefusal::EffectRefused)
    }

    fn target(&self, key: &SessionKey) -> Option<(&Path, &Provider<'a>, &MixedRow)> {
        let source = self.providers.get(key.provider())?;
        Some((self.project.as_deref()?, source, source.rows.get(key)?))
    }

    fn retain_targets(&mut self, provider: &str) {
        let rows = &self.providers[provider].rows;
        let still_listed = |key: &SessionKey, folder: &Path| {
            key.provider() != provider || rows.get(key).is_some_and(|row| row.summary.folder == folder)
        };
        self.readers.retain(|key, reader| still_listed(key, &reader.folder));
        if self.selected.as_ref().is_some_and(|selection| !still_listed(&selection.key, &selection.folder)) {
            self.selected = None;
        }
    }

    fn current_link(
        &self,
        key: &SessionKey,
        observation: &SessionObservation,
        ports: &dyn ActionPorts,
    ) -> Option<TerminalLink> {
        if !matches!(observation.state, SessionState::Idle | SessionState::Working | SessionState::Waiting) {
            return None;
        }
        let link = ports.link(key)?;
        (&link.key == key && link.window == self.window && observation.pid == Some(link.pid)).then_some(link)
    }

    fn revalidate_link(
        &self,
        selected: &TerminalLink,
        observation: &SessionObservation,
        ports: &dyn ActionPorts,
    ) -> Result<(), ActionRefusal> {
        if self.current_link(&selected.key, observation, ports).as_ref() == Some(selected) {
            Ok(())
        } else {
            Err(ActionRefusal::StaleTarget)
        }
    }
}

impl Provider<'_> {
    fn clear(&mut self) {
        self.request = None;
        self.rows.clear();
        self.faults.clear();
    }
}
