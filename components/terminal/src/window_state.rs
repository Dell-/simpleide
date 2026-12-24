//! What Terminal keeps for one window, in the window's `WindowParts`: the names of its terminals and every shell that
//! may still run.

use std::cell::{Cell, OnceCell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};
use std::{io, panic};

use contract::{
    ItemEnded, ItemKey, OpenFile, Ports, PostNotice, TerminalFacts, TerminalScope, TerminalTarget, WINDOW_VARIABLE,
    WindowParts,
};
use gpui_kit::{App, Entity};
use terminal::{Gone, Opener, StartError, TerminalNames};
use terminal_points::{ShellVariables, Variables};

use crate::start_failed::{Failure, StartFailed};
use crate::tab::{Answer, TerminalTab};
use crate::view::{self, Files, Started, TerminalView};

/// The window close waits this long for the shells to go before it kills them.
const CLOSE_WAIT: Duration = Duration::from_millis(1500);

/// One start of a shell, as the settings were at the press.
struct Request {
    shell: String,
    folder: PathBuf,
    env: Vec<(String, String)>,
}

#[derive(Default)]
pub(crate) struct TerminalWindow {
    /// Made at the first request.
    opener: OnceCell<Opener<Request, Result<Started, Failure>>>,
    names: RefCell<TerminalNames>,
    /// Every shell started and not yet gone: a closed terminal's shell may run until the kill after 2 s, so the window
    /// close still waits for it.
    shells: RefCell<Vec<Entity<TerminalView>>>,
    /// The open terminals, in the order they were opened.
    rows: RefCell<Vec<Row>>,
    last_row: Cell<u64>,
    scope: TerminalScope,
    pub(crate) failed: StartFailed,
    /// What other parts give its shells.
    variables: OnceCell<Vec<Variables>>,
}

/// An open terminal, for the parts that use the window's terminals.
struct Row {
    id: u64,
    name: String,
    folder: PathBuf,
    tab: Entity<TerminalTab>,
    ended: ItemEnded,
    opened_by: Option<String>,
    open_file: OpenFile,
    /// A program asked for it and it has had no shell since.
    left_by_program: bool,
    /// Issued when somebody asks: the scope keeps a thread from its first target on.
    target: OnceCell<TerminalTarget>,
}

impl TerminalWindow {
    /// The smallest free name for a terminal running the window's shell that is not in `kept`.
    pub(crate) fn take_name(&self, kept: &[String], cx: &App) -> String {
        self.names.borrow_mut().take_besides(&shell(cx), kept)
    }

    /// `label` as the own name of a terminal that comes back; false when it is a name the user gave or an open terminal
    /// has it.
    pub(crate) fn claim_own_name(&self, label: &str, cx: &App) -> bool {
        TerminalNames::is_own(label, &shell(cx)) && self.names.borrow_mut().claim(label)
    }

    pub(crate) fn release_name(&self, name: &str) {
        self.names.borrow_mut().release(name);
    }

    /// Before the window's first shell.
    pub(crate) fn hear(&self, parts: &WindowParts, ports: &Ports) {
        self.variables
            .get_or_init(|| ports.contributions.of::<ShellVariables>().iter().map(|make| make(parts)).collect());
    }

    /// Asks for a new shell in `folder`; a file clicked in it goes to `open_file`.
    pub(crate) fn ask(&self, folder: &Path, open_file: OpenFile, cx: &App) -> (Answer, Files) {
        let given = self.variables.get().into_iter().flatten().flat_map(|given| given());
        let env = given.map(|(name, value)| (name.to_string(), value)).chain(extra_env(cx)).collect();
        let request = Request { shell: shell(cx), folder: folder.into(), env };
        let answer = self.opener.get_or_init(|| opener(cx)).ask(request);
        (answer, Files { open: open_file, folder: folder.into() })
    }

    /// The window close waits for this shell from now on.
    pub(crate) fn started(&self, id: u64, view: &Entity<TerminalView>, cx: &App) {
        let mut shells = self.shells.borrow_mut();
        shells.retain(|view| !view.read(cx).is_gone());
        shells.push(view.clone());
        if let Some(row) = self.rows.borrow_mut().iter_mut().find(|row| row.id == id) {
            row.left_by_program = false;
        }
    }

