//! The window's opener: one start at a time in the order asked, and nothing left running that nobody waits for.

use std::cell::RefCell;
use std::collections::HashMap;
use std::future::Future;
use std::pin::pin;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

use terminal::{Gone, Opener, Ticket};

/// A hang guard only: every wait below is for a state.
const LIMIT: Duration = Duration::from_secs(5);

/// Says when the thread a start ran on has ended.
struct Exit(Sender<()>);

impl Drop for Exit {
    fn drop(&mut self) {
        let _ = self.0.send(());
    }
}

thread_local! {
    static EXIT: RefCell<Option<Exit>> = const { RefCell::new(None) };
}

struct Request {
    number: u32,
    /// Speaks when the opener lets go of a request.
    dropped: Option<Sender<()>>,
}

impl Drop for Request {
    fn drop(&mut self) {
        if let Some(dropped) = &self.dropped {
            let _ = dropped.send(());
        }
    }
}

fn request(number: u32) -> Request {
    Request { number, dropped: None }
}

/// Says which product's probe the opener let go of, and with it what the probe owned.
struct LetGo(u32, Sender<u32>);

impl Drop for LetGo {
    fn drop(&mut self) {
        let _ = self.1.send(self.0);
    }
}

/// An opener whose starts wait until the test lets them go.
struct Rig {
    opener: Opener<Request, u32>,
    /// One message lets one start return.
    release: Sender<()>,
    begun: Receiver<u32>,
    log: Arc<Mutex<Vec<String>>>,
    ended: Receiver<u32>,
    /// For an ended product, how often its probe still says that it is not gone.
    lingering: Arc<Mutex<HashMap<u32, u32>>>,
    exited: Receiver<()>,
    let_go: Receiver<u32>,
}

fn rig() -> Rig {
    let (release, gate) = channel::<()>();
    let (begun_tx, begun) = channel();
    let (ended_tx, ended) = channel();
    let (exited_tx, exited) = channel();
    let (let_go_tx, let_go) = channel();
    let log = Arc::new(Mutex::new(Vec::new()));
    let lingering = Arc::new(Mutex::new(HashMap::new()));
    let gate = Mutex::new(gate);
    let start_log = log.clone();
    let start = move |request: Request, _: &dyn Fn() -> bool| {
        let number = request.number;
        EXIT.with(|exit| {
            exit.borrow_mut().get_or_insert_with(|| Exit(exited_tx.clone()));
        });
        start_log.lock().unwrap().push(format!("begin {number}"));
        let _ = begun_tx.send(number);
        let _ = gate.lock().unwrap().recv_timeout(LIMIT);
        start_log.lock().unwrap().push(format!("return {number}"));
        number
    };
    let slow = lingering.clone();
    let end = move |product: u32| -> Gone {
        let _ = ended_tx.send(product);
        let slow = slow.clone();
        let owned = LetGo(product, let_go_tx.clone());
        Box::new(move || {
            let _owned = &owned;
            match slow.lock().unwrap().get_mut(&product) {
                Some(left) if *left > 0 => {
                    *left -= 1;
                    false
                }
                _ => true,
            }
        })
    };
    Rig { opener: Opener::new(start, end), release, begun, log, ended, lingering, exited, let_go }
}

impl Rig {
    fn begins(&self, number: u32) {
        assert_eq!(self.begun.recv_timeout(LIMIT), Ok(number), "the start of {number}");
    }

    fn release(&self) {
        self.release.send(()).unwrap();
    }

    fn ends(&self, number: u32) {
        assert_eq!(self.ended.recv_timeout(LIMIT), Ok(number), "the end of {number}");
    }
}

struct Unpark(Thread);

impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

