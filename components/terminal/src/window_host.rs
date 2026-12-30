//! The window's host, as the thread that starts its shells and the tabs that wait for them know it.

use std::collections::HashSet;
use std::io;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use contract::LaunchFacts;
use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use futures::future::{Either, select};
use gpui_kit::BackgroundExecutor;
use terminal::{HostLink, LinkWatch, OPEN_LIMIT, StartError, host};
use terminal_points::{HostCommand, HostStart};
use workbench::record;

use crate::start_failed::{Failure, NoHost};

/// An open gives up this long before the tab does, so that the log names why and the terminals behind it are answered
/// in time.
const ANSWER_LEAD: Duration = Duration::from_millis(100);
/// How often a start that waits for the take asks whether the window still takes starts.
const ASK_OPEN_EVERY: Duration = Duration::from_millis(50);
/// What a host that reads is given to close its connection, though the close's time is used up.
const HOST_LETS_GO: Duration = Duration::from_millis(200);

pub(crate) type CommandOfHost = fn(HostStart<'_>) -> io::Result<HostCommand>;

/// The UI thread locks `state` too: it is never held across a start of the host or an open.
#[derive(Default)]
pub(crate) struct WindowHost {
    state: Mutex<State>,
    answered: Condvar,
}

#[derive(Default)]
struct State {
    /// Weak: the sessions keep the link, so the host exits with the window's last shell.
    link: Weak<HostLink>,
    adopted: Option<Adopted>,
    take: Option<PendingTake>,
    /// The other window's host has ended, and the shells it held with it.
    gone: bool,
    /// The id and the shell's pid of each session the other window's host had when it was taken over; none without
    /// a take that succeeded.
    listed: Option<Vec<(u32, u32)>>,
    taken_late: bool,
    /// The sessions, as `listed` names them, whose tabs were closed while no take had answered.
    unwanted: Vec<(u32, u32)>,
    /// When the starts stopped waiting for a take.
    waited: Option<Instant>,
    /// The last failure of the link as a whole, and when it was known.
    failed: Option<(Instant, NoHost)>,
    /// When the last host was there.
    there: Option<Instant>,
    starting: bool,
    handing_over: bool,
    /// Once the window closes: whether a tab waited for a take then, so that the close asked about that host.
    closed: Option<bool>,
    told: Vec<UnboundedSender<bool>>,
    /// Every link the window has had: a host that hangs may have lost its link, with its last session, long ago.
    made: Vec<Made>,
}

struct Made {
    link: Weak<HostLink>,
    watch: LinkWatch,
    /// The host's pid and start time, read while it answered; none where the system does not tell.
    host: Option<(u32, u64)>,
}

impl Made {
    fn new(link: &Arc<HostLink>) -> Made {
        let pid = link.host_pid();
        let host = record::process_start(pid).ok().map(|start| (pid, start));
        Made { link: Arc::downgrade(link), watch: link.watch(), host }
    }
}

/// The link taken from another window, held while a session the host listed has no `Session` that would keep it.
struct Adopted {
    link: Arc<HostLink>,
    without_session: HashSet<u32>,
}

/// A take of another window's host that has no answer yet.
#[derive(Clone, Copy)]
struct PendingTake {
    asked: Instant,
    until: Instant,
}

impl State {
    /// Whether the tabs' own limits rest.
    fn resting(&self) -> bool {
        self.starting || self.take.is_some()
    }

    fn tell(&mut self) {
        let resting = self.resting();
        self.told.retain(|tell| tell.unbounded_send(resting).is_ok());
    }
}

/// Says so until it is dropped, so that no failed or panicked start leaves tabs waiting.
struct BeingStarted<'a>(&'a WindowHost);

impl Drop for BeingStarted<'_> {
    fn drop(&mut self) {
        self.0.tell(false);
    }
}

/// What one tab hears of the starts of the window's host.
pub(crate) struct HostStarts {
    starting: bool,
    told: UnboundedReceiver<bool>,
}

impl HostStarts {
    /// Returns once `OPEN_LIMIT` has passed with no host being started.
    pub(crate) async fn limit_passed(mut self, executor: &BackgroundExecutor) {
        loop {
            if self.starting {
                let Some(starting) = self.told.next().await else { return };
                self.starting = starting;
                continue;
            }
            match select(self.told.next(), executor.timer(OPEN_LIMIT)).await {
                Either::Left((Some(starting), _)) => self.starting = starting,
                Either::Left((None, limit)) => return limit.await,
                Either::Right(_) => return,
            }
        }
    }
}

impl WindowHost {
    /// To be taken before the request that the tab waits for is made.
    pub(crate) fn starts(&self) -> HostStarts {
        let (tell, told) = unbounded();
        let mut state = self.state();
        state.told.retain(|tell| !tell.is_closed());
        state.told.push(tell);
        HostStarts { starting: state.resting(), told }
    }

