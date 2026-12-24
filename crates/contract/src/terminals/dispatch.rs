//! A scope owns its terminal generations and bound permits on one sleeping channel worker.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use super::TerminalError;
use crate::ItemKey;

const RETIRED: &str = "terminal generation retired";
const CANCELLED: &str = "dispatch cancelled";
const ABANDONED: &str = "dispatch abandoned before consumption";

/// An opaque process-local operation ID. A retained ID keeps its allocation distinct.
#[derive(Clone, Debug)]
pub struct DispatchId(Arc<()>);

impl PartialEq for DispatchId {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for DispatchId {}

impl Hash for DispatchId {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.0).hash(state);
    }
}

/// An opaque identity for one shell incarnation in one window.
#[derive(Clone, Debug)]
pub struct TerminalTarget {
    item: ItemKey,
    generation: Arc<()>,
    requests: Requests,
}

impl PartialEq for TerminalTarget {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.generation, &other.generation)
    }
}

impl Eq for TerminalTarget {}

type Request = Box<dyn FnOnce(&mut Generations) + Send>;

#[derive(Clone, Debug)]
struct Requests(Sender<Option<Request>>);

impl Requests {
    // Requests run only internal, in-memory operations. The owner never waits on a receipt or the UI.
    fn call<T: Send + 'static>(&self, apply: impl FnOnce(&mut Generations) -> T + Send + 'static) -> Option<T> {
        let (answer, reply) = mpsc::channel();
        self.0
            .send(Some(Box::new(move |state| {
                let _ = answer.send(apply(state));
            })))
            .ok()?;
        reply.recv().ok()
    }
}

#[derive(Debug)]
struct Owner {
    requests: Requests,
    worker: JoinHandle<()>,
}

impl Owner {
    fn start() -> Self {
        let (send, receive) = mpsc::channel::<Option<Request>>();
        let worker = thread::Builder::new()
            .name("terminal-dispatch".into())
            .spawn(move || {
                let mut state = Generations::default();
                while let Ok(Some(apply)) = receive.recv() {
                    apply(&mut state);
                }
                for (_, generation) in state.0 {
                    generation.retire();
                }
            })
            .expect("start the terminal dispatch owner");
        Self { requests: Requests(send), worker }
    }

    fn shutdown(self) {
        // Retained targets may still hold senders. Explicit shutdown retires their pending grants.
        let _ = self.requests.0.send(None);
        self.worker.join().expect("terminal dispatch owner exited cleanly");
    }
}

/// A window service owns this scope. The worker starts on first issuance and ends with the scope.
#[derive(Debug, Default)]
pub struct TerminalScope(OnceLock<Owner>);

impl TerminalScope {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn issue(&self, item: ItemKey) -> TerminalTarget {
        let requests = &self.0.get_or_init(Owner::start).requests;
        let generation = Arc::new(());
        let target = TerminalTarget { item, generation: generation.clone(), requests: requests.clone() };
        requests
            .call(move |state| {
                if let Some(previous) =
                    state.0.insert(item.0, Generation { identity: generation, pending: HashMap::new() })
                {
                    previous.retire();
                }
            })
            .expect("terminal scope owns a live worker");
        target
    }

    pub fn retire(&self, target: &TerminalTarget) -> bool {
        let Some(owner) = self.0.get() else { return false };
        let target = target.clone();
        owner
            .requests
            .call(move |state| {
                if state.current(&target).is_none() {
                    return false;
                }
                state.0.remove(&target.item.0).expect("current generation exists").retire();
                true
            })
            .unwrap_or(false)
    }

    pub fn is_current(&self, target: &TerminalTarget) -> bool {
        let Some(owner) = self.0.get() else { return false };
        let target = target.clone();
        owner.requests.call(move |state| state.current(&target).is_some()).unwrap_or(false)
    }
}

impl Drop for TerminalScope {
    fn drop(&mut self) {
        if let Some(owner) = self.0.take() {
            owner.shutdown();
        }
    }
}

#[derive(Default)]
struct Generations(HashMap<u64, Generation>);

impl Generations {
    fn current(&mut self, target: &TerminalTarget) -> Option<&mut Generation> {
        self.0.get_mut(&target.item.0).filter(|generation| Arc::ptr_eq(&generation.identity, &target.generation))
    }
}

struct Generation {
    identity: Arc<()>,
    pending: HashMap<DispatchId, Decision>,
}

impl Generation {
    fn retire(self) {
        for (_, decision) in self.pending {
            decision.refuse(RETIRED);
        }
    }
}

/// The first successful send claims the operation. Nobody drains this channel.
#[derive(Clone, Debug)]
struct Decision {
    claim: SyncSender<()>,
    outcome: Sender<DispatchOutcome>,
}

impl Decision {
    fn refuse(&self, reason: &str) -> bool {
        if self.claim.try_send(()).is_err() {
            return false;
        }
        let _ = self.outcome.send(DispatchOutcome::Refused(reason.into()));
        true
    }

