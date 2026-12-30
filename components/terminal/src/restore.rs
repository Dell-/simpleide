//! The restore thread: it takes another window's host and attaches to its shells.

use std::future;
use std::panic;
use std::pin::pin;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

use contract::{ATTACH_GIVE_UP, LaunchFacts};
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender};
use futures::future::LocalBoxFuture;
use futures::{FutureExt as _, StreamExt as _};
use gpui_kit::BackgroundExecutor;
use terminal::{Gone, HostLink, LinkError, OPEN_LIMIT, Opener, Ticket};
use workbench::record;

use crate::quiet::{QuietTries, Turn};
use crate::start_failed::{Failure, NoHost};
use crate::view::{self, Started};
use crate::window_host::WindowHost;
use crate::window_state::TerminalWindow;

/// A try of an attach begins no sooner than this after the one before it began.
const TRIES_APART: Duration = Duration::from_millis(500);

/// The take of another window's host, as its state line names it.
pub(crate) struct Take {
    pub(crate) socket: String,
    pub(crate) host_pid: u32,
    /// The host's start time: the pid may be another process's by the time of the take.
    pub(crate) recorded_start: u64,
    pub(crate) until: Instant,
}

/// What the restore thread does, one after another in the order asked.
pub(crate) enum Restore {
    Take(Take),
    Attach {
        session: u32,
        shell_pid: u32,
    },
    /// Nothing: its answer says that all that was asked before it is done.
    Settled,
}

/// What one try of an attach came to.
pub(crate) enum Tried {
    Done(Result<Started, Failure>),
    /// It failed and the shell may still be attached; the try began at this time.
    Again(Instant),
}

/// Of `Attach` alone.
pub(crate) type Restored = Option<Tried>;

/// What the wait for another window's shell and its tab say to each other.
pub(crate) struct GivingUp {
    /// The wait has lasted too long: the tab is to say so. The shell is not ended for that.
    pub(crate) told: UnboundedSender<()>,
    /// The user pressed Try Again.
    pub(crate) again: UnboundedReceiver<()>,
}

enum Woke {
    Tried(Restored),
    Pressed(Option<()>),
    /// The time for the take's answer is over.
    TakeLate,
    /// The next try may begin; with a turn it is a quiet one.
    Due(Option<Turn>),
}

/// The answer to the attach that `ticket` asks for. A failed try is asked again, behind the attaches asked by then,
/// and there is never more than one asked for a session. A session is given up when a try of its own fails
/// `ATTACH_GIVE_UP` after its first one, and at `take_by` when the take has no answer; from then on it is tried again
/// in the window's quiet turns, until a press lets it wait anew.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn until_attached(
    window: Weak<TerminalWindow>,
    session: u32,
    shell_pid: u32,
    ticket: Ticket<Restored>,
    mut take_by: Option<Instant>,
    mut tab: GivingUp,
    quiet: Rc<QuietTries>,
    executor: BackgroundExecutor,
) -> Result<Started, Failure> {
    let ask_again = || {
        let window = window.upgrade().ok_or(Failure::NotStarted)?;
        Ok::<_, Failure>(Some(window.restore(Restore::Attach { session, shell_pid })))
    };
    let pause = |began: Instant| executor.timer(TRIES_APART.saturating_sub(began.elapsed()));
    let mut asked = Some(ticket);
    // The first try's begin, or the last press.
    let mut since = None;
    let mut began = Instant::now();
    let mut given_up = false;
    // Waited for while no try is asked.
    let mut due: Option<LocalBoxFuture<'static, Option<Turn>>> = None;
    // Held while a quiet try is asked.
    let mut turn = None;
    loop {
        let woke = {
            let mut tried = pin!(
                async {
                    match &mut asked {
                        Some(ticket) => ticket.await,
                        None => future::pending().await,
                    }
                }
                .fuse()
            );
            let mut late = pin!(
                async {
                    match take_by {
                        Some(at) => executor.timer(at.saturating_duration_since(Instant::now())).await,
                        None => future::pending().await,
                    }
                }
                .fuse()
            );
            let mut next = pin!(
                async {
                    match &mut due {
                        Some(due) => due.await,
                        None => future::pending().await,
                    }
                }
                .fuse()
            );
            // A press comes first: the tab waits again from the moment it was made.
            futures::select_biased! {
                pressed = tab.again.next() => Woke::Pressed(pressed),
                tried = tried => Woke::Tried(tried),
                () = late => Woke::TakeLate,
                turn = next => Woke::Due(turn),
            }
        };
        match woke {
            Woke::Tried(tried) => {
                asked = None;
                began = match tried {
                    Some(Tried::Done(answer)) => {
                        if answer.is_ok() {
                            quiet.succeeded();
                        }
                        return answer;
                    }
                    Some(Tried::Again(began)) => began,
                    None => return Err(Failure::NotStarted),
                };
                // The turn goes to the next session when it drops, after the pause is set.
                match turn.take() {
                    Some(_turn) => quiet.failed(&executor),
                    None => {
                        since.get_or_insert(began);
                    }
                }
                if !given_up && since.is_some_and(|since| since.elapsed() >= ATTACH_GIVE_UP) {
                    given_up = true;
                    // A closed tab has stopped listening and drops this wait.
                    let _ = tab.told.unbounded_send(());
                }
                let pause = pause(began);
                due = Some(if given_up {
                    let turn = quiet.clone().turn(executor.clone());
                    async move {
                        pause.await;
                        turn.await
                    }
                    .boxed_local()
                } else {
                    pause.map(|()| None).boxed_local()
                });
            }
            Woke::Pressed(Some(())) => {
                let now = Instant::now();
                (since, take_by, given_up) = (Some(now), Some(now + ATTACH_GIVE_UP), false);
                if asked.is_none() {
                    due = Some(pause(began).map(|()| None).boxed_local());
                }
            }
            Woke::Pressed(None) => return Err(Failure::NotStarted),
            Woke::TakeLate => {
                take_by = None;
                if window.upgrade().is_some_and(|window| window.listed().is_none()) {
                    given_up = true;
                    let _ = tab.told.unbounded_send(());
                }
            }
            Woke::Due(quietly) => {
                (due, turn) = (None, quietly);
                asked = ask_again()?;
            }
        }
    }
}