    /// Starts asked from now on wait for the take, until `until` at the latest.
    pub(crate) fn take_asked(&self, until: Instant) {
        let mut state = self.state();
        state.take = Some(PendingTake { asked: Instant::now(), until });
        // What an earlier take found, which may have been of another host.
        (state.gone, state.listed, state.taken_late) = (false, None, false);
        // Of an earlier take, which moved nothing: those sessions get their tabs again.
        state.unwanted.clear();
        state.tell();
    }

    /// A hand-over is open from `save` to `over`: no `Take` is written meanwhile.
    pub(crate) fn set_handing_over(&self, handing_over: bool) {
        self.state().handing_over = handing_over;
    }

    pub(crate) fn is_handing_over(&self) -> bool {
        self.state().handing_over
    }

    /// Before the close ends anything: a take answered from now on leaves no link behind.
    pub(crate) fn close_began(&self, tab_waits: bool) {
        self.state().closed = Some(tab_waits);
    }

    pub(crate) fn host_gone(&self) {
        self.state().gone = true;
    }

    /// Why a session of the other window has no link to be attached on.
    pub(crate) fn without_link(&self) -> Failure {
        let state = self.state();
        match (state.gone, state.listed.is_some()) {
            (true, _) => Failure::HostGone,
            (false, false) => Failure::InOldWindow,
            (false, true) => Failure::NotStarted,
        }
    }

    /// The taken link is the window's link.
    pub(crate) fn taken_over(&self, link: Arc<HostLink>, listed: Vec<(u32, u32)>) {
        let made = Made::new(&link);
        let mut state = self.state();
        if let Some(tab_waited) = state.closed {
            let unwanted = std::mem::take(&mut state.unwanted);
            drop(state);
            if tab_waited {
                link.end_all();
            } else {
                // The other shells stay: the close asked about none of them.
                unwanted.iter().filter(|one| listed.contains(one)).for_each(|&(session, _)| link.end(session));
            }
            return;
        }
        state.made.push(made);
        state.link = Arc::downgrade(&link);
        // A take that is no longer pending is one whose time was over.
        state.taken_late = state.take.is_none_or(|take| take.until < Instant::now());
        state.there = Some(Instant::now());
        let without_session = listed.iter().map(|&(session, _)| session).collect();
        state.listed = Some(listed);
        state.adopted = Some(Adopted { link, without_session });
        let unwanted = std::mem::take(&mut state.unwanted);
        drop(state);
        for (session, shell_pid) in unwanted {
            self.end_kept(session, shell_pid);
        }
    }

    /// Ends another window's shell whose tab was closed before the attach: at once, or when the take has answered.
    pub(crate) fn end_kept(&self, session: u32, shell_pid: u32) {
        let mut state = self.state();
        let Some(listed) = &state.listed else {
            state.unwanted.push((session, shell_pid));
            return;
        };
        // An id may be another shell's by now.
        if !listed.contains(&(session, shell_pid)) {
            return;
        }
        let Some(link) = state.adopted.as_ref().map(|adopted| adopted.link.clone()) else { return };
        // The write may wait for the host.
        drop(state);
        link.end(session);
        self.no_longer_waits(session);
    }

    pub(crate) fn listed(&self) -> Option<Vec<(u32, u32)>> {
        self.state().listed.clone()
    }

    pub(crate) fn is_taken_late(&self) -> bool {
        self.state().taken_late
    }

    /// The link that the window's next shell starts on.
    pub(crate) fn current(&self) -> Option<Arc<HostLink>> {
        self.state().link.upgrade()
    }

    /// The link whose sessions wait to be attached; none without a take that succeeded.
    pub(crate) fn adopted(&self) -> Option<Arc<HostLink>> {
        self.state().adopted.as_ref().map(|adopted| adopted.link.clone())
    }

    /// The session needs the taken link no longer: it has its `Session`, or it has none to come.
    pub(crate) fn no_longer_waits(&self, session: u32) {
        let mut state = self.state();
        let Some(adopted) = &mut state.adopted else { return };
        adopted.without_session.remove(&session);
        if adopted.without_session.is_empty() {
            state.adopted = None;
        }
    }

    /// The links that are still there. Held over a close, so that none is dropped before its host was told.
    pub(crate) fn links(&self) -> Vec<Arc<HostLink>> {
        self.state().made.iter().filter_map(|made| made.link.upgrade()).collect()
    }

