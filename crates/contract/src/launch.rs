//! Prepared facts and the contribution registry supplied at component start.

use std::any::Any;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

use crate::{Point, PointId};

/// What `Component::start` gets: it gives its contributions here. The registry hands one `Start` to every component, so
/// what is given is kept per point, in the order the components start.
pub struct Start {
    facts: Arc<dyn LaunchFacts>,
    given: Vec<(PointId, Box<dyn Any>)>,
}

impl Start {
    /// An empty start, for the registry.
    pub fn new() -> Self {
        Self::with_facts(Arc::new(UnavailableLaunchFacts))
    }

    /// A fresh registry for a prepared launch.
    pub fn with_facts(facts: Arc<dyn LaunchFacts>) -> Self {
        Self { facts, given: Vec::new() }
    }

    /// The facts supplied by this window's prepared launch.
    pub fn facts(&self) -> &dyn LaunchFacts {
        self.facts.as_ref()
    }

    /// Gives one contribution to the point `P`.
    pub fn contribute<P: Point>(&mut self, value: P::Contribution) {
        let list = match self.given.iter().position(|(id, _)| *id == P::ID) {
            Some(at) => &mut self.given[at].1,
            None => {
                self.given.push((P::ID, Box::new(Vec::<P::Contribution>::new())));
                &mut self.given.last_mut().expect("just pushed").1
            }
        };
        list.downcast_mut::<Vec<P::Contribution>>()
            .expect("a point's list holds its own contribution type")
            .push(value);
    }

    /// What was given: per point, a `Vec` of its contributions in the order given, for the registry.
    pub fn into_contributions(self) -> Vec<(PointId, Box<dyn Any>)> {
        self.given
    }
}

impl Default for Start {
    fn default() -> Self {
        Self::new()
    }
}

/// A failed launch prerequisite and what the user can do about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CannotRun {
    pub reason: String,
    pub fix: String,
    /// The part is not built for the system it runs on.
    pub not_on_this_system: bool,
    /// The launch says the reason in a notice; else only the page Components of Settings does. For what the user can
    /// repair: nobody is told at each start of a choice or of how their account is set up.
    pub said_at_start: bool,
}

/// Why this launch has no runtime folder to use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuntimeProblem {
    NoPlace,
    Unusable { folder: PathBuf, fault: RuntimeFault },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuntimeFault {
    NotAFolder,
    AnotherUsers,
    /// The system's text of the error and nothing else.
    Refused(String),
}

/// The prepared launch facts given to prerequisite checks and every window's component start. They hold the whole
/// environment, so they have no `Debug`.
pub trait LaunchFacts: Send + Sync {
    /// Locate a helper by its name, without the system's ending. An empty path means the path is unavailable.
    fn helper(&self, name: &str) -> PathBuf;
    /// Read an OS string from the captured environment.
    fn var(&self, _name: &str) -> Option<OsString> {
        None
    }
    /// The whole captured environment, secrets too: not to be logged or kept. None by default.
    fn vars(&self) -> Vec<(OsString, OsString)> {
        Vec::new()
    }
    /// The prepared, absolute application home or the reason it is unavailable.
    fn app_home(&self) -> Result<PathBuf, String> {
        Err("app home unavailable".into())
    }
    /// The user's runtime folder, made ready at each call.
    fn runtime(&self) -> Result<PathBuf, RuntimeProblem> {
        Err(RuntimeProblem::NoPlace)
    }
}

struct UnavailableLaunchFacts;

impl LaunchFacts for UnavailableLaunchFacts {
    fn helper(&self, _name: &str) -> PathBuf {
        PathBuf::new()
    }
}

/// A component's optional prerequisite query.
pub type LaunchCheck = fn(&dyn LaunchFacts) -> Result<(), CannotRun>;
