//! Over every set of choices and failures of a five-part catalogue, resolution is total, stable and safe.
mod common;

use common::*;
use component_set::{Catalogue, Choices, Contribution, State, resolve};

fn catalogue() -> Catalogue {
    // b needs a; c needs b; d replaces a (group {a, d}); e needs d.
    Catalogue::new(vec![
        part("a"),
        part("b").requires(&["a"]),
        part("c").requires(&["b"]),
        part("d").replaces(&["a"]),
        part("e").requires(&["d"]),
    ])
}

/// Classify all states for the running requirement and conflict assertions.
fn on_like(s: &State) -> bool {
    match s {
        State::On => true,
        State::OffByUser | State::CannotRun(_) => false,
        State::OffBecause(_) => false,
        State::OffConflict(_) => false,
    }
}

// Break: some choices leave a part with no state or two; resolving again moves something; a part is On while a part
// it needs is not (the window would start a part that cannot work); two members of a group run. A bug.
#[test]
fn launch_failures_resolve_every_off_and_failure_mask() {
    let cat = catalogue();
    let ids = ["a", "b", "c", "d", "e"];
    for mask in 0u32..32 {
        let off: Vec<&str> = ids.iter().enumerate().filter(|(i, _)| mask >> i & 1 == 1).map(|(_, id)| *id).collect();
        let choices = Choices::off(&off);
        for failure_mask in 0u32..32 {
            let failed_ids: Vec<&str> = ids.iter().enumerate().filter(|(i, _)| failure_mask >> i & 1 == 1).map(|(_, id)| *id).collect();
            let failures = failed(&failed_ids);
            assert_resolution(&cat, &choices, &off, &failed_ids, &failures);
        }
    }
}

fn assert_resolution(cat: &Catalogue, choices: &Choices, off: &[&str], failed_ids: &[&str], failures: &component_set::Failures) {
    let ids = ["a", "b", "c", "d", "e"];
    let r = resolve(cat, choices, failures);
    assert_eq!(*choices, Choices::off(off));
    for id in failed_ids {
        let expected = if off.contains(id) { State::OffByUser } else { State::CannotRun(missing_helper()) };
        assert_eq!(r.state(id), Some(&expected), "off {off:?}, failed {failed_ids:?}: {id}");
    }

    // Total: exactly one state per part.
    assert_eq!(r.states().len(), 5, "off {off:?}");
    for id in ids {
        assert_eq!(r.states().iter().filter(|(i, _)| i == id).count(), 1, "off {off:?}: {id}");
        assert!(r.state(id).is_some(), "off {off:?}: {id}");
    }

    // Stable: the user's own choices are the OffByUser ones; resolving them again gives the same resolution.
    let own: Vec<&str> = ids.iter().copied().filter(|id| state(&r, id) == State::OffByUser).collect();
    assert_eq!(own, off, "off {off:?}: OffByUser is exactly what the user switched off");
    assert_eq!(resolve(cat, &Choices::off(&own), failures), r, "off {off:?}");

    // Safe: an On part's requirement is met by the id or by a member of its group.
    let met = |need: &str| match need {
        "a" => r.is_on("a") || r.is_on("d"),
        other => r.is_on(other),
    };
    for (id, need) in [("b", "a"), ("c", "b"), ("e", "d")] {
        if r.is_on(id) {
            assert!(met(need), "off {off:?}: {id} is on without {need}");
        }
    }
    // One member of the group {a, d} at most.
    assert!(!(r.is_on("a") && r.is_on("d")), "off {off:?}: both group members run");
    // Every cause names a part that is not on; every conflict names the group's running member.
    for (id, s) in r.states() {
        match s {
            State::OffBecause(cause) => assert!(!on_like(&state(&r, cause)), "off {off:?}: {id} because {cause}"),
            State::OffConflict(other) => assert!(on_like(&state(&r, other)), "off {off:?}: {id} conflicts {other}"),
            State::On | State::OffByUser | State::CannotRun(_) => {}
        }
    }
}

// Break (bug): a failed preferred runner blocks its fallback, or an active replacement cannot host original contributions.
#[test]
fn launch_failures_pass_the_seat_and_control_contribution_availability() {
    let mut parts = catalogue().parts().to_vec();
    parts.push(part("u").contributes_to(&["a"]));
    let cat = Catalogue::new(parts);
    let choices = Choices::all_on();
    let preferred_failed = resolve(&cat, &choices, &failed(&["d"]));
    assert_eq!(preferred_failed.state("a"), Some(&State::On));
    assert_eq!(preferred_failed.state("b"), Some(&State::On));
    assert_eq!(preferred_failed.state("e"), Some(&because("d")));
    assert_eq!(preferred_failed.contribution("u", "a"), Some(&Contribution::Live));

    let original_failed = resolve(&cat, &choices, &failed(&["a"]));
    assert_eq!(original_failed.state("d"), Some(&State::On));
    assert_eq!(original_failed.state("b"), Some(&State::On));
    assert_eq!(original_failed.contribution("u", "a"), Some(&Contribution::Live));

    let neither_runs = resolve(&cat, &choices, &failed(&["a", "d"]));
    assert_eq!(neither_runs.state("b"), Some(&because("a")));
    assert_eq!(neither_runs.state("c"), Some(&because("b")));
    assert_eq!(neither_runs.contribution("u", "a"), Some(&Contribution::Idle("a".into())));
    let contributor_failed = resolve(&cat, &choices, &failed(&["u"]));
    assert_eq!(contributor_failed.contribution("u", "a"), None);
}
