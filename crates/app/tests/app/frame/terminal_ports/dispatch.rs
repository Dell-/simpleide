use std::time::Duration;

use contract::{DispatchOutcome, ItemKey, TerminalScope, dispatch_pair};

// Break (bug): identify a target by item key alone, or let rebinding or window teardown keep an old grant actionable.
#[test]
fn retired_shell_and_window_targets_lose_dispatch_authority() {
    let scope = TerminalScope::new();
    let other = TerminalScope::new();
    let old = scope.issue(ItemKey(7));
    let foreign = other.issue(ItemKey(7));
    assert_ne!(old, foreign, "equal item numbers in different windows");
    assert!(scope.is_current(&old));
    assert!(!scope.is_current(&foreign));
    let (_issuer, permit) = dispatch_pair();
    let (bound, receipt) = permit.bind(&old).unwrap();
    let replacement = scope.issue(ItemKey(7));
    assert_ne!(old, replacement);
    assert!(scope.is_current(&replacement));
    assert!(!scope.is_current(&old));
    assert!(bound.try_consume().is_err());
    assert!(matches!(receipt.try_outcome(), Some(DispatchOutcome::Refused(_))));
    let (_issuer, stale_permit) = dispatch_pair();
    assert!(stale_permit.bind(&old).is_err());

    let (_issuer, permit) = dispatch_pair();
    let (bound, receipt) = permit.bind(&replacement).unwrap();
    drop(scope);
    assert!(bound.try_consume().is_err());
    assert!(matches!(receipt.try_outcome(), Some(DispatchOutcome::Refused(_))));
    assert!(other.is_current(&foreign));
    let (_issuer, permit) = dispatch_pair();
    let (bound, receipt) = permit.bind(&foreign).unwrap();
    assert!(other.retire(&foreign));
    assert!(!other.retire(&foreign), "the same generation retires only once");
    assert!(bound.try_consume().is_err());
    assert!(matches!(receipt.try_outcome(), Some(DispatchOutcome::Refused(_))));
}

// Break (bug): revoke on only the explicit cancel route, or never check cancellation again after binding.
#[test]
fn dropping_the_last_issuer_before_readiness_cancels_the_bound_open() {
    let scope = TerminalScope::new();
    let target = scope.issue(ItemKey(7));
    let (issuer, permit) = dispatch_pair();
    let (bound, receipt) = permit.bind(&target).unwrap();
    assert_eq!(receipt.try_outcome(), None);
    let last = issuer.clone();
    drop(issuer);
    assert_eq!(receipt.try_outcome(), None, "a live issuer still owns the operation");
    drop(last);
    assert!(bound.try_consume().is_err());
    assert!(matches!(receipt.try_outcome(), Some(DispatchOutcome::Refused(_))));
}

// Break (bug): map lost dispatch acknowledgment to a pre-dispatch refusal, or reassign the old receipt to new work.
#[test]
fn consumed_lost_receipt_is_unknown_on_its_original_operation() {
    let scope = TerminalScope::new();
    let first = scope.issue(ItemKey(7));
    let (issuer, permit) = dispatch_pair();
    let (bound, receipt) = permit.bind(&first).unwrap();
    let attempt = bound.try_consume().unwrap();
    let next = scope.issue(ItemKey(8));
    let (successor, permit) = dispatch_pair();
    let (pending, next_receipt) = permit.bind(&next).unwrap();
    assert_ne!(issuer.id(), successor.id(), "a second open owns another operation");
    assert_eq!((&first, issuer.id()), (receipt.target(), receipt.id()));
    assert_eq!((&next, successor.id()), (next_receipt.target(), next_receipt.id()));
    assert!(!issuer.cancel(), "the original attempt has already been granted");
    drop(attempt);
    assert_eq!(receipt.wait_timeout(Duration::ZERO), Some(DispatchOutcome::Unknown));
    assert_eq!(next_receipt.try_outcome(), None);
    pending.try_consume().unwrap().dispatched();
    assert_eq!(next_receipt.try_outcome(), Some(DispatchOutcome::Dispatched));
    assert_eq!(receipt.try_outcome(), Some(DispatchOutcome::Unknown));
}