    pub(crate) fn enlist(
        &self,
        name: &str,
        folder: &Path,
        tab: &Entity<TerminalTab>,
        ended: &ItemEnded,
        opened_by: Option<String>,
        open_file: OpenFile,
    ) -> u64 {
        let id = self.last_row.get() + 1;
        self.last_row.set(id);
        self.rows.borrow_mut().push(Row {
            id,
            name: name.into(),
            folder: folder.into(),
            tab: tab.clone(),
            ended: ended.clone(),
            left_by_program: opened_by.is_some(),
            opened_by,
            open_file,
            target: OnceCell::new(),
        });
        id
    }

    /// The terminal's shell is replaced or did not start: who held the old target holds nothing.
    fn retire(&self, id: u64) {
        let mut rows = self.rows.borrow_mut();
        let Some(row) = rows.iter_mut().find(|row| row.id == id) else { return };
        if let Some(old) = row.target.take() {
            self.scope.retire(&old);
        }
    }

    /// The terminal has no shell: it is told, and Try Again starts every tab that lacks one for the same reason.
    pub(crate) fn failed_to_start(self: &Rc<Self>, id: u64, failure: &Failure, notices: &PostNotice, cx: &mut App) {
        self.retire(id);
        let window = Rc::downgrade(self);
        let try_again = move |title: &str, cx: &mut App| {
            let Some(window) = window.upgrade() else { return };
            for row in window.failed.tabs_of(title) {
                window.start_again(row, None, cx);
            }
        };
        self.failed.tell(id, failure, try_again, notices, cx);
    }

    /// The user starts the shell again, in `folder` or where it was last asked for. The press itself ends an agent's
    /// right to the tab, before anything is held for the new shell, which is the user's.
    pub(crate) fn start_again(&self, id: u64, folder: Option<&Path>, cx: &mut App) {
        self.failed.forget(id, cx);
        self.retire(id);
        let row = self.rows.borrow_mut().iter_mut().find(|row| row.id == id).map(|row| {
            if let Some(folder) = folder {
                row.folder = folder.into();
            }
            row.opened_by = None;
            (row.folder.clone(), row.open_file.clone(), row.tab.clone())
        });
        let Some((folder, open_file, tab)) = row else { return };
        let (answer, files) = self.ask(&folder, open_file, cx);
        tab.update(cx, |tab, cx| tab.restart(answer, files, cx));
    }

    /// The program that opened the terminal, unless the user has started it again.
    pub(crate) fn opened_by(&self, id: u64) -> Option<String> {
        self.rows.borrow().iter().find(|row| row.id == id).and_then(|row| row.opened_by.clone())
    }

    /// The tabs without a shell that a program's openings left.
    pub(crate) fn not_started_for_programs(&self, cx: &App) -> usize {
        self.rows.borrow().iter().filter(|row| row.left_by_program && row.tab.read(cx).has_no_shell()).count()
    }

    pub(crate) fn rename(&self, id: u64, name: &str) {
        if let Some(row) = self.rows.borrow_mut().iter_mut().find(|row| row.id == id) {
            row.name = name.into();
        }
    }

    pub(crate) fn strike(&self, id: u64, cx: &mut App) {
        self.failed.forget(id, cx);
        let mut rows = self.rows.borrow_mut();
        let Some(at) = rows.iter().position(|row| row.id == id) else { return };
        if let Some(old) = rows.remove(at).target.get() {
            self.scope.retire(old);
        }
    }

    /// The terminals that have or wait for a shell.
    pub(crate) fn facts(&self, cx: &App) -> Vec<TerminalFacts> {
        let fact = |row: &Row| TerminalFacts {
            target: self.target(row),
            label: row.name.clone(),
            folder: row.folder.clone(),
            shell_pid: row.tab.read(cx).shell_pid(cx),
            // Not known here: the session does not give it yet.
            observation: None,
            opened_by: row.opened_by.clone(),
            user_has_it: row.tab.read(cx).user_has_it(),
        };
        self.rows.borrow().iter().filter(|row| !row.tab.read(cx).has_no_shell()).map(fact).collect()
    }

    fn target(&self, row: &Row) -> TerminalTarget {
        row.target.get_or_init(|| self.scope.issue(ItemKey(row.id))).clone()
    }

    pub(crate) fn target_of(&self, id: u64) -> Option<TerminalTarget> {
        self.rows.borrow().iter().find(|row| row.id == id).map(|row| self.target(row))
    }

    pub(crate) fn row_of(&self, target: &TerminalTarget) -> Option<u64> {
        self.rows.borrow().iter().find(|row| row.target.get() == Some(target)).map(|row| row.id)
    }

