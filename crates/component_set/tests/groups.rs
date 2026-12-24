//! One-of groups: a part and its replacements; one member runs, the others show the conflict.
mod common;

use common::*;
use component_set::{Catalogue, Choices, State, switch_on};

// Group {a, m, y}: m and y replace a. Declared out of id order on purpose.
fn group() -> Catalogue {
    Catalogue::new(vec![part("y").replaces(&["a"]), part("m").replaces(&["a"]), part("a")])
}

// Break: two members of a group run, or the plain part wins over its replacement, or the catalogue's order
// decides instead of the id order among the replacements. A bug.
#[test]
fn several_members_left_on_the_replacement_runs_first_then_id_order() {
    let cat = group();
    let r = resolved(&cat, &[]);
    assert_eq!(state(&r, "m"), State::On, "a replacement before the plain part; m before y in id order");
    assert_eq!(state(&r, "y"), conflict("m"));
    assert_eq!(state(&r, "a"), conflict("m"));
    let on = ["a", "m", "y"].iter().filter(|id| r.is_on(id)).count();
    assert_eq!(on, 1);
}

// Break: the member the user left on is not the one that runs, or the group's last member is not started
// when it is the only one left. A bug.
#[test]
fn the_only_member_left_on_runs() {
    let cat = group();
    let r = resolved(&cat, &["m"]);
    assert_eq!(state(&r, "m"), State::OffByUser);
    assert_eq!(state(&r, "y"), State::On);
    assert_eq!(state(&r, "a"), conflict("y"));
    let r = resolved(&cat, &["m", "y"]);
    assert_eq!(state(&r, "a"), State::On);
    let r = resolved(&cat, &["a", "y"]);
    assert_eq!(state(&r, "m"), State::On);
    assert_eq!(state(&r, "a"), State::OffByUser);
}

// Break: `switch_on` saves off only the members that are On, so a member that is off
// for a missing requirement would come back and run beside the one switched on. A bug.
#[test]
fn switch_on_saves_off_every_other_member_also_one_that_is_not_on() {
    let cat = Catalogue::new(vec![
        part("x"),
        part("a"),
        part("m").replaces(&["a"]).requires(&["x"]),
        part("y").replaces(&["a"]),
    ]);
    // x is off by the user, so m is OffBecause (not On); the user picks the third member, y.
    let saved = switch_on(&cat, &Choices::off(&["a", "x"]), "y");
    assert_eq!(saved, Choices::off(&["a", "m", "x"]));
}