fn answer<A>(ticket: Ticket<A>) -> A {
    let waker = Waker::from(Arc::new(Unpark(thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut ticket = pin!(ticket);
    let started = Instant::now();
    loop {
        if let Poll::Ready(answer) = ticket.as_mut().poll(&mut context) {
            return answer;
        }
        assert!(started.elapsed() < LIMIT, "no answer");
        thread::park_timeout(LIMIT);
    }
}

// Breaks (bug): a second start runs beside the first, or one asked later begins first.
#[test]
fn requests_start_one_at_a_time_in_the_order_asked() {
    let rig = rig();
    let tickets: Vec<_> = (1..=3).map(|number| rig.opener.ask(request(number))).collect();
    for number in 1..=3 {
        rig.begins(number);
        rig.release();
    }
    let answers: Vec<_> = tickets.into_iter().map(answer).collect();
    assert_eq!(answers, [1, 2, 3]);
    assert_eq!(*rig.log.lock().unwrap(), ["begin 1", "return 1", "begin 2", "return 2", "begin 3", "return 3"]);
}

// Breaks (bug): a shell starts for a tab that was closed, or runs with no tab.
#[test]
fn a_cancelled_request_is_not_started_or_its_product_is_ended() {
    let rig = rig();
    let under_way = rig.opener.ask(request(1));
    let not_begun = rig.opener.ask(request(2));
    let wanted = rig.opener.ask(request(3));
    rig.begins(1);
    drop(not_begun);
    drop(under_way);
    rig.release();
    rig.ends(1);
    rig.begins(3);
    rig.release();
    assert_eq!(answer(wanted), 3);
    assert!(rig.ended.try_recv().is_err(), "what was handed back is the caller's");
}

// Breaks (bug): a tab closed between its shell's start and its taking the answer leaves the shell running.
#[test]
fn an_answer_nobody_took_is_ended_when_its_ticket_is_dropped() {
    let rig = rig();
    let untaken = rig.opener.ask(request(1));
    let _behind = rig.opener.ask(request(2));
    rig.begins(1);
    rig.release();
    rig.begins(2);
    drop(untaken);
    rig.ends(1);
    rig.release();
}

// Breaks (bug): the session of a closed tab, and with it its host link, kept until another cancel or the window's close.
#[test]
fn an_ended_product_is_let_go_once_it_is_gone_with_no_further_request() {
    let rig = rig();
    rig.lingering.lock().unwrap().insert(1, 3);
    let untaken = rig.opener.ask(request(1));
    let wanted = rig.opener.ask(request(2));
    rig.begins(1);
    rig.release();
    rig.begins(2);
    rig.release();
    assert_eq!(answer(wanted), 2);
    drop(untaken);
    assert_eq!(rig.let_go.recv_timeout(LIMIT), Ok(1), "still held by an idle opener");
    assert_eq!(rig.lingering.lock().unwrap()[&1], 0, "let go before it was gone");
}

// Breaks (bug): a queue that stands still for as long as each closed tab's shell takes to go.
#[test]
fn a_product_slow_to_be_gone_does_not_hold_the_next_request() {
    let rig = rig();
    rig.lingering.lock().unwrap().insert(1, u32::MAX);
    let cancelled = rig.opener.ask(request(1));
    let next = rig.opener.ask(request(2));
    rig.begins(1);
    drop(cancelled);
    rig.release();
    rig.begins(2);
    rig.release();
    assert_eq!(answer(next), 2);
}

// Breaks (bug): a closed window leaves the start under way or an untaken shell behind, or starts what was still queued.
#[test]
fn close_waits_for_the_start_under_way_and_takes_no_more() {
    let rig = rig();
    let _untaken = rig.opener.ask(request(1));
    let _under_way = rig.opener.ask(request(2));
    let (dropped_tx, dropped) = channel();
    let _queued = rig.opener.ask(Request { number: 3, dropped: Some(dropped_tx) });
    rig.begins(1);
    rig.release();
    rig.begins(2);
    thread::scope(|scope| {
        let release = rig.release.clone();
        // The queued request is let go when the close has begun.
        scope.spawn(move || {
            let _ = dropped.recv_timeout(LIMIT);
            release.send(()).unwrap();
        });
        rig.opener.close(Instant::now() + LIMIT);
        let mut ended: Vec<_> = rig.ended.try_iter().collect();
        ended.sort();
        assert_eq!(ended, [1, 2], "ended when close returned");
    });
    let _late = rig.opener.ask(request(4));
    assert_eq!(rig.exited.recv_timeout(LIMIT), Ok(()), "the thread ended");
    assert_eq!(rig.begun.try_iter().count(), 0);
}

// Breaks (bug): the window close returns while a shell it told to end still runs.
#[test]
fn close_returns_when_every_ended_product_is_gone() {
    let rig = rig();
    rig.lingering.lock().unwrap().insert(1, 3);
    let cancelled = rig.opener.ask(request(1));
    rig.begins(1);
    drop(cancelled);
    rig.release();
    rig.ends(1);
    let started = Instant::now();
    rig.opener.close(started + LIMIT);
    assert_eq!(rig.lingering.lock().unwrap()[&1], 0, "returned before the product was gone");
    assert!(started.elapsed() < LIMIT, "returned at the deadline, not when the product was gone");
}

// Breaks (bug): a window that waits for ever on a start that stalls or on a shell that never goes.
#[test]
fn close_returns_at_its_deadline() {
    let bound = Duration::from_millis(200);
    let never_gone = rig();
    never_gone.lingering.lock().unwrap().insert(1, u32::MAX);
    let cancelled = never_gone.opener.ask(request(1));
    never_gone.begins(1);
    drop(cancelled);
    never_gone.release();
    never_gone.ends(1);
    let stalled = rig();
    let _ticket = stalled.opener.ask(request(1));
    stalled.begins(1);
    for rig in [never_gone, stalled] {
        let started = Instant::now();
        rig.opener.close(started + bound);
        let waited = started.elapsed();
        assert!(waited >= bound && waited < LIMIT, "{waited:?}");
    }
}

// Breaks (bug): a thread left for every closed window, or the shell it was starting left running.
#[test]
fn an_opener_dropped_without_close_ends_its_thread_and_the_start_under_way() {
    let rig = rig();
    let _under_way = rig.opener.ask(request(1));
    let _queued = rig.opener.ask(request(2));
    rig.begins(1);
    let Rig { opener, release, begun, ended, exited, .. } = rig;
    drop(opener);
    release.send(()).unwrap();
    assert_eq!(ended.recv_timeout(LIMIT), Ok(1));
    assert_eq!(exited.recv_timeout(LIMIT), Ok(()), "the thread ended");
    assert_eq!(begun.try_iter().count(), 0);
}

// Breaks (bug): a start that waits without a limit never learns that nobody is left to wait for it, and what it started
// outlives the window.
#[test]
fn a_start_under_way_learns_that_its_opener_is_closed() {
    for by_drop in [false, true] {
        let (said_tx, said) = channel();
        let start = move |(): (), open: &dyn Fn() -> bool| {
            let _ = said_tx.send(open());
            let begun = Instant::now();
            while open() && begun.elapsed() < LIMIT * 2 {
                thread::sleep(Duration::from_millis(1));
            }
            let _ = said_tx.send(open());
        };
        let opener = Opener::new(start, |()| -> Gone { Box::new(|| true) });
        let _ticket = opener.ask(());
        assert_eq!(said.recv_timeout(LIMIT), Ok(true), "before the close");
        let closing = Instant::now();
        if by_drop {
            drop(opener);
        } else {
            opener.close(Instant::now() + LIMIT);
        }
        assert_eq!(said.recv_timeout(LIMIT), Ok(false), "after the close, dropped: {by_drop}");
        assert!(closing.elapsed() < LIMIT / 2, "{:?}, dropped: {by_drop}", closing.elapsed());
    }
}

// Breaks (bug): an opener dropped by a panic ends what nobody took, a crash that was to keep every shell.
#[test]
fn an_opener_dropped_by_a_panic_ends_nothing() {
    let rig = rig();
    let untaken = rig.opener.ask(request(1));
    let under_way = rig.opener.ask(request(2));
    rig.begins(1);
    rig.release();
    rig.begins(2);
    let Rig { opener, release, ended, exited, .. } = rig;
    let panicked = thread::spawn(move || {
        // Locals go in reverse order: the answered ticket while the opener is still open.
        let _held = (opener, under_way);
        let _untaken = untaken;
        panic!("a test's panic");
    });
    assert!(panicked.join().is_err());
    release.send(()).unwrap();
    assert_eq!(exited.recv_timeout(LIMIT), Ok(()), "the thread ended");
    assert_eq!(ended.try_iter().collect::<Vec<_>>(), [] as [u32; 0]);
}