    /// The deliberate end of the window's hosts: every shell is told to end, and a host that has not let go by
    /// `deadline` is ended, unless `spared` says so of its pid and of whether its link is cut.
    pub(crate) fn end_hosts(&self, deadline: Instant, spared: impl Fn(u32, bool) -> bool) {
        // Also those made since the close began.
        let links = self.links();
        links.iter().for_each(|link| link.end_all());
        let made = std::mem::take(&mut self.state().made);
        let deadline = deadline.max(Instant::now() + HOST_LETS_GO);
        for one in made {
            if !one.watch.host_hangs(deadline) {
                continue;
            }
            let Some((pid, start)) = one.host else { continue };
            if spared(pid, one.watch.is_cut()) {
                continue;
            }
            match record::end_process(pid, start) {
                // A dropped link's host has mostly gone by itself.
                Ok(record::Ended::Gone) => {}
                Ok(_) => log::warn!("terminal host: the host did not end its shells and is ended"),
                Err(error) => log::warn!("terminal host: the host was not ended: {error}"),
            }
        }
    }

    /// The starts wait no longer: the take was answered, or its time is over.
    pub(crate) fn take_ended(&self) {
        self.end_take(&mut self.state());
    }

    fn end_take(&self, state: &mut State) {
        if state.take.take().is_some() {
            state.waited = Some(Instant::now());
            state.tell();
            self.answered.notify_all();
        }
    }

    /// The state once a start asked at `pressed` has no take to wait for; none when the window takes no more starts.
    /// A start asked before the take does not wait: it has a host of its own.
    fn after_take(&self, pressed: Instant, open: &dyn Fn() -> bool) -> Option<MutexGuard<'_, State>> {
        let mut state = self.state();
        while let Some(take) = state.take.filter(|take| pressed >= take.asked) {
            if !open() {
                return None;
            }
            let left = take.until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                self.end_take(&mut state);
                break;
            }
            let waited = self.answered.wait_timeout(state, left.min(ASK_OPEN_EVERY));
            state = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
        Some(state)
    }

    /// The link for a request's turn, and by when its shell is to be open. A start of the host has no limit of its own:
    /// it lasts while `open` says so.
    pub(crate) fn for_request(
        &self,
        launch: &dyn LaunchFacts,
        host_command: CommandOfHost,
        env: &[(String, String)],
        pressed: Instant,
        open: &dyn Fn() -> bool,
    ) -> Result<(Arc<HostLink>, Instant), Failure> {
        let (deadline, link) = {
            let Some(state) = self.after_take(pressed, open) else { return Err(Failure::NotStarted) };
            // It answers every request that was asked before it was known; a later press tries again.
            if let Some((_, fault)) = state.failed.as_ref().filter(|(known, _)| pressed < *known) {
                return Err(Failure::NoHost(fault.clone()));
            }
            (deadline(pressed, state.there.max(state.waited)), state.link.upgrade())
        };
        if Instant::now() >= deadline {
            return Err(Failure::NotStarted);
        }
        if let Some(link) = link.filter(|link| !link.is_lost() && !link.is_taken()) {
            return Ok((link, deadline));
        }
        self.tell(true);
        let _starting = BeingStarted(self);
        let runtime = launch.runtime().map_err(|problem| self.fail(NoHost::Runtime(problem)))?;
        if !host::socket_fits(&runtime) {
            return Err(self.fail(NoHost::PathTooLong(runtime)));
        }
        let spawn = || {
            let command = host_command(HostStart { launch, runtime: &runtime, env })?;
            host::spawn(&command.program, &runtime, &command.env)
        };
        match HostLink::start(&runtime, spawn, open) {
            Ok(link) => {
                let (link, there) = (Arc::new(link), Instant::now());
                let made = Made::new(&link);
                let mut state = self.state();
                state.made.push(made);
                // A start that was under way at the take keeps its host to itself.
                if !state.link.upgrade().is_some_and(|taken| !taken.is_lost() && !taken.is_taken()) {
                    state.link = Arc::downgrade(&link);
                }
                state.there = Some(there);
                Ok((link, self::deadline(pressed, Some(there))))
            }
            Err(error) => Err(self.fail(NoHost::Link { runtime, error })),
        }
    }

    /// A failed open may be the host's failure as a whole. A host that let the time pass and has no other shell goes
    /// with that open: the terminals that waited behind it have too little time left for another one.
    /// Returns whether the link is lost.
    pub(crate) fn open_failed(&self, link: Arc<HostLink>, deadline: Instant, error: &StartError) -> bool {
        let lost = link.is_lost();
        drop(link);
        let fault = if lost {
            Some(NoHost::Lost)
        } else if Instant::now() >= deadline && self.state().link.strong_count() == 0 {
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

    fn fail(&self, fault: NoHost) -> Failure {
        log::warn!("terminal host: {fault}");
        self.remember(fault.clone());
        Failure::NoHost(fault)
    }

    fn remember(&self, fault: NoHost) {
        self.state().failed = Some((Instant::now(), fault));
    }

    fn tell(&self, starting: bool) {
        let mut state = self.state();
        state.starting = starting;
        state.tell();
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn deadline(pressed: Instant, there: Option<Instant>) -> Instant {
    there.map_or(pressed, |there| pressed.max(there)) + OPEN_LIMIT - ANSWER_LEAD
}
