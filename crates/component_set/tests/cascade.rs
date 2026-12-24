//! The cascade question: what a switch takes with it, and what comes back by itself.
mod common;

use common::*;
use component_set::{Choices, Dependent, State, goes_off_with, switch_on};

// Break: a derived off is saved as the user's choice, so B and C stay off after A comes back. A bug.
#[test]
fn switching_a_on_again_brings_b_and_c_back_and_keeps_the_users_own_off() {
    let cat = chain();
    // The user switched C off, then A off (B and C went off with A); now A is switched on.
    let saved = switch_on(&cat, &Choices::off(&["a", "c"]), "a");
    assert_eq!(saved, Choices::off(&["c"]), "only the user's own choice is saved");
    let r = resolve_with(&cat, &saved);
    assert_eq!(state(&r, "a"), State::On);
    assert_eq!(state(&r, "b"), State::On);
    assert_eq!(state(&r, "c"), State::OffByUser);
}

fn resolve_with(cat: &component_set::Catalogue, c: &Choices) -> component_set::Resolution {
    component_set::resolve(cat, c, &Default::default())
}

// Break: the confirmation lists only the first dependent, or the root as every cause, or a part outside the
// chain (one already off, one that needs another part). A bug.
#[test]
fn goes_off_with_lists_the_whole_chain_with_direct_causes_and_nothing_else() {
    let cat = component_set::Catalogue::new(vec![
        part("a"),
        part("b").requires(&["a"]),
        part("c").requires(&["b"]),
        part("d"),
        part("e").requires(&["d"]),
        part("f").requires(&["a"]),
    ]);
    // f is already off by the user: it does not go off "with" a, it is off already.
    let choices = Choices::off(&["f"]);
    let mut got = goes_off_with(&cat, &choices, &Default::default(), "a");
    got.sort_by(|x, y| x.id.cmp(&y.id));
    let dep = |id: &str, cause: &str| Dependent { id: id.into(), cause: cause.into() };
    assert_eq!(got, vec![dep("b", "a"), dep("c", "b")]);
    assert_eq!(goes_off_with(&cat, &choices, &Default::default(), "c"), vec![], "nothing needs c");
    assert_eq!(goes_off_with(&cat, &choices, &Default::default(), "d"), vec![dep("e", "d")]);
}

// Break (bug): dropping the failures for either resolution yields a phantom dependent or a phantom fallback.
#[test]
fn launch_failures_survive_both_halves_of_a_cascade() {
    let cat = component_set::Catalogue::new(vec![
        part("a"),
        part("b").requires(&["a"]),
        part("c").requires(&["b"]),
        part("d").replaces(&["a"]),
        part("e").requires(&["a", "f"]),
        part("f"),
    ]);
    let choices = Choices::all_on();
    let failures = failed(&["d", "f"]);
    let dependents = goes_off_with(&cat, &choices, &failures, "a");
    assert_eq!(dependents, [
        Dependent { id: "b".into(), cause: "a".into() },
        Dependent { id: "c".into(), cause: "b".into() },
    ]);
}
