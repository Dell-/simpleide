//! What Terminal keeps for one window, in the window's `WindowParts`: the names of its terminals and every shell that
//! may still run.

use std::cell::{Cell, OnceCell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use std::{io, panic};

use contract::{
    ItemEnded, ItemKey, LaunchFacts, OpenFile, Ports, PostNotice, TerminalFacts, TerminalScope, TerminalTarget,
    WINDOW_VARIABLE, WindowParts,
};
use futures::FutureExt as _;
use futures::channel::mpsc::unbounded;
use gpui_kit::{App, Entity, Task};
use terminal::{Gone, HostLink, Opener, StartError, TerminalNames, Ticket};
use terminal_points::{HostProgram, ShellHost, ShellVariables, Variables};

mod kept;
pub(crate) use kept::KeptName;
mod late;
mod waiting;

use crate::handover::{KeptSession, OtherWindow};
use crate::quiet::QuietTries;
use crate::restore::{GivingUp, Restore, Restored, Take, restorer, until_attached};
use crate::start_failed::{Failure, KeptNotice, StartFailed};
use crate::tab::{Asked, EndKept, Kept, Restores, TerminalTab};
use crate::view::{self, Files, Started, TerminalView};
use crate::window_host::{CommandOfHost, WindowHost};

/// The window close waits this long for the shells to go before it kills them.
const CLOSE_WAIT: Duration = Duration::from_millis(1500);
/// How often a closed shell of the host is asked whether it is gone: the host says nothing to a closed session.
const RELEASE_EVERY: Duration = Duration::from_millis(100);
/// A closed shell of a host that hangs is never reported gone: it is let go after this, well past the host's own kill.
pub(crate) const LET_GO_AFTER: Duration = Duration::from_secs(4);

/// One start of a shell, as the settings were at the press.
struct Request {
    shell: String,
    folder: PathBuf,
    env: Vec<(String, String)>,
    host_env: Vec<(String, String)>,
    pressed: Instant,
}

#[derive(Default)]
pub(crate) struct TerminalWindow {
    /// Made at the first request.
    opener: OnceCell<Opener<Request, Result<Started, Failure>>>,
    /// A thread of its own for what restores another window's shells: no start waits behind it in a queue.
    restorer: OnceCell<Opener<Restore, Restored>>,
    /// Another window's sessions that no tab has asked for, in the order of its line.
    kept: RefCell<Vec<KeptSession>>,
    /// Another folder was opened: none of its tabs asks for a session of `kept`.
    other_folder: Cell<bool>,
    folder: RefCell<Option<PathBuf>>,
    /// The window whose host was asked for, for as long as the folder it handed over is open.
    other: RefCell<Option<Rc<OtherWindow>>>,
    /// Shared with both threads.
    host: Arc<WindowHost>,
    names: RefCell<TerminalNames>,
    /// Every shell started and not yet gone: a closed terminal's shell may run until the kill after 2 s, so the window
    /// close still waits for it.
    shells: RefCell<Vec<Entity<TerminalView>>>,
    releasing: Cell<bool>,
    launch: OnceCell<Arc<dyn LaunchFacts>>,
    /// None without a part that runs a host: a shell is then the window's own child.
    host_program: OnceCell<Option<HostProgram>>,
    /// The open terminals, in the order they were opened.
    rows: RefCell<Vec<Row>>,
    last_row: Cell<u64>,
    scope: TerminalScope,
    pub(crate) failed: StartFailed,
    not_back: KeptNotice,
    in_old_window: KeptNotice,
    quiet: Rc<QuietTries>,
    /// Some while a tab waits for the old window.
    look: RefCell<Option<Task<()>>>,
    notices: OnceCell<PostNotice>,
    /// When a session whose take has no answer is given up.
    take_by: Cell<Option<Instant>>,
    /// What other parts give its shells.
    variables: OnceCell<Vec<Variables>>,
    /// The window's shells are being handed to another program: a tab says nothing of the one that was taken.
    silent: Rc<Cell<bool>>,
    /// The window that handed over had ended: no old window is named to the user.
    writer_gone: Rc<Cell<bool>>,
    pub(crate) late: late::LateTake,
}

/// A tab that waits for the old window, the session and the shell's pid it waits for, its folder and where a file
/// clicked in it goes.
pub(crate) type InOldWindow = (Entity<TerminalTab>, (u32, u32), PathBuf, OpenFile);

/// Whose a terminal is that the user gave to the agents, as they read it.
const THE_USER: &str = "the user";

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

    pub(crate) fn silent(&self) -> Rc<Cell<bool>> {
        self.silent.clone()
    }

    pub(crate) fn set_handing_over(&self, handing_over: bool) {
        self.host.set_handing_over(handing_over);
    }

    pub(crate) fn fall_silent(&self) {
        self.silent.set(true);
    }

    pub(crate) fn end_silence(&self, cx: &mut App) {
        self.silent.set(false);
        for (tab, _) in self.tabs_and_openers() {
            tab.update(cx, |tab, cx| tab.tell_taken(cx));
        }
    }

    pub(crate) fn release_name(&self, name: &str) {
        self.names.borrow_mut().release(name);
    }

    /// Before the window's first shell.
    pub(crate) fn hear(&self, parts: &WindowParts, ports: &Ports) {
        self.launch.get_or_init(|| ports.launch.clone());
        self.host_program.get_or_init(|| ports.contributions.of::<ShellHost>().first().copied());
        self.notices.get_or_init(|| ports.notices.clone());
        self.variables
            .get_or_init(|| ports.contributions.of::<ShellVariables>().iter().map(|make| make(parts)).collect());
    }

    pub(crate) fn has_host(&self) -> bool {
        self.host_component().is_some()
    }

    /// The part whose program runs this window's shells.
    pub(crate) fn host_component(&self) -> Option<&'static str> {
        self.host_program.get().copied().flatten().map(|program| program.component)
    }

    /// Asks for a new shell in `folder`; a file clicked in it goes to `open_file`.
    pub(crate) fn ask(&self, folder: &Path, open_file: OpenFile, cx: &App) -> Asked {
        let given = self.variables.get().into_iter().flatten().flat_map(|given| given());
        let env = given.map(|(name, value)| (name.to_string(), value)).chain(extra_env(cx)).collect();
        let request = Request {
            shell: shell(cx),
            folder: folder.into(),
            env,
            host_env: host_env(cx),
            pressed: Instant::now(),
        };
        let limit = Some(self.host.starts());
        let opener = self.opener.get_or_init(|| {
            let launch = self.launch.get().expect("the window hears its ports before its first shell");
            let program = self.host_program.get().expect("heard with the launch");
            let host_command = program.map(|program| program.command);
            opener(launch.clone(), host_command, self.host.clone(), cx)
        });
        let answer = opener.ask(request);
        let files = Files { open: open_file, folder: folder.into() };
        Asked { answer: answer.boxed_local(), limit, restores: None, files }
    }

    /// Asks for the other window's host, whose sessions `kept` the tabs may ask for from now on; the starts asked
    /// from now on wait for the answer.
    pub(crate) fn take_host(&self, take: Take, take_by: Instant, kept: Vec<KeptSession>) -> Ticket<Restored> {
        self.take_by.set(Some(take_by));
        self.kept.replace(kept);
        self.other_folder.set(false);
        self.host.take_asked(take.until);
        self.restore(Restore::Take(take))
    }

    pub(crate) fn hand_over_of(&self, other: OtherWindow) {
        self.other.replace(Some(Rc::new(other)));
    }

    pub(crate) fn other_window(&self) -> Option<Rc<OtherWindow>> {
        self.other.borrow().clone()
    }

    pub(crate) fn tabs_in_old_window(&self, cx: &App) -> Vec<InOldWindow> {
        let rows = self.rows.borrow();
        let waits = rows.iter().filter_map(|row| {
            let session = row.tab.read(cx).in_old_window()?;
            Some((row.tab.clone(), session, row.folder.clone(), row.open_file.clone()))
        });
        waits.collect()
    }

    pub(crate) fn restore(&self, request: Restore) -> Ticket<Restored> {
        let restorer = self.restorer.get_or_init(|| {
            let launch = self.launch.get().expect("the window hears its ports before it takes a host");
            restorer(launch.clone(), self.host.clone())
        });
        restorer.ask(request)
    }

    pub(crate) fn folder(&self) -> Option<PathBuf> {
        self.folder.borrow().clone()
    }

    pub(crate) fn listed(&self) -> Option<Vec<(u32, u32)>> {
        self.host.listed()
    }

    pub(crate) fn current_link(&self) -> Option<Arc<HostLink>> {
        self.host.current()
    }

    /// The taken link, while a listed session has no `Session` on it.
    pub(crate) fn adopted(&self) -> Option<Arc<HostLink>> {
        self.host.adopted()
    }

    pub(crate) fn has_had_no_terminal(&self) -> bool {
        self.last_row.get() == 0
    }

    /// Asks for the shell of `session`; no limit of the tab's own, as the take before it may last.
    pub(crate) fn ask_attach(
        self: &Rc<Self>,
        session: u32,
        shell_pid: u32,
        folder: &Path,
        open_file: OpenFile,
        cx: &App,
    ) -> Asked {
        let ticket = self.restore(Restore::Attach { session, shell_pid });
        let executor = cx.background_executor().clone();
        let (told, given_up) = unbounded();
        let (again, pressed) = unbounded();
        let tab = GivingUp { told, again: pressed };
        let take_by = self.take_by.get();
        let quiet = self.quiet.clone();
        let answer = until_attached(Rc::downgrade(self), session, shell_pid, ticket, take_by, tab, quiet, executor);
        let host = self.host.clone();
        let end: EndKept = Box::new(move || host.end_kept(session, shell_pid));
        let restores = Some(Restores { kept: Kept { session, shell_pid, end, again }, given_up });
        let files = Files { open: open_file, folder: folder.into() };
        Asked { answer: answer.boxed_local(), limit: None, restores, files }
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

    #[cfg(feature = "test-support")]
    pub(crate) fn looking(&self) -> bool {
        self.look.borrow().is_some()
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
    pub(crate) fn retire(&self, id: u64) {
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
        self.tell_not_back(cx);
        self.release_closed(cx);
    }

    /// The user keeps the terminal of an agent. Its target stays: an agent that knows it asks like for any of the user's.
    pub(crate) fn kept_by_user(&self, id: u64) {
        self.set_opened_by(id, None);
    }

    pub(crate) fn given_to_agents(&self, id: u64) {
        self.set_opened_by(id, Some(THE_USER.into()));
    }

    fn set_opened_by(&self, id: u64, by: Option<String>) {
        if let Some(row) = self.rows.borrow_mut().iter_mut().find(|row| row.id == id) {
            row.opened_by = by;
        }
    }

    /// The program that opened the terminal, or the user when they gave it to the agents; none for the user's own.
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

    pub(crate) fn tabs_and_openers(&self) -> Vec<(Entity<TerminalTab>, Option<String>)> {
        self.rows.borrow().iter().map(|row| (row.tab.clone(), row.opened_by.clone())).collect()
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

    /// The tab of a terminal of the agents: the user has neither kept it nor started it again.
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
        self.look.take();
        self.host.close_began(self.rows.borrow().iter().any(|row| row.tab.read(cx).waits_for().is_some()));
        // Else the last view's end drops a link before `EndAll` is on it.
        let links = self.host.links();
        let views = self.running(cx);
        for view in &views {
            view.read(cx).end();
        }
        let deadline = Instant::now() + bound.min(CLOSE_WAIT);
        if let Some(opener) = self.opener.get() {
            opener.close(deadline);
        }
        if let Some(restorer) = self.restorer.get() {
            restorer.close(deadline);
        }
        for view in &views {
            view.read(cx).end_blocking(deadline.saturating_duration_since(Instant::now()));
        }
        let handing_over = self.silent.get();
        self.host.end_hosts(deadline, |pid, cut| self.late.spares(pid, cut, handing_over));
        drop(links);
    }
}

/// The thread that starts the window's shells. A start that panics is a failed start, else the thread would die with
/// every later terminal waiting for it.
#[cfg_attr(not(feature = "test-support"), allow(unused_variables))]
fn opener(
    launch: Arc<dyn LaunchFacts>,
    host_command: Option<CommandOfHost>,
    window_host: Arc<WindowHost>,
    cx: &App,
) -> Opener<Request, Result<Started, Failure>> {
    #[cfg(feature = "test-support")]
    let before = cx.try_global::<crate::test_support::BeforeStart>().map(|hook| hook.0.clone());
    #[cfg(feature = "test-support")]
    let after = cx.try_global::<crate::test_support::AfterStart>().map(|hook| hook.0.clone());
    let start = move |request: Request, open: &dyn Fn() -> bool| {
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
            let for_request = |host_command| {
                window_host.for_request(&*launch, host_command, &request.host_env, request.pressed, open)
            };
            let host = host_command.map(for_request).transpose()?;
            let (link, deadline) = host.unzip();
            let started = view::start(request.shell, request.folder, request.env, link.clone(), deadline);
            if let (Err(error), Some((link, deadline))) = (&started, link.zip(deadline)) {
                let lost = window_host.open_failed(link, deadline, error);
                // A lost link's socket may be gone too, with no terminal left to close.
                if lost && matches!(error, StartError::Host { .. }) {
                    return Err(Failure::NotStarted);
                }
            }
            #[cfg(feature = "test-support")]
            if let Some(after) = &after {
                after();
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

/// The terminal's program: the user's shell; a test names its own.
#[cfg_attr(not(feature = "test-support"), allow(unused_variables))]
fn shell(cx: &App) -> String {
    #[cfg(feature = "test-support")]
    if let Some(chosen) = cx.try_global::<crate::test_support::ChosenShell>() {
        return chosen.0.clone();
    }
    terminal::default_shell()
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