/// The thread that takes another window's host and attaches to its shells. A panic is a failure of that request, else
/// the starts and the tabs would wait for it.
pub(crate) fn restorer(launch: Arc<dyn LaunchFacts>, window_host: Arc<WindowHost>) -> Opener<Restore, Restored> {
    let restore = move |request: Restore, open: &dyn Fn() -> bool| match request {
        Restore::Take(take) => {
            let taken = panic::catch_unwind(panic::AssertUnwindSafe(|| take_over(&*launch, &window_host, take, open)));
            if taken.is_err() {
                log::warn!("terminal host: the take of the shells failed");
            }
            window_host.take_ended();
            None
        }
        Restore::Attach { session, shell_pid } => {
            let began = Instant::now();
            let attached = panic::catch_unwind(panic::AssertUnwindSafe(|| attach(&window_host, session, shell_pid)));
            // The shell lives on in the host: its tab must still lead to it.
            Some(attached.unwrap_or(Tried::Again(began)))
        }
        Restore::Settled => None,
    };
    Opener::new(restore, |restored: Restored| -> Gone {
        match restored {
            Some(Tried::Done(Ok(started))) => started.end(),
            _ => Box::new(|| true),
        }
    })
}

fn take_over(launch: &dyn LaunchFacts, window_host: &WindowHost, take: Take, open: &dyn Fn() -> bool) {
    let runtime = match launch.runtime() {
        Ok(runtime) => runtime,
        Err(problem) => return log::warn!("terminal host: {}", NoHost::Runtime(problem)),
    };
    if !record::same_process(take.host_pid, take.recorded_start) {
        window_host.host_gone();
        return log::warn!("terminal host: the process that held the shells is gone");
    }
    let goes_on = || open() && !window_host.is_handing_over();
    match HostLink::adopt(&runtime, &take.socket, take.host_pid, take.until, &goes_on) {
        Ok((link, listed)) => {
            window_host.taken_over(link, listed.iter().map(|session| (session.id, session.shell_pid)).collect());
        }
        Err(error) => {
            if error == LinkError::Gone {
                window_host.host_gone();
            }
            log::warn!("terminal host: the shells were not taken: {error}");
        }
    }
}

/// The try has `OPEN_LIMIT` from its turn. A failure leaves the shell running.
fn attach(window_host: &WindowHost, session: u32, shell_pid: u32) -> Tried {
    // An id may be another shell's by now.
    if window_host.listed().is_some_and(|listed| !listed.contains(&(session, shell_pid))) {
        return Tried::Done(Err(Failure::NotKept));
    }
    let Some(link) = window_host.adopted() else { return Tried::Done(Err(window_host.without_link())) };
    let began = Instant::now();
    let error = match view::attach(&link, session, began + OPEN_LIMIT) {
        Ok(started) => {
            let (bytes, cut) = started.replayed();
            log::info!("terminal host: terminal {session} attached, {bytes} bytes replayed, log cut: {cut}");
            window_host.no_longer_waits(session);
            return Tried::Done(Ok(started));
        }
        Err(error) => error,
    };
    log::warn!("terminal host: a terminal was not attached: {error}");
    // A connection refused or cut off may be the host's end or this session's alone.
    if link.ends_now() {
        return Tried::Done(Err(Failure::HostGone));
    }
    if link.has_exited(session) {
        window_host.no_longer_waits(session);
        return Tried::Done(Err(Failure::NotKept));
    }
    if link.is_taken() {
        return Tried::Done(Err(Failure::Taken));
    }
    if link.is_lost() {
        return Tried::Done(Err(Failure::NotStarted));
    }
    Tried::Again(began)
}
