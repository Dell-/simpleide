//! What Terminal keeps for one window, in the window's `WindowParts`: the names of its terminals and every shell that
//! may still run.

use std::cell::{Cell, OnceCell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};
use std::{io, panic};

use contract::{
    ItemEnded, ItemKey, LaunchFacts, OpenFile, Ports, PostNotice, TerminalFacts, TerminalScope, TerminalTarget,
    WINDOW_VARIABLE, WindowParts,
};
use gpui_kit::{App, Entity};
use terminal::{Gone, HostLink, OPEN_LIMIT, Opener, ShellPath, StartError, TerminalNames, host};
use terminal_points::{ShellVariables, Variables};

use crate::start_failed::{Failure, NoHost, StartFailed};
use crate::tab::{Asked, TerminalTab};
use crate::view::{self, Files, Started, TerminalView};

/// The window close waits this long for the shells to go before it kills them.
const CLOSE_WAIT: Duration = Duration::from_millis(1500);
/// How often a closed shell of the host is asked whether it is gone: the host says nothing to a closed session.
const RELEASE_EVERY: Duration = Duration::from_millis(100);
/// A closed shell of a host that hangs is never reported gone: it is let go after this, well past the host's own kill.
pub(crate) const LET_GO_AFTER: Duration = Duration::from_secs(4);
/// The link gives up this long before the tab does, so that the reason it names arrives in time.
const ANSWER_LEAD: Duration = Duration::from_millis(100);

/// One start of a shell, as the settings were at the press.
struct Request {
    shell: String,
    folder: PathBuf,
    env: Vec<(String, String)>,
    shells: ShellPath,
    host_env: Vec<(String, String)>,
    pressed: Instant,
}

