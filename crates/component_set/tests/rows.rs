//! The eight row states through `row_state(running, next)`.
mod common;

use common::*;
use component_set::{Catalogue, Choices, RowState, resolve, row_state, switch_on};

fn cat() -> Catalogue {
    Catalogue::new(vec![
        part("a"),
        part("b").requires(&["a"]),
        part("g1"),
        part("g2").replaces(&["g1"]),
        part("u"),
    ])
}

fn row(running: &[&str], next: &[&str], id: &str) -> Option<RowState> {
    let c = cat();
    row_state(&resolve(&c, &Choices::off(running), &Default::default()), &resolve(&c, &Choices::off(next), &Default::default()), id)
}

// Break: a row says "on" (or "off") while the change waits for the restart; or the cause of a row is
// lost. Each state is one case; a bug if any differs.
#[test]
fn every_row_state_of_the_table() {
    assert_eq!(row(&[], &[], "u"), Some(RowState::On), "on as running");
    assert_eq!(row(&["u"], &["u"], "u"), Some(RowState::OffByUser), "off by the user, as running");
    assert_eq!(row(&["a"], &["a"], "b"), Some(RowState::OffBecause("a".into())), "off because a part it needs is off");
    assert_eq!(row(&[], &[], "g1"), Some(RowState::OffConflict("g2".into())), "off: a group member is on");
    assert_eq!(row(&[], &["u"], "u"), Some(RowState::SwitchedOff), "switched off, still running");
    assert_eq!(row(&["u"], &[], "u"), Some(RowState::SwitchedOn), "switched on, still off");
    assert_eq!(row(&[], &["a"], "b"), Some(RowState::GoesOffWith("a".into())), "goes off with a part it needs");
}

// Break: the member that is made to go off by a switch-on is shown as switched off by the user.
// The next choices are what `switch_on` saves. A bug ("goes off because another member was switched on").
#[test]
fn a_member_that_goes_off_for_a_switched_on_group_member_says_which() {
    let c = cat();
    let running = resolve(&c, &Choices::off(&["g2"]), &Default::default());
    let next = resolve(&c, &switch_on(&c, &Choices::off(&["g2"]), "g2"), &Default::default());
    assert_eq!(row_state(&running, &next, "g1"), Some(RowState::GoesOffForMember("g2".into())));
    assert_eq!(row_state(&running, &next, "g2"), Some(RowState::SwitchedOn));
}

// Break: a part that is not in the build gets a row. A bug.
#[test]
fn a_part_not_in_the_build_has_no_row() {
    assert_eq!(row(&["ghost"], &["ghost"], "ghost"), None);
}

// Break (bug): an edited choice makes the failed part appear ready before a new launch checks it.
#[test]
fn launch_failures_keep_the_reason_and_fix_when_choices_change() {
    let cat = cat();
    let failures = failed(&["g2"]);
    let running = resolve(&cat, &Choices::all_on(), &failures);
    let next = resolve(&cat, &Choices::off(&["u"]), &failures);
    assert_eq!(row_state(&running, &next, "g2"), Some(RowState::CannotRun(missing_helper())));
    assert_eq!(row_state(&running, &next, "g1"), Some(RowState::On));
    assert_eq!(row_state(&running, &next, "u"), Some(RowState::SwitchedOff));
}
