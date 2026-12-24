//! Shared fixtures: small catalogues written out in full, so every expected value in a test is a literal.
#![allow(dead_code)]

use component_set::{CannotRun, Catalogue, Choices, Failures, Part, Resolution, State, resolve};

/// The part's name is its id in capitals, so a message that names a component can be told from one that names an id.
pub fn part(id: &str) -> Part {
    Part::new(id, &id.to_uppercase())
}

/// `a`; `b` needs `a`; `c` needs `b`.
pub fn chain() -> Catalogue {
    Catalogue::new(vec![part("a"), part("b").requires(&["a"]), part("c").requires(&["b"])])
}

pub fn state(r: &Resolution, id: &str) -> State {
    r.state(id).unwrap_or_else(|| panic!("no state for {id}")).clone()
}

pub fn resolved(cat: &Catalogue, off: &[&str]) -> Resolution {
    resolve(cat, &Choices::off(off), &Default::default())
}

pub fn because(id: &str) -> State {
    State::OffBecause(id.to_string())
}

pub fn conflict(id: &str) -> State {
    State::OffConflict(id.to_string())
}

pub fn missing_helper() -> CannotRun {
    CannotRun { reason: "its helper is missing".into(), fix: "Install the helper, then restart.".into() }
}

pub fn failed(ids: &[&str]) -> Failures {
    ids.iter().map(|id| ((*id).into(), missing_helper())).collect()
}
