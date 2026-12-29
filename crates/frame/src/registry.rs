//! The registry: the contributions of the started components, per point.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use component_set::{CannotRun, Catalogue, CatalogueError, Choices, Failures, Part, Resolution, State, resolve};
use contract::points::TerminalService;
use contract::{
    Component, Contributions, LaunchFacts, Point, RuntimeFault, RuntimeProblem, Start, check_composition,
};
use gpui_kit::Global;
use workbench::Notice;
use workbench::places::{Places, RuntimeDirError};

/// Why a start was refused.
#[derive(Debug, PartialEq, Eq)]
pub enum RegistryError {
    /// The list failed the composition check.
    Composition(contract::Fault),
    /// The descriptors failed the catalogue checks (a cycle, a replaced id no component has).
    Catalogue(CatalogueError),
}

/// The frame's launch facts from its captured executable.
pub struct ExecutableLaunchFacts {
    directory: Option<PathBuf>,
    vars: HashMap<OsString, OsString>,
    app_home: Result<PathBuf, String>,
}

impl ExecutableLaunchFacts {
    pub fn new(executable: Option<&Path>) -> Self {
        let directory = executable
            .filter(|path| path.is_absolute() && path.file_name().is_some())
            .and_then(Path::parent)
            .map(Path::to_path_buf);
        Self { directory, vars: HashMap::new(), app_home: Err("app home unavailable".into()) }
    }

    /// Snapshot the process environment once at composition, before any registry starts.
    pub(crate) fn capture(executable: Option<&Path>) -> Self {
        let mut facts = Self::new(executable);
        facts.vars = std::env::vars_os().collect();
        facts.app_home = Places::prepare_app_home(&|name| facts.var(name)).inspect_err(|error| log::warn!("{error}"));
        facts
    }

    /// Test launch facts: the helpers in `directory` (none unless it is absolute) and exactly these variables.
    #[cfg(feature = "test-support")]
    pub fn injected(directory: &Path, variables: &[(&str, &OsStr)]) -> Self {
        let directory = directory.is_absolute().then(|| directory.to_path_buf());
        let vars = variables.iter().map(|(name, value)| (name.into(), value.into())).collect();
        Self { directory, vars, ..Self::new(None) }
    }

    /// The same facts with the app's own folder in `home`; without it a window keeps nothing between launches.
    #[cfg(feature = "test-support")]
    pub fn at_home(self, home: &Path) -> Self {
        let app_home = Places::prepare_app_home(&|_| Some(home.into()));
        Self { app_home, ..self }
    }
}

impl LaunchFacts for ExecutableLaunchFacts {
    fn helper(&self, name: &str) -> PathBuf {
        // Reject separators and Windows prefixes on every platform.
        if name.contains(['/', '\\', ':', '\0']) || Path::new(name).file_name() != Some(OsStr::new(name)) {
            return PathBuf::new();
        }
        self.directory.as_deref().map_or_else(PathBuf::new, |directory| directory.join(name))
    }

    fn var(&self, name: &str) -> Option<OsString> {
        self.vars.get(OsStr::new(name)).cloned()
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.vars.iter().map(|(name, value)| (name.clone(), value.clone())).collect()
    }

    fn app_home(&self) -> Result<PathBuf, String> {
        self.app_home.clone()
    }

    fn runtime(&self) -> Result<PathBuf, RuntimeProblem> {
        let places = Places::from_env(&|name| self.var(name)).ok_or(RuntimeProblem::NoPlace)?;
        places.prepare_runtime().map(Path::to_path_buf).map_err(runtime_problem)
    }
}

fn runtime_problem(error: RuntimeDirError) -> RuntimeProblem {
    let (folder, fault) = match error {
        RuntimeDirError::NotBuilt => return RuntimeProblem::NoPlace,
        RuntimeDirError::NotAFolder(folder) => (folder, RuntimeFault::NotAFolder),
        RuntimeDirError::NotOwned(folder) => (folder, RuntimeFault::AnotherUsers),
        RuntimeDirError::Io { path, source } => (path, RuntimeFault::Refused(source.to_string())),
    };
    RuntimeProblem::Unusable { folder, fault }
}

/// Prepared inputs owned by the application and shared by every window registry.
#[derive(Clone)]
pub struct Launch(Rc<Prepared>);

impl Global for Launch {}

struct Prepared {
    facts: Arc<dyn LaunchFacts>,
    components: Vec<Component>,
    failures: Failures,
    not_built: HashSet<&'static str>,
    resolution: Resolution,
    initial_window_opened: Cell<bool>,
}