    /// The tab of a terminal that a program opened and the user has not started again.
    pub(crate) fn programs_tab(&self, id: u64) -> Option<Entity<TerminalTab>> {
        self.rows.borrow().iter().find(|row| row.id == id && row.opened_by.is_some()).map(|row| row.tab.clone())
    }

    /// The terminal's tab and how it is closed; none when it is gone.
    pub(crate) fn find(&self, target: &TerminalTarget) -> Option<(Entity<TerminalTab>, ItemEnded)> {
        let rows = self.rows.borrow();
        let row = rows.iter().find(|row| row.target.get() == Some(target))?;
        Some((row.tab.clone(), row.ended.clone()))
    }

    /// How many tabs wait for their shell.
    #[cfg(feature = "test-support")]
    pub(crate) fn starting(&self, cx: &App) -> usize {
        self.rows.borrow().iter().filter(|row| row.tab.read(cx).is_starting()).count()
    }

    /// The shells that still run.
    pub(crate) fn running(&self, cx: &App) -> Vec<Entity<TerminalView>> {
        self.shells.borrow().iter().filter(|view| !view.read(cx).is_gone()).cloned().collect()
    }

    /// Ends every shell at once, then lets the start under way finish and waits for all of them together, so the wait
    /// does not grow with their number and a stalled start does not take the running shells' time. It waits less
    /// than the frame's bound: what is left of the shells is killed at the 2 s of `Session::end`.
    pub(crate) fn end_all(&self, bound: Duration, cx: &App) {
        let views = self.running(cx);
        for view in &views {
            view.read(cx).end();
        }
        let deadline = Instant::now() + bound.min(CLOSE_WAIT);
        if let Some(opener) = self.opener.get() {
            opener.close(deadline);
        }
        for view in &views {
            view.read(cx).end_blocking(deadline.saturating_duration_since(Instant::now()));
        }
    }
}

/// The thread that starts the window's shells. A start that panics is a failed start, else the thread would die with
/// every later terminal waiting for it.
#[cfg_attr(not(feature = "test-support"), allow(unused_variables))]
fn opener(cx: &App) -> Opener<Request, Result<Started, Failure>> {
    #[cfg(feature = "test-support")]
    let before = cx.try_global::<crate::test_support::BeforeStart>().map(|hook| hook.0.clone());
    #[cfg(feature = "test-support")]
    let no_shells = cx.has_global::<crate::test_support::NoShells>();
    let start = move |request: Request| {
        let program = request.shell.clone();
        let started = panic::catch_unwind(panic::AssertUnwindSafe(|| {
            #[cfg(feature = "test-support")]
            if let Some(before) = &before {
                before(&request.folder);
            }
            // The pseudo terminal starts its shell in another folder when it cannot enter this one. The "." asks for
            // the right to enter the folder itself, not only its parents.
            if let Err(error) = request.folder.join(".").metadata() {
                return Err(match error.kind() {
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => Failure::FolderGone(request.folder),
                    kind => Failure::FolderClosed(request.folder, kind),
                });
            }
            #[cfg(feature = "test-support")]
            if no_shells {
                let kind = io::ErrorKind::Unsupported;
                return Err(Failure::Start(StartError::Shell { program: request.shell, kind }));
            }
            view::start(request.shell, request.folder, request.env).map_err(Failure::Start)
        }));
        started.unwrap_or(Err(Failure::Start(StartError::Shell { program, kind: io::ErrorKind::Other })))
    };
    Opener::new(start, |answer: Result<Started, Failure>| -> Gone {
        match answer {
            Ok(started) => started.end(),
            Err(_) => Box::new(|| true),
        }
    })
}

/// The terminal's program: the user's shell; a test names its own.
#[cfg_attr(not(feature = "test-support"), allow(unused_variables))]
fn shell(cx: &App) -> String {
    #[cfg(feature = "test-support")]
    if let Some(chosen) = cx.try_global::<crate::test_support::ChosenShell>() {
        return chosen.0.clone();
    }
    terminal::default_shell()
}

/// More variables for the shell: the window it runs in; a test gives its shells a temporary HOME too.
#[cfg_attr(not(feature = "test-support"), allow(unused_variables))]
fn extra_env(cx: &App) -> Vec<(String, String)> {
    let window = (WINDOW_VARIABLE.to_string(), std::process::id().to_string());
    #[cfg(feature = "test-support")]
    if let Some(chosen) = cx.try_global::<crate::test_support::ChosenEnv>() {
        return std::iter::once(window).chain(chosen.0.iter().cloned()).collect();
    }
    vec![window]
}
