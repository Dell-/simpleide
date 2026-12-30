//! The catalogue checks, each message naming both components.
mod common;

use common::*;
use component_set::{Catalogue, Part};

fn msg(parts: Vec<Part>) -> String {
    Catalogue::new(parts).check().expect_err("the catalogue is invalid").to_string()
}

// Both the component and the other id (or its name) must be in the message.
fn names(m: &str, id: &str, name: &str) -> bool {
    m.contains(id) || m.contains(name)
}

// Break: a valid catalogue is refused. A bug.
#[test]
fn a_valid_catalogue_passes() {
    assert_eq!(chain().check(), Ok(()));
    let g = Catalogue::new(vec![part("a"), part("z").replaces(&["a"])]);
    assert_eq!(g.check(), Ok(()));
}

// Break: the message names one of the two components with the same id. A bug.
#[test]
fn a_duplicate_id_names_both_components() {
    let m = msg(vec![Part::new("dup-id", "Alpha"), Part::new("other", "Other"), Part::new("dup-id", "Beta")]);
    assert!(m.contains("dup-id") && m.contains("Alpha") && m.contains("Beta"), "{m}");
}

// Break: the message names the part but not the id it needs, or the reverse. A bug.
#[test]
fn an_unknown_required_id_names_the_part_and_the_id() {
    let m = msg(vec![part("needs-x").requires(&["ghost-id"])]);
    assert!(names(&m, "needs-x", "NEEDS-X") && m.contains("ghost-id"), "{m}");
}

#[test]
fn an_unknown_replaced_id_names_the_part_and_the_id() {
    let m = msg(vec![part("repl-x").replaces(&["ghost-id"])]);
    assert!(names(&m, "repl-x", "REPL-X") && m.contains("ghost-id"), "{m}");
}

// Break: a cycle is accepted (resolution would never settle), or the message names one member. A bug.
#[test]
fn a_cycle_names_the_components_in_it() {
    let m = msg(vec![part("x-one").requires(&["x-two"]), part("x-two").requires(&["x-one"]), part("free")]);
    assert!(names(&m, "x-one", "X-ONE") && names(&m, "x-two", "X-TWO"), "{m}");
}

// Breaks (bug): a part is asked before the replacement that answers its requirement, so a second notice can come.
#[test]
fn a_part_is_asked_after_every_part_that_can_answer_its_requirements() {
    let catalogue = Catalogue::new(vec![
        part("host").requires(&["term"]),
        part("other-term").replaces(&["term"]).requires(&["zsh"]),
        part("term"),
        part("zsh"),
    ]);
    assert_eq!(catalogue.launch_order(), ["term", "zsh", "other-term", "host"]);
}

// Breaks (bug): a replacement that needs what needs the part it replaces, which the checks allow, hangs the launch.
#[test]
fn a_loop_through_a_replacement_still_lists_every_part_once() {
    let catalogue = Catalogue::new(vec![
        part("a-user").requires(&["base"]),
        part("base"),
        part("own-base").replaces(&["base"]).requires(&["a-user"]),
    ]);
    assert_eq!(catalogue.check(), Ok(()));
    let mut order = catalogue.launch_order();
    order.sort_unstable();
    assert_eq!(order, ["a-user", "base", "own-base"]);
}