    fn consume(self) -> Result<DispatchAttempt, TerminalError> {
        self.claim.try_send(()).map_err(|_| TerminalError::Refused(CANCELLED.into()))?;
        Ok(DispatchAttempt(Some(self.outcome)))
    }
}

#[derive(Clone, Debug)]
pub struct DispatchIssuer {
    id: DispatchId,
    issuer: Arc<Issuer>,
}

#[derive(Debug)]
struct Issuer(Decision);

impl DispatchIssuer {
    pub fn id(&self) -> DispatchId {
        self.id.clone()
    }

    pub fn cancel(&self) -> bool {
        self.issuer.0.refuse(CANCELLED)
    }
}

impl Drop for Issuer {
    fn drop(&mut self) {
        self.0.refuse(CANCELLED);
    }
}

#[derive(Debug)]
pub struct DispatchPermit {
    id: DispatchId,
    decision: Decision,
    claim: Receiver<()>,
    outcome: Receiver<DispatchOutcome>,
}

pub fn dispatch_pair() -> (DispatchIssuer, DispatchPermit) {
    let id = DispatchId(Arc::new(()));
    let (claim_tx, claim) = mpsc::sync_channel(1);
    let (outcome_tx, outcome) = mpsc::channel();
    let decision = Decision { claim: claim_tx, outcome: outcome_tx };
    let issuer = DispatchIssuer { id: id.clone(), issuer: Arc::new(Issuer(decision.clone())) };
    (issuer, DispatchPermit { id, decision, claim, outcome })
}

impl DispatchPermit {
    pub fn bind(self, target: &TerminalTarget) -> Result<(BoundDispatch, DispatchReceipt), TerminalError> {
        let registered = target.clone();
        let id = self.id.clone();
        let decision = self.decision.clone();
        target
            .requests
            .call(move |state| {
                state.current(&registered)?.pending.insert(id, decision);
                Some(())
            })
            .flatten()
            .ok_or(TerminalError::Gone)?;
        let bound =
            BoundDispatch { id: self.id.clone(), target: target.clone(), decision: self.decision, _claim: self.claim };
        let receipt =
            DispatchReceipt { id: self.id, target: target.clone(), outcome: self.outcome, settled: OnceCell::new() };
        Ok((bound, receipt))
    }
}

#[derive(Debug)]
pub struct BoundDispatch {
    id: DispatchId,
    target: TerminalTarget,
    decision: Decision,
    // Keeping the receiver alive permits one winning send until this bound grant is dropped.
    _claim: Receiver<()>,
}

impl BoundDispatch {
    pub fn try_consume(self) -> Result<DispatchAttempt, TerminalError> {
        let target = self.target.clone();
        let id = self.id.clone();
        self.target
            .requests
            .call(move |state| {
                let generation = state.current(&target).ok_or(TerminalError::Gone)?;
                generation.pending.remove(&id).expect("bound operation is registered").consume()
            })
            .ok_or(TerminalError::Gone)?
    }
}

impl Drop for BoundDispatch {
    fn drop(&mut self) {
        self.decision.refuse(ABANDONED);
        let target = self.target.clone();
        let id = self.id.clone();
        let _ = self.target.requests.0.send(Some(Box::new(move |state| {
            if let Some(generation) = state.current(&target) {
                generation.pending.remove(&id);
            }
        })));
    }
}

#[derive(Debug)]
pub struct DispatchAttempt(Option<Sender<DispatchOutcome>>);

impl DispatchAttempt {
    fn finish(&mut self, outcome: DispatchOutcome) {
        if let Some(sender) = self.0.take() {
            let _ = sender.send(outcome);
        }
    }

    pub fn dispatched(mut self) {
        self.finish(DispatchOutcome::Dispatched);
    }

    pub fn refused(mut self, reason: String) {
        self.finish(DispatchOutcome::Refused(reason));
    }
}

impl Drop for DispatchAttempt {
    fn drop(&mut self) {
        self.finish(DispatchOutcome::Unknown);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DispatchOutcome {
    Dispatched,
    Refused(String),
    Unknown,
}

#[derive(Debug)]
pub struct DispatchReceipt {
    id: DispatchId,
    target: TerminalTarget,
    outcome: Receiver<DispatchOutcome>,
    settled: OnceCell<DispatchOutcome>,
}

impl DispatchReceipt {
    pub fn target(&self) -> &TerminalTarget {
        &self.target
    }

    pub fn id(&self) -> DispatchId {
        self.id.clone()
    }

    pub fn try_outcome(&self) -> Option<DispatchOutcome> {
        self.read(|| self.outcome.try_recv().ok())
    }

    /// Wait off the UI thread. A timeout leaves the operation pending.
    pub fn wait_timeout(&self, timeout: Duration) -> Option<DispatchOutcome> {
        self.read(|| self.outcome.recv_timeout(timeout).ok())
    }

    fn read(&self, receive: impl FnOnce() -> Option<DispatchOutcome>) -> Option<DispatchOutcome> {
        if let Some(outcome) = self.settled.get() {
            return Some(outcome.clone());
        }
        let outcome = receive()?;
        let _ = self.settled.set(outcome.clone());
        Some(outcome)
    }
}