// Break (bug): treat a dropped bound sender as possible dispatch even though it never got permission.
#[test]
fn a_bound_open_lost_before_consumption_is_refused() {
    let scope = TerminalScope::new();
    let target = scope.issue(ItemKey(7));
    let (_issuer, permit) = dispatch_pair();
    let (pending, receipt) = permit.bind(&target).unwrap();
    assert_eq!(receipt.wait_timeout(Duration::ZERO), None);
    drop(pending);
    assert!(matches!(receipt.try_outcome(), Some(DispatchOutcome::Refused(_))));
}

fn compete<T: Send>(
    bound: contract::BoundDispatch,
    revoke: impl FnOnce() -> T + Send,
) -> (Result<(), contract::TerminalError>, T) {
    use std::sync::{Barrier, mpsc};
    let start = Barrier::new(2);
    let (consume_tx, consume_rx) = mpsc::sync_channel(1);
    let (revoke_tx, revoke_rx) = mpsc::sync_channel(1);
    std::thread::scope(|scope| {
        let gate = &start;
        scope.spawn(move || {
            gate.wait();
            let result = bound.try_consume().map(|attempt| attempt.dispatched());
            consume_tx.send(result).unwrap();
        });
        scope.spawn(move || {
            gate.wait();
            revoke_tx.send(revoke()).unwrap();
        });
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        let consume = consume_rx.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
            .expect("consume racer completed");
        let revoked = revoke_rx.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
            .expect("revocation racer completed");
        (consume, revoked)
    })
}

// Break (bug): concurrent retirement allows a consumed attempt while its receipt reports pre-dispatch refusal.
#[test]
fn concurrent_retirement_and_consumption_agree_with_the_receipt() {
    use contract::TerminalError;
    for _ in 0..16 {
        let scope = TerminalScope::new();
        let target = scope.issue(ItemKey(7));
        let (issuer, permit) = dispatch_pair();
        let (bound, receipt) = permit.bind(&target).unwrap();
        let retiring = target.clone();
        let (consume, (retired, _scope)) = compete(bound, move || {
            let retired = scope.retire(&retiring);
            (retired, scope)
        });
        assert!(retired);
        assert_eq!((receipt.id(), receipt.target()), (issuer.id(), &target));
        let outcome = receipt.wait_timeout(Duration::ZERO);
        match consume {
            Ok(()) => assert_eq!(outcome, Some(DispatchOutcome::Dispatched)),
            Err(TerminalError::Gone) => assert!(matches!(outcome, Some(DispatchOutcome::Refused(_)))),
            Err(other) => panic!("unexpected retirement race error: {other:?}"),
        }
    }
}

// Break (bug): both concurrent cancellation and dispatch claim to win or the receipt reflects the losing operation.
#[test]
fn concurrent_cancellation_and_consumption_have_one_consistent_winner() {
    use contract::TerminalError;
    for _ in 0..16 {
        let scope = TerminalScope::new();
        let target = scope.issue(ItemKey(7));
        let (issuer, permit) = dispatch_pair();
        let id = issuer.id();
        let (bound, receipt) = permit.bind(&target).unwrap();
        let cancelling = issuer.clone();
        let (consume, cancelled) = compete(bound, move || cancelling.cancel());
        assert_eq!((receipt.id(), receipt.target()), (id, &target));
        let outcome = receipt.wait_timeout(Duration::ZERO);
        match (consume, cancelled) {
            (Ok(()), false) => assert_eq!(outcome, Some(DispatchOutcome::Dispatched)),
            (Err(TerminalError::Refused(_)), true) => {
                assert!(matches!(outcome, Some(DispatchOutcome::Refused(_))));
            }
            (consume, cancelled) => panic!("inconsistent winners: consume={consume:?}, cancelled={cancelled}"),
        }
    }
}