impl Launch {
    pub fn prepare(
        components: &[Component],
        choices: &Choices,
        facts: Arc<dyn LaunchFacts>,
    ) -> Result<Self, RegistryError> {
        check_composition(components).map_err(RegistryError::Composition)?;
        let catalogue = Catalogue::new(components.iter().map(part).collect());
        catalogue.check().map_err(RegistryError::Catalogue)?;

        let mut components = components.to_vec();
        components.sort_by_key(|component| component.id);
        let mut failures = Failures::new();
        let mut not_built = HashSet::new();
        for component in &components {
            if choices.is_off(component.id) {
                continue;
            }
            if let Some(check) = component.can_run
                && let Err(failure) = check(facts.as_ref())
            {
                if failure.not_on_this_system {
                    not_built.insert(component.id);
                }
                failures.insert(component.id.into(), CannotRun { reason: failure.reason, fix: failure.fix });
            }
        }
        let resolution = resolve(&catalogue, choices, &failures);
        Ok(Self(Rc::new(Prepared { facts, components, failures, not_built, resolution, initial_window_opened: Cell::new(false) })))
    }

    pub(crate) fn app_home(&self) -> Option<std::path::PathBuf> {
        self.0.facts.app_home().ok()
    }

    pub(crate) fn start(&self) -> Registry {
        let mut start = Start::with_facts(self.0.facts.clone());
        let mut started = Vec::new();
        for component in &self.0.components {
            if self.0.resolution.is_on(component.id) {
                (component.start)(&mut start);
                started.push(component.id);
            }
        }
        let lacks_a_part = self.0.resolution.states().iter().any(|(_, state)| matches!(state, State::CannotRun(_)));
        let terminals_not_built = self.0.components.iter().any(|component| self.says_no_terminals(component));
        let facts = self.0.facts.clone();
        let given = Contributions::new(start.into_contributions());
        Registry { started, given, facts, lacks_a_part, terminals_not_built }
    }

    pub(crate) fn initial_notices(&self) -> Vec<LaunchNotice> {
        if self.0.initial_window_opened.replace(true) {
            return Vec::new();
        }
        self.0
            .components
            .iter()
            .filter_map(|component| {
                let failure = self.0.failures.get(component.id)?;
                Some(if self.says_no_terminals(component) {
                    LaunchNotice::NoTerminals
                } else {
                    let notice = Notice::cannot_run_component(component.name, &failure.reason, &failure.fix);
                    LaunchNotice::CannotRun(notice)
                })
            })
            .collect()
    }

    fn says_no_terminals(&self, component: &Component) -> bool {
        self.0.not_built.contains(component.id)
            && component.contributes.iter().any(|contributes| contributes.point == TerminalService::ID)
    }
}

pub(crate) enum LaunchNotice {
    CannotRun(Notice),
    /// Said as at a request for a terminal, with its report.
    NoTerminals,
}

/// Built for process setup or a window; read-only afterwards.
pub struct Registry {
    started: Vec<&'static str>,
    /// Per point, its contributions in component-id order; the windows' `Ports` read the same storage.
    given: Contributions,
    facts: Arc<dyn LaunchFacts>,
    lacks_a_part: bool,
    terminals_not_built: bool,
}

impl Registry {
    /// Standalone registry for tests that do not need a shared launch or installed helpers.
    pub fn start(components: &[Component], choices: &Choices) -> Result<Self, RegistryError> {
        Launch::prepare(components, choices, Arc::new(ExecutableLaunchFacts::new(None))).map(|launch| launch.start())
    }

    /// The ids of the started components, in the order they started.
    pub fn started(&self) -> &[&'static str] {
        &self.started
    }

    /// The contributions given to `P`, in component-id order.
    pub fn of<P: Point>(&self) -> &[P::Contribution] {
        self.given.of::<P>()
    }

    /// What the launch captured: a window takes every place of the user from here.
    pub(crate) fn facts(&self) -> &dyn LaunchFacts {
        self.facts.as_ref()
    }

    /// The same facts, for a holder that outlives the registry.
    pub(crate) fn shared_facts(&self) -> Arc<dyn LaunchFacts> {
        self.facts.clone()
    }

    /// Whether a part of this build answered "cannot run" in this launch.
    pub(crate) fn lacks_a_part(&self) -> bool {
        self.lacks_a_part
    }

    pub(crate) fn terminals_not_built(&self) -> bool {
        self.terminals_not_built
    }

    /// The contributions as the read-only value the window hands to every maker in `Ports`.
    pub fn contributions(&self) -> Contributions {
        self.given.clone()
    }
}

/// The catalogue's view of a component's descriptor.
fn part(component: &Component) -> Part {
    let hosts: Vec<&str> = component.contributes.iter().map(|contributes| contributes.point.host).collect();
    Part::new(component.id, component.name)
        .requires(component.requires)
        .replaces(component.replaces.as_slice())
        .contributes_to(&hosts)
}
