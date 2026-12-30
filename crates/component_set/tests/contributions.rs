//! A contribution is idle while its host is off.
mod common;

use common::*;
use component_set::{Catalogue, Contribution, State};

// Break: an idle contribution is registered as live; the note "(idle: File tree is off)" is lost. A bug.
#[test]
fn a_contribution_is_idle_while_its_host_is_off_and_live_when_it_is_on() {
    let cat = Catalogue::new(vec![
        part("base"),
        part("tree").requires(&["base"]),
        part("hook").contributes_to(&["tree"]),
    ]);
    let r = resolved(&cat, &[]);
    assert_eq!(r.contribution("hook", "tree"), Some(&Contribution::Live));

    let r = resolved(&cat, &["tree"]);
    assert_eq!(state(&r, "hook"), State::On, "the contributor itself still runs");
    assert_eq!(r.contribution("hook", "tree"), Some(&Contribution::Idle("tree".into())));

    // The host is off by a cascade, not by the user: still idle.
    let r = resolved(&cat, &["base"]);
    assert_eq!(r.contribution("hook", "tree"), Some(&Contribution::Idle("tree".into())));
}

// Break: the frame, which is no part of the catalogue, counts as a host that is off. A bug.
#[test]
fn a_contribution_to_the_frame_is_never_idle() {
    let cat = Catalogue::new(vec![part("kind").contributes_to(&["frame"])]);
    let r = resolved(&cat, &[]);
    assert_eq!(r.contribution("kind", "frame"), Some(&Contribution::Live));
}
