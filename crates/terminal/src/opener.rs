//! A window's starts of shells and hosts, on one thread of its own.

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

/// Asks whether what was ended is gone.
pub type Gone = Box<dyn Fn() -> bool + Send>;

/// A product that goes says nothing, so it is asked again after this long.
const ASK_AGAIN: Duration = Duration::from_millis(10);
const IDLE_ASK_AGAIN: Duration = Duration::from_millis(100);

type Start<R, A> = dyn Fn(R, &dyn Fn() -> bool) -> A + Send + Sync;
type Queued<A> = Box<dyn FnOnce(&dyn Fn() -> bool) -> A + Send>;

/// Starts requests one after another, in the order asked, on a thread that is not GPUI's pool: a start that stalls
/// must not take that pool from file reads.
pub struct Opener<R, A> {
    start: Arc<Start<R, A>>,
    shared: Arc<Shared<A>>,
}

/// The answer to one request; dropping it cancels the request.
#[must_use]
pub struct Ticket<A> {
    number: u64,
    shared: Arc<Shared<A>>,
}

struct Shared<A> {
    state: Mutex<State<A>>,
    changed: Condvar,
    /// Ends a product nobody waits for, without waiting for it to go. Called under the lock, so it must not call the
    /// opener.
    end: Box<dyn Fn(A) -> Gone + Send + Sync>,
}

struct State<A> {
    queue: VecDeque<(u64, Queued<A>)>,
    /// A request is here while its ticket waits for it; an answer for a number that is not here is ended.
    waiting: HashMap<u64, Waiting<A>>,
    ending: Vec<Gone>,
    asked: u64,
    threaded: bool,
    starting: bool,
    closed: bool,
    /// Shut by a panic: a crash ends no product.
    abandoned: bool,
}

struct Waiting<A> {
    answer: Option<A>,
    waker: Option<Waker>,
}

impl<R: Send + 'static, A: Send + 'static> Opener<R, A> {
    /// `start` must not panic: the thread would end with every later ticket waiting. Its second argument says whether
    /// the opener is still open: a start that waits without a limit asks it and gives up.
    pub fn new(
        start: impl Fn(R, &dyn Fn() -> bool) -> A + Send + Sync + 'static,
        end: impl Fn(A) -> Gone + Send + Sync + 'static,
    ) -> Opener<R, A> {
        let state = State {
            queue: VecDeque::new(),
            waiting: HashMap::new(),
            ending: Vec::new(),
            asked: 0,
            threaded: false,
            starting: false,
            closed: false,
            abandoned: false,
        };
        let shared = Shared { state: Mutex::new(state), changed: Condvar::new(), end: Box::new(end) };
        Opener { start: Arc::new(start), shared: Arc::new(shared) }
    }

    pub fn ask(&self, request: R) -> Ticket<A> {
        let mut state = self.shared.lock();
        state.asked += 1;
        let number = state.asked;
        if !state.closed {
            let start = self.start.clone();
            state.queue.push_back((number, Box::new(move |open| start(request, open))));
            state.waiting.insert(number, Waiting { answer: None, waker: None });
            if !state.threaded {
                state.threaded = true;
                let shared = self.shared.clone();
                std::thread::spawn(move || shared.run());
            }
            self.shared.changed.notify_all();
        }
        Ticket { number, shared: self.shared.clone() }
    }
}

impl<R, A> Opener<R, A> {
    /// Takes no more requests, waits for the start under way and ends every product not yet handed back; returns when
    /// all that was ended is gone, or at `deadline`, where the answers about what is left are dropped.
    pub fn close(&self, deadline: Instant) {
        let mut state = self.shared.lock();
        self.shared.shut(&mut state);
        loop {
            state.ending.retain(|gone| !gone());
            let left = deadline.saturating_duration_since(Instant::now());
            if (!state.starting && state.ending.is_empty()) || left.is_zero() {
                state.ending.clear();
                return;
            }
            let pause = left.min(ASK_AGAIN);
            state = self.shared.changed.wait_timeout(state, pause).unwrap().0;
        }
    }
}

impl<R, A> Drop for Opener<R, A> {
    fn drop(&mut self) {
        self.shared.shut(&mut self.shared.lock());
    }
}

impl<A> Shared<A> {
    fn lock(&self) -> MutexGuard<'_, State<A>> {
        self.state.lock().unwrap()
    }

    fn run(&self) {
        let mut state = self.lock();
        loop {
            let Some((number, start)) = state.queue.pop_front() else {
                if state.closed {
                    return;
                }
                // The probe of an ended product owns it, and with it its link to a host.
                state.ending.retain(|gone| !gone());
                state = if state.ending.is_empty() {
                    self.changed.wait(state).unwrap()
                } else {
                    self.changed.wait_timeout(state, IDLE_ASK_AGAIN).unwrap().0
                };
                continue;
            };
            state.starting = true;
            drop(state);
            let answer = start(&|| !self.lock().closed);
            self.hand_back(number, answer);
            state = self.lock();
        }
    }

    fn hand_back(&self, number: u64, answer: A) {
        let mut state = self.lock();
        state.starting = false;
        let waker = match state.waiting.get_mut(&number) {
            Some(waiting) => {
                waiting.answer = Some(answer);
                waiting.waker.take()
            }
            None => {
                self.end(&mut state, answer);
                None
            }
        };
        drop(state);
        self.changed.notify_all();
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    fn end(&self, state: &mut State<A>, product: A) {
        // Forgotten and not dropped: a product's drop may end it.
        if state.abandoned || std::thread::panicking() {
            std::mem::forget(product);
            return;
        }
        state.ending.retain(|gone| !gone());
        state.ending.push((self.end)(product));
        self.changed.notify_all();
    }

    fn shut(&self, state: &mut State<A>) {
        state.closed = true;
        state.abandoned |= std::thread::panicking();
        state.queue.clear();
        let untaken: Vec<A> = state.waiting.drain().filter_map(|(_, waiting)| waiting.answer).collect();
        for product in untaken {
            self.end(state, product);
        }
        self.changed.notify_all();
    }
}

impl<A> Future for Ticket<A> {
    type Output = A;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<A> {
        let mut state = self.shared.lock();
        let Some(waiting) = state.waiting.get_mut(&self.number) else {
            return Poll::Pending;
        };
        let Some(answer) = waiting.answer.take() else {
            waiting.waker = Some(context.waker().clone());
            return Poll::Pending;
        };
        state.waiting.remove(&self.number);
        Poll::Ready(answer)
    }
}

impl<A> Drop for Ticket<A> {
    fn drop(&mut self) {
        let mut state = self.shared.lock();
        state.queue.retain(|(number, _)| *number != self.number);
        if let Some(answer) = state.waiting.remove(&self.number).and_then(|waiting| waiting.answer) {
            self.shared.end(&mut state, answer);
        }
    }
}
