//! Window-scoped terminal routing and dispatch permission.

use std::ffi::OsString;
use std::path::PathBuf;
use std::rc::Rc;

mod dispatch;
pub use dispatch::{
    BoundDispatch, DispatchAttempt, DispatchId, DispatchIssuer, DispatchOutcome, DispatchPermit, DispatchReceipt,
    TerminalScope, TerminalTarget, dispatch_pair,
};

use crate::points::BusyProbe;
use crate::{App, Placement, Ports, WindowParts};

/// A variable of every shell: the process of the window it runs in, so that a program started there finds that window.
pub const WINDOW_VARIABLE: &str = "SIMPLE_IDE_WINDOW";

/// Copies the text of a terminal, off the UI thread.
pub type TerminalReader = Box<dyn FnOnce() -> String + Send>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalFacts {
    pub target: TerminalTarget,
    pub label: String,
    pub folder: PathBuf,
    pub shell_pid: Option<u32>,
    pub observation: Option<TerminalObservation>,
    /// The program that asked for it, such as an agent, as it calls itself, or the user when they gave the
    /// terminal to the agents; none for the user's own, also one they kept or started again.
    pub opened_by: Option<String>,
    /// The user has taken it from the agents for now.
    pub user_has_it: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProcessIdentity {
    pub pid: u32,
    pub start: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerminalObservation {
    pub shell: ProcessIdentity,
    pub foreground: ProcessIdentity,
    pub generation: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalInput {
    Typed(String),
    Program { executable: PathBuf, args: Vec<OsString>, env: Vec<(OsString, OsString)> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalError {
    Unavailable,
    Gone,
    /// The user has taken it, and sees that it is asked for as long as this is asked again within a second.
    Busy,
    /// The user has given it back since: told once, for what they may have left on the line. The next input is typed.
    GivenBack,
    Refused(String),
}

pub type OpenedTerminal = (TerminalTarget, DispatchReceipt);

/// How a terminal is opened: in `folder`, asked for by the program `by`, its tab behind the one on screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalOpening {
    pub folder: PathBuf,
    pub input: TerminalInput,
    pub by: Option<String>,
}

pub type OpenTerminal = fn(
    TerminalOpening,
    DispatchPermit,
    &WindowParts,
    Ports,
    Placement,
    &mut App,
) -> Result<OpenedTerminal, TerminalError>;

#[derive(Clone, Copy)]
pub struct TerminalRoutes {
    /// The kind whose panels take an opened terminal.
    pub kind: &'static str,
    pub list: fn(&WindowParts, &App) -> Result<Vec<TerminalFacts>, TerminalError>,
    pub show: fn(&TerminalTarget, &WindowParts, &mut App) -> Result<(), TerminalError>,
    /// No text only asks whether the terminal takes input: `Busy` is shown to the user, `GivenBack` is told by it once.
    pub paste: fn(&TerminalTarget, &str, &WindowParts, &mut App) -> Result<(), TerminalError>,
    pub enter: fn(&TerminalTarget, &WindowParts, &mut App) -> Result<(), TerminalError>,
    pub open: OpenTerminal,
    /// The last lines, at most so many, without the empty ones under them.
    pub read: fn(&TerminalTarget, usize, &WindowParts, &App) -> Result<TerminalReader, TerminalError>,
    pub running: fn(&TerminalTarget, &WindowParts, &App) -> Result<BusyProbe, TerminalError>,
    /// Closes the tab and ends its programs, without a question. `Busy` for a terminal opened by a program while the
    /// user has it, as `paste` and `enter` are.
    pub close: fn(&TerminalTarget, &WindowParts, &mut App) -> Result<(), TerminalError>,
}

pub trait TerminalsHost {
    fn list(&self, cx: &App) -> Result<Vec<TerminalFacts>, TerminalError>;
    fn by_use(&self, cx: &App) -> Result<Vec<TerminalTarget>, TerminalError>;
    fn show(&self, target: &TerminalTarget, cx: &mut App) -> Result<(), TerminalError>;
    fn paste(&self, target: &TerminalTarget, text: &str, cx: &mut App) -> Result<(), TerminalError>;
    fn enter(&self, target: &TerminalTarget, cx: &mut App) -> Result<(), TerminalError>;
    fn open(
        &self,
        opening: TerminalOpening,
        permit: DispatchPermit,
        cx: &mut App,
    ) -> Result<OpenedTerminal, TerminalError>;
    fn read(&self, target: &TerminalTarget, lines: usize, cx: &App) -> Result<TerminalReader, TerminalError>;
    fn running(&self, target: &TerminalTarget, cx: &App) -> Result<BusyProbe, TerminalError>;
    fn close(&self, target: &TerminalTarget, cx: &mut App) -> Result<(), TerminalError>;
}

#[derive(Clone, Default)]
pub struct Terminals(Option<Rc<dyn TerminalsHost>>);

impl Terminals {
    pub fn new(host: Rc<dyn TerminalsHost>) -> Self {
        Self(Some(host))
    }

    pub fn list(&self, cx: &App) -> Result<Vec<TerminalFacts>, TerminalError> {
        self.0.as_ref().ok_or(TerminalError::Unavailable)?.list(cx)
    }

    /// The terminals in the order in which the user most likely means one: those on screen first, and among them, as
    /// among the others, the one that had the focus last, then by their places in the window.
    pub fn by_use(&self, cx: &App) -> Result<Vec<TerminalTarget>, TerminalError> {
        self.0.as_ref().ok_or(TerminalError::Unavailable)?.by_use(cx)
    }

    /// Brings its tab to the screen; the focus stays.
    pub fn show(&self, target: &TerminalTarget, cx: &mut App) -> Result<(), TerminalError> {
        self.0.as_ref().ok_or(TerminalError::Unavailable)?.show(target, cx)
    }

    pub fn paste(&self, target: &TerminalTarget, text: &str, cx: &mut App) -> Result<(), TerminalError> {
        self.0.as_ref().ok_or(TerminalError::Unavailable)?.paste(target, text, cx)
    }

    pub fn enter(&self, target: &TerminalTarget, cx: &mut App) -> Result<(), TerminalError> {
        self.0.as_ref().ok_or(TerminalError::Unavailable)?.enter(target, cx)
    }

    pub fn open(
        &self,
        opening: TerminalOpening,
        permit: DispatchPermit,
        cx: &mut App,
    ) -> Result<OpenedTerminal, TerminalError> {
        self.0.as_ref().ok_or(TerminalError::Unavailable)?.open(opening, permit, cx)
    }

    pub fn read(&self, target: &TerminalTarget, lines: usize, cx: &App) -> Result<TerminalReader, TerminalError> {
        self.0.as_ref().ok_or(TerminalError::Unavailable)?.read(target, lines, cx)
    }

    pub fn running(&self, target: &TerminalTarget, cx: &App) -> Result<BusyProbe, TerminalError> {
        self.0.as_ref().ok_or(TerminalError::Unavailable)?.running(target, cx)
    }

    pub fn close(&self, target: &TerminalTarget, cx: &mut App) -> Result<(), TerminalError> {
        self.0.as_ref().ok_or(TerminalError::Unavailable)?.close(target, cx)
    }
}