#[derive(Default)]
pub(crate) struct TerminalWindow {
    /// Made at the first request.
    opener: OnceCell<Opener<Request, Result<Started, Failure>>>,
    names: RefCell<TerminalNames>,
    /// Every shell started and not yet gone: a closed terminal's shell may run until the kill after 2 s, so the window
    /// close still waits for it.
    shells: RefCell<Vec<Entity<TerminalView>>>,
    releasing: Cell<bool>,
    launch: OnceCell<Arc<dyn LaunchFacts>>,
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
        self.launch.get_or_init(|| ports.launch.clone());
        self.variables
            .get_or_init(|| ports.contributions.of::<ShellVariables>().iter().map(|make| make(parts)).collect());
    }

    /// Asks for a new shell in `folder`; a file clicked in it goes to `open_file`.
    pub(crate) fn ask(&self, folder: &Path, open_file: OpenFile, cx: &App) -> Asked {
        let given = self.variables.get().into_iter().flatten().flat_map(|given| given());
        let env = given.map(|(name, value)| (name.to_string(), value)).chain(extra_env(cx)).collect();
        let request = Request {
            shell: shell(cx),
            folder: folder.into(),
            env,
            shells: shell_path(cx),
            host_env: host_env(cx),
            pressed: Instant::now(),
        };
        let limit = (request.shells == ShellPath::Host).then_some(OPEN_LIMIT);
        let opener = self.opener.get_or_init(|| {
            let launch = self.launch.get().expect("the window hears its ports before its first shell");
            opener(launch.clone(), cx)
        });
        let answer = opener.ask(request);
        Asked { answer, limit, files: Files { open: open_file, folder: folder.into() } }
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

    /// The terminal's shell went with its host or was taken over: the session is dropped, and the link with the last.
    pub(crate) fn let_go(&self, id: u64, view: &Entity<TerminalView>) {
        self.retire(id);
        self.shells.borrow_mut().retain(|of| of != view);
    }

    /// Lets go of the closed shells once they are gone: the link to the host goes with the last of its sessions, and
    /// the host with the link.
    pub(crate) fn release_closed(self: &Rc<Self>, cx: &mut App) {
        if !self.awaits_release(cx) || self.releasing.replace(true) {
            return;
        }
        let window = Rc::downgrade(self);
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(RELEASE_EVERY).await;
                let Some(window) = window.upgrade() else { return };
                let waiting = cx.update(|cx| {
                    let now = cx.background_executor().now();
                    window.shells.borrow_mut().retain(|view| {
                        let view = view.read(cx);
                        !view.is_gone() && !(view.awaits_release() && view.time_since_first_look(now) >= LET_GO_AFTER)
                    });
                    window.awaits_release(cx)
                });
                if !waiting {
                    window.releasing.set(false);
                    return;
                }
            }
        })
        .detach();
    }

    fn awaits_release(&self, cx: &App) -> bool {
        self.shells.borrow().iter().any(|view| view.read(cx).awaits_release())
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn releasing(&self) -> bool {
        self.releasing.get()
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

    /// The terminal's shell is replaced, gone or did not start: who held the old target holds nothing.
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
    pub(crate) fn start_again(self: &Rc<Self>, id: u64, folder: Option<&Path>, cx: &mut App) {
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
        let asked = self.ask(&folder, open_file, cx);
        tab.update(cx, |tab, cx| tab.restart(asked, cx));
        self.release_closed(cx);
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
fn opener(launch: Arc<dyn LaunchFacts>, cx: &App) -> Opener<Request, Result<Started, Failure>> {
    #[cfg(feature = "test-support")]
    let before = cx.try_global::<crate::test_support::BeforeStart>().map(|hook| hook.0.clone());
    let window_host = Mutex::new(WindowHost::default());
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
            let host = match request.shells {
                ShellPath::Host => {
                    let mut host = window_host.lock().unwrap_or_else(PoisonError::into_inner);
                    Some(host.for_request(&*launch, &request.host_env, request.pressed)?)
                }
                ShellPath::Direct => None,
                // Terminal is off on such a system.
                ShellPath::None => return Err(Failure::NotStarted),
            };
            let (link, deadline) = host.unzip();
            let started = view::start(request.shell, request.folder, request.env, link.clone(), deadline);
            if let (Err(error), Some((link, deadline))) = (&started, link.zip(deadline)) {
                let mut host = window_host.lock().unwrap_or_else(PoisonError::into_inner);
                let lost = host.open_failed(link, deadline, error);
                // A lost link's socket may be gone too, with no terminal left to close.
                if lost && matches!(error, StartError::Host { .. }) {
                    return Err(Failure::NotStarted);
                }
            }
            started.map_err(Failure::Start)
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

/// The window's host, as the thread that starts its shells knows it.
#[derive(Default)]
struct WindowHost {
    /// Weak: only the sessions keep the link, so the host exits with the window's last shell.
    link: Weak<HostLink>,
    /// The last failure of the link as a whole, and when it was known.
    failed: Option<(Instant, NoHost)>,
}

impl WindowHost {
    /// The link for a request's turn, and by when its shell is to be open.
    fn for_request(
        &mut self,
        launch: &dyn LaunchFacts,
        env: &[(String, String)],
        pressed: Instant,
    ) -> Result<(Arc<HostLink>, Instant), Failure> {
        // It answers every request that was asked before it was known; a later press tries again.
        if let Some((_, fault)) = self.failed.as_ref().filter(|(known, _)| pressed < *known) {
            return Err(Failure::NoHost(fault.clone()));
        }
        let deadline = pressed + OPEN_LIMIT - ANSWER_LEAD;
        if Instant::now() >= deadline {
            return Err(Failure::NotStarted);
        }
        if let Some(link) = self.link.upgrade().filter(|link| !link.is_lost() && !link.is_taken()) {
            return Ok((link, deadline));
        }
        let helper = launch.helper(host::HELPER_NAME);
        let runtime = launch.runtime().map_err(|problem| self.fail(NoHost::Runtime(problem)))?;
        if !host::socket_fits(&runtime) {
            return Err(self.fail(NoHost::PathTooLong(runtime)));
        }
        match HostLink::start(&helper, &runtime, env, deadline) {
            Ok(link) => {
                let link = Arc::new(link);
                self.link = Arc::downgrade(&link);
                Ok((link, deadline))
            }
            Err(error) => Err(self.fail(NoHost::Link { runtime, error })),
        }
    }

    /// A failed open may be the host's failure as a whole. A host that let the time pass and has no other shell goes with
    /// that open: the terminals that waited behind it have too little time left for another one.
    /// Returns whether the link is lost.
    fn open_failed(&mut self, link: Arc<HostLink>, deadline: Instant, error: &StartError) -> bool {
        let lost = link.is_lost();
        drop(link);
        let fault = if lost {
            Some(NoHost::Lost)
        } else if Instant::now() >= deadline && self.link.strong_count() == 0 {
            Some(NoHost::Unanswered)
        } else {
            None
        };
        // The notice does not tell these kinds apart.
        let kind = match error {
            StartError::Host { kind } => Some(format!(" ({kind:?})")),
            _ => None,
        };
        match fault {
            Some(fault) => {
                log::warn!("terminal host: {fault}{}", kind.unwrap_or_default());
                self.remember(fault);
            }
            None => {
                if let Some(kind) = kind {
                    log::warn!("terminal host: a terminal did not open{kind}");
                }
            }
        }
        lost
    }

    fn fail(&mut self, fault: NoHost) -> Failure {
        log::warn!("terminal host: {fault}");
        self.remember(fault.clone());
        Failure::NoHost(fault)
    }

    fn remember(&mut self, fault: NoHost) {
        self.failed = Some((Instant::now(), fault));
    }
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

/// How this system starts a shell; a test answers for another one.
#[cfg_attr(not(feature = "test-support"), allow(unused_variables))]
fn shell_path(cx: &App) -> ShellPath {
    #[cfg(feature = "test-support")]
    if let Some(chosen) = cx.try_global::<crate::test_support::ChosenShellPath>() {
        return chosen.0;
    }
    terminal::shell_path()
}

/// More variables for the host: a test starts its host in the shells' temporary HOME.
#[cfg_attr(not(feature = "test-support"), allow(unused_variables))]
fn host_env(cx: &App) -> Vec<(String, String)> {
    #[cfg(feature = "test-support")]
    if let Some(chosen) = cx.try_global::<crate::test_support::ChosenEnv>() {
        return chosen.0.clone();
    }
    Vec::new()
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
