//! The window's host, as the thread that starts its shells and the tabs that wait for them know it.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use contract::LaunchFacts;
use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use futures::future::{Either, select};
use gpui_kit::BackgroundExecutor;
use terminal::{HostLink, OPEN_LIMIT, StartError, host};

use crate::start_failed::{Failure, NoHost};

/// An open gives up this long before the tab does, so that the log names why and the terminals behind it are answered
/// in time.
const ANSWER_LEAD: Duration = Duration::from_millis(100);

/// The UI thread locks it too: it is never held across a start of the host or an open.
#[derive(Default)]
pub(crate) struct WindowHost(Mutex<State>);

#[derive(Default)]
struct State {
    /// Weak: only the sessions keep the link, so the host exits with the window's last shell.
    link: Weak<HostLink>,
    /// The last failure of the link as a whole, and when it was known.
    failed: Option<(Instant, NoHost)>,
    /// When the last host was there.
    there: Option<Instant>,
    starting: bool,
    told: Vec<UnboundedSender<bool>>,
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
        HostStarts { starting: state.starting, told }
    }

    /// The link for a request's turn, and by when its shell is to be open. A start of the host has no limit of its own:
    /// it lasts while `open` says so.
    pub(crate) fn for_request(
        &self,
        launch: &dyn LaunchFacts,
        env: &[(String, String)],
        pressed: Instant,
        open: &dyn Fn() -> bool,
    ) -> Result<(Arc<HostLink>, Instant), Failure> {
        let (deadline, link) = {
            let state = self.state();
            // It answers every request that was asked before it was known; a later press tries again.
            if let Some((_, fault)) = state.failed.as_ref().filter(|(known, _)| pressed < *known) {
                return Err(Failure::NoHost(fault.clone()));
            }
            (deadline(pressed, state.there), state.link.upgrade())
        };
        if Instant::now() >= deadline {
            return Err(Failure::NotStarted);
        }
        if let Some(link) = link.filter(|link| !link.is_lost() && !link.is_taken()) {
            return Ok((link, deadline));
        }
        self.tell(true);
        let _starting = BeingStarted(self);
        let helper = launch.helper(host::HELPER_NAME);
        let runtime = launch.runtime().map_err(|problem| self.fail(NoHost::Runtime(problem)))?;
        if !host::socket_fits(&runtime) {
            return Err(self.fail(NoHost::PathTooLong(runtime)));
        }
        match HostLink::start(&helper, &runtime, env, open) {
            Ok(link) => {
                let (link, there) = (Arc::new(link), Instant::now());
                let mut state = self.state();
                state.link = Arc::downgrade(&link);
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
        state.told.retain(|tell| tell.unbounded_send(starting).is_ok());
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn deadline(pressed: Instant, there: Option<Instant>) -> Instant {
    there.map_or(pressed, |there| pressed.max(there)) + OPEN_LIMIT - ANSWER_LEAD
}
