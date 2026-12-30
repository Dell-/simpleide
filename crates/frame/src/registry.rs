//! The registry: the contributions of the started components, per point.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use component_set::{
    CannotRun, Catalogue, CatalogueError, Choices, Contribution, Dependent, Failures, Part, Resolution, RowState, State,
    goes_off_with, resolve, row_state,
};
use contract::points::{ItemKind, TerminalService};
use contract::{
    Component, Contributions, Keeps, LaunchFacts, Point, PointId, RuntimeFault, RuntimeProblem, Start, check_composition,
};
use gpui_kit::Global;
use workbench::Notice;
use workbench::places::{Places, RuntimeDirError};
use workbench::project_notices::{cannot_read_components, cannot_use_app_home};

use crate::choices::{self, NotHad};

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

    /// The facts of the program at `executable`, which may be named through a link.
    pub fn resolved(executable: Option<&Path>) -> Self {
        // A relative name would be looked up in the working folder.
        let program = executable.filter(|path| path.is_absolute()).and_then(crate::os::program_file);
        // The program's own file may lie in the folder of a version that an update of Homebrew's removes.
        Self::new(program.map(|program| update::lasting_path(&program)).as_deref())
    }

    /// Snapshot the process environment once at composition, before any registry starts.
    pub(crate) fn capture(executable: Option<&Path>) -> Self {
        let mut facts = Self::resolved(executable);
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

impl ExecutableLaunchFacts {
    /// `LaunchFacts::helper` with the helper's file named by `file_name`: every system's ending can be asked of any.
    pub fn helper_file(&self, name: &str, file_name: impl FnOnce(&str) -> String) -> PathBuf {
        // Reject separators and Windows prefixes on every platform.
        if name.contains(['/', '\\', ':', '\0']) || Path::new(name).file_name() != Some(OsStr::new(name)) {
            return PathBuf::new();
        }
        self.directory.as_deref().map_or_else(PathBuf::new, |directory| directory.join(file_name(name)))
    }
}

impl LaunchFacts for ExecutableLaunchFacts {
    fn helper(&self, name: &str) -> PathBuf {
        self.helper_file(name, update::program_file)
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
        RuntimeDirError::NotAFolder(folder) => (folder, RuntimeFault::NotAFolder),
        RuntimeDirError::NotOwned(folder) => (folder, RuntimeFault::AnotherUsers),
        RuntimeDirError::Io { path, source } => (path, RuntimeFault::Refused(source.to_string())),
    };
    RuntimeProblem::Unusable { folder, fault }
}

/// A part of the build as the page Components shows it, for a set of saved choices.
#[derive(Debug, PartialEq, Eq)]
pub struct PartRow {
    pub id: &'static str,
    pub name: &'static str,
    /// What runs in this launch against what a restart would run.
    pub state: RowState,
    pub differs: bool,
    /// The user's own choice, whatever the part's state.
    pub switched_on: bool,
    pub needs: Vec<&'static str>,
    pub needed_by: Vec<&'static str>,
    pub adds: Vec<Added>,
    /// It cannot run because this system does not have it.
    pub not_built: bool,
}

/// One thing a part declares that it adds.
#[derive(Debug, PartialEq, Eq)]
pub struct Added {
    pub what: &'static str,
    /// The name of the host that is off in this launch.
    pub idle_host: Option<&'static str>,
}

/// Prepared inputs owned by the application and shared by every window registry.
#[derive(Clone)]
pub struct Launch(Rc<Prepared>);

impl Global for Launch {}

struct Prepared {
    facts: Arc<dyn LaunchFacts>,
    components: Vec<Component>,
    catalogue: Catalogue,
    choices: Choices,
    failures: Failures,
    not_built: HashSet<&'static str>,
    /// Parts that cannot run and whose reason no notice says.
    unsaid: HashSet<&'static str>,
    resolution: Resolution,
    /// Why the user's components file was not read; said once.
    unreadable: Option<NotHad>,
    lacks_a_kind: bool,
    initial_window_opened: Cell<bool>,
}

impl Launch {
    pub fn prepare(
        components: &[Component],
        choices: &Choices,
        facts: Arc<dyn LaunchFacts>,
    ) -> Result<Self, RegistryError> {
        Self::build(components, choices, None, facts)
    }

    /// The launch as the user's components file has it.
    pub fn from_file(components: &[Component], facts: Arc<dyn LaunchFacts>) -> Result<Self, RegistryError> {
        let (choices, unreadable) = choices::for_launch(facts.as_ref());
        Self::build(components, &choices, unreadable, facts)
    }

    fn build(
        components: &[Component],
        choices: &Choices,
        unreadable: Option<NotHad>,
        facts: Arc<dyn LaunchFacts>,
    ) -> Result<Self, RegistryError> {
        check_composition(components).map_err(RegistryError::Composition)?;
        let catalogue = Catalogue::new(components.iter().map(part).collect());
        catalogue.check().map_err(RegistryError::Catalogue)?;

        let mut components = components.to_vec();
        components.sort_by_key(|component| component.id);
        let mut failures = Failures::new();
        let mut not_built = HashSet::new();
        let mut unsaid = HashSet::new();
        // A part that is off with a part it needs is not asked, so those come first.
        for id in catalogue.launch_order() {
            let Some(component) = components.iter().find(|component| component.id == id) else { continue };
            let state = resolve(&catalogue, choices, &failures).state(component.id).cloned();
            if matches!(state, Some(State::OffByUser | State::OffBecause(_))) {
                continue;
            }
            if let Some(check) = component.can_run
                && let Err(failure) = check(facts.as_ref())
            {
                if failure.not_on_this_system {
                    not_built.insert(component.id);
                }
                if !failure.said_at_start {
                    unsaid.insert(component.id);
                }
                failures.insert(component.id.into(), CannotRun { reason: failure.reason, fix: failure.fix });
            }
        }
        let resolution = resolve(&catalogue, choices, &failures);
        let sound = resolve(&catalogue, choices, &Failures::new());
        let lacks_a_kind = components.iter().any(|component| {
            gives(component, ItemKind::ID) && sound.is_on(component.id) && !resolution.is_on(component.id)
        });
        let initial_window_opened = Cell::new(false);
        let choices = choices.clone();
        Ok(Self(Rc::new(Prepared {
            facts,
            components,
            catalogue,
            choices,
            failures,
            not_built,
            unsaid,
            resolution,
            unreadable,
            lacks_a_kind,
            initial_window_opened,
        })))
    }

    /// The saved choices this launch was prepared with.
    pub(crate) fn choices(&self) -> &Choices {
        &self.0.choices
    }

    /// The `keeps` rows of this build, by its descriptors.
    pub(crate) fn own_keeps(&self) -> Vec<(String, u32)> {
        let parts = self.0.components.iter();
        parts.filter_map(|component| Some((component.id.to_string(), component.keeps?))).collect()
    }

    /// `keeps` in two: the rows that a launch with the `saved` choices goes by, and those of the parts of this build
    /// that it would not run.
    pub(crate) fn kept_by_next(&self, keeps: Vec<Keeps>, saved: &Choices) -> (Vec<Keeps>, Vec<Keeps>) {
        let next = resolve(&self.0.catalogue, saved, &self.0.failures);
        keeps.into_iter().partition(|kept| next.state(&kept.component).is_none_or(|state| *state == State::On))
    }

    /// The name of the part `id` of this build; the id itself for another one.
    pub(crate) fn name_of(&self, id: &'static str) -> &'static str {
        self.0.components.iter().find(|part| part.id == id).map_or(id, |part| part.name)
    }

    /// One row per part of the build, in id order.
    pub fn rows(&self, saved: &Choices) -> Vec<PartRow> {
        let Prepared { components, catalogue, failures, not_built, resolution: running, .. } = &*self.0;
        let next = resolve(catalogue, saved, failures);
        let name = |id: &'static str| self.name_of(id);
        components
            .iter()
            .filter_map(|component| {
                let id = component.id;
                let adds = component.contributes.iter().map(|contributes| {
                    let host = contributes.point.host;
                    let idle = matches!(running.contribution(id, host), Some(Contribution::Idle(_)));
                    Added { what: contributes.what, idle_host: idle.then(|| name(host)) }
                });
                Some(PartRow {
                    id,
                    name: component.name,
                    state: row_state(running, &next, id)?,
                    differs: running.is_on(id) != next.is_on(id),
                    switched_on: !saved.is_off(id),
                    needs: component.requires.iter().map(|need| name(need)).collect(),
                    needed_by: components.iter().filter(|part| part.requires.contains(&id)).map(|part| part.name).collect(),
                    adds: adds.collect(),
                    not_built: not_built.contains(id),
                })
            })
            .collect()
    }

    pub(crate) fn goes_off_with(&self, saved: &Choices, id: &str) -> Vec<Dependent> {
        goes_off_with(&self.0.catalogue, saved, &self.0.failures, id)
    }

    pub(crate) fn app_home(&self) -> Option<std::path::PathBuf> {
        self.0.facts.app_home().ok()
    }

    pub(crate) fn facts(&self) -> Arc<dyn LaunchFacts> {
        self.0.facts.clone()
    }

    /// Whether the folder that `app_home_or_why` lacks is there and refused.
    pub(crate) fn refused_folder(&self, why: &str) -> bool {
        choices::refused_folder(self.0.facts.as_ref(), why).is_some()
    }

    /// The same folder, or why there is none.
    pub(crate) fn app_home_or_why(&self) -> Result<PathBuf, String> {
        self.0.facts.app_home()
    }

    /// The user's HOME, under which a shown path starts with `~`.
    pub(crate) fn user_home(&self) -> Option<PathBuf> {
        self.0.facts.var("HOME").map(PathBuf::from)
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
        let terminals_not_built = self.0.components.iter().any(|component| self.says_no_terminals(component));
        let facts = self.0.facts.clone();
        let given = Contributions::new(start.into_contributions());
        Registry { started, given, facts, lacks_a_kind: self.0.lacks_a_kind, terminals_not_built }
    }

    pub(crate) fn initial_notices(&self) -> Vec<LaunchNotice> {
        if self.0.initial_window_opened.replace(true) {
            return Vec::new();
        }
        let home = self.user_home();
        let unreadable = self.0.unreadable.iter().map(|not_had| {
            LaunchNotice::Said(match not_had {
                NotHad::File(error) => cannot_read_components(&error.path, &error.reason, home.as_deref()),
                NotHad::Folder(error) => cannot_use_app_home(&error.path, &error.reason, home.as_deref()),
            })
        });
        let cannot_run = self
            .0
            .components
            .iter()
            .filter_map(|component| {
                let failure = self.0.failures.get(component.id)?;
                if self.says_no_terminals(component) {
                    return Some(LaunchNotice::NoTerminals);
                }
                // A system's lack of any other part, such as the terminals' host, is nothing the user can fix.
                let said = !self.0.not_built.contains(component.id) && !self.0.unsaid.contains(component.id);
                said.then(|| {
                    let notice = Notice::cannot_run_component(component.name, &failure.reason, &failure.fix);
                    LaunchNotice::Said(notice)
                })
            });
        unreadable.chain(cannot_run).collect()
    }

    fn says_no_terminals(&self, component: &Component) -> bool {
        self.0.not_built.contains(component.id) && gives(component, TerminalService::ID)
    }
}

pub(crate) enum LaunchNotice {
    Said(Notice),
    /// Said as at a request for a terminal, with its report.
    NoTerminals,
}

/// Built for process setup or a window; read-only afterwards.
pub struct Registry {
    started: Vec<&'static str>,
    /// Per point, its contributions in component-id order; the windows' `Ports` read the same storage.
    given: Contributions,
    facts: Arc<dyn LaunchFacts>,
    lacks_a_kind: bool,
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

    /// Whether a part that gives a kind of item is off by a failure in this launch, its own or of a part it needs.
    pub(crate) fn lacks_a_kind(&self) -> bool {
        self.lacks_a_kind
    }

    pub(crate) fn terminals_not_built(&self) -> bool {
        self.terminals_not_built
    }

    /// The contributions as the read-only value the window hands to every maker in `Ports`.
    pub fn contributions(&self) -> Contributions {
        self.given.clone()
    }
}

fn gives(component: &Component, point: PointId) -> bool {
    component.contributes.iter().any(|contributes| contributes.point == point)
}

/// The catalogue's view of a component's descriptor.
fn part(component: &Component) -> Part {
    let hosts: Vec<&str> = component.contributes.iter().map(|contributes| contributes.point.host).collect();
    Part::new(component.id, component.name)
        .requires(component.requires)
        .replaces(component.replaces.as_slice())
        .contributes_to(&hosts)
}
