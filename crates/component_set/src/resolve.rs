//! The resolution: per part `On`, `OffByUser`, `CannotRun`, `OffBecause`, `OffConflict`; per contribution `Live` or `Idle`;
//! the cascade question and the row states.

use std::collections::BTreeMap;

use crate::{Catalogue, Choices, Part};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CannotRun {
    pub reason: String,
    pub fix: String,
}

pub type Failures = BTreeMap<String, CannotRun>;

/// What the choices leave of one part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    On,
    OffByUser,
    CannotRun(CannotRun),
    /// The first required id that is off: the direct cause, not the root of a chain.
    OffBecause(String),
    /// The running member of the part's one-of group.
    OffConflict(String),
}

/// What the choices leave of one contribution of a part that is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Contribution {
    Live,
    /// The host (its id) is off.
    Idle(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolution {
    states: Vec<(String, State)>,
    contributions: Vec<(String, String, Contribution)>,
    /// Per part (as `states`): the other members of its one-of group.
    mates: Vec<Vec<String>>,
}

impl Resolution {
    /// The state of a part; `None` for an id the catalogue does not have.
    pub fn state(&self, id: &str) -> Option<&State> {
        self.states.iter().find(|(i, _)| i == id).map(|(_, s)| s)
    }

    pub fn is_on(&self, id: &str) -> bool {
        self.state(id) == Some(&State::On)
    }

    /// The contribution of `part` to `host`; `None` when the part is off or makes no such contribution.
    pub fn contribution(&self, part: &str, host: &str) -> Option<&Contribution> {
        self.contributions.iter().find(|(p, h, _)| p == part && h == host).map(|(_, _, c)| c)
    }

    /// The other members of the part's one-of group.
    fn mates(&self, id: &str) -> &[String] {
        self.states.iter().position(|(i, _)| i == id).map_or(&[], |i| &self.mates[i])
    }

    /// Every part of the catalogue, in the catalogue's order, with its state.
    pub fn states(&self) -> &[(String, State)] {
        &self.states
    }
}

pub fn resolve(catalogue: &Catalogue, choices: &Choices, failures: &Failures) -> Resolution {
    let parts = catalogue.parts();
    let groups = catalogue.groups();
    let availability: Vec<State> = parts
        .iter()
        .map(|part| {
            if choices.is_off(&part.id) {
                State::OffByUser
            } else if let Some(failure) = failures.get(&part.id) {
                State::CannotRun(failure.clone())
            } else {
                State::On
            }
        })
        .collect();
    // A part off for a requirement can free a group seat, and the other way round.
    let mut states = availability.clone();
    for _ in 0..=parts.len() {
        let next = settle(parts, &availability, &groups, &states);
        if next == states {
            break;
        }
        states = next;
    }
    let mut contributions = Vec::new();
    for (part, state) in parts.iter().zip(&states) {
        if *state != State::On {
            continue;
        }
        for host in &part.contributes_to {
            let contribution = if host == FRAME || runs(parts, &states, host) {
                Contribution::Live
            } else {
                Contribution::Idle(host.clone())
            };
            contributions.push((part.id.clone(), host.clone(), contribution));
        }
    }
    let mates = groups
        .iter()
        .enumerate()
        .map(|(i, g)| g.iter().filter(|&&j| j != i).map(|&j| parts[j].id.clone()).collect())
        .collect();
    let states = parts.iter().map(|p| p.id.clone()).zip(states).collect();
    Resolution { states, contributions, mates }
}

/// The host id of the points of the window itself, which is no part and never off.
const FRAME: &str = "frame";

/// Whether `id` runs: it is on, or a part that replaces it is on (the replaced part does not stand in for its
/// replacement). One rule for requirements and for contribution hosts.
fn runs(parts: &[Part], states: &[State], id: &str) -> bool {
    parts.iter().zip(states).any(|(q, s)| *s == State::On && (q.id == id || q.replaces.iter().any(|r| r == id)))
}

/// One round: launch availability and the requirements against `previous`, then one runner per one-of group.
fn settle(parts: &[Part], availability: &[State], groups: &[Vec<usize>], previous: &[State]) -> Vec<State> {
    let candidates: Vec<State> = parts
        .iter()
        .zip(availability)
        .map(|(part, available)| {
            if *available != State::On {
                return available.clone();
            }
            let off_need = part.requires.iter().find(|r| !runs(parts, previous, r));
            match off_need {
                Some(need) => State::OffBecause(need.clone()),
                None => State::On,
            }
        })
        .collect();
    let mut states = candidates.clone();
    for (i, group) in groups.iter().enumerate() {
        if candidates[i] != State::On {
            continue;
        }
        // The replacement first, then id order.
        let runner = group
            .iter()
            .filter(|&&j| candidates[j] == State::On)
            .min_by_key(|&&j| (parts[j].replaces.is_empty(), &parts[j].id))
            .copied()
            .unwrap_or(i);
        if runner != i {
            states[i] = State::OffConflict(parts[runner].id.clone());
        }
    }
    states
}

/// A part that goes off if the asked one is switched off, with the direct cause.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dependent {
    pub id: String,
    /// The id this part needs (the asked id, or a part before it in the chain).
    pub cause: String,
}

/// The parts that are on now and go off with `id`: the whole chain, each with its direct cause.
pub fn goes_off_with(catalogue: &Catalogue, choices: &Choices, failures: &Failures, id: &str) -> Vec<Dependent> {
    let before = resolve(catalogue, choices, failures);
    let mut asked = choices.clone();
    asked.set_off(id);
    let after = resolve(catalogue, &asked, failures);
    let mut chain = Vec::new();
    for (part, state) in after.states() {
        let cause = match state {
            State::OffBecause(cause) | State::OffConflict(cause) if before.is_on(part) => cause,
            _ => continue,
        };
        chain.push(Dependent { id: part.clone(), cause: cause.clone() });
    }
    chain
}

/// The choices to save when `id` is switched on: its off line removed and every other member of its one-of group
/// that is on switched off (the radio rule).
pub fn switch_on(catalogue: &Catalogue, choices: &Choices, id: &str) -> Choices {
    let mut saved = choices.clone();
    saved.set_on(id);
    let Some(index) = catalogue.index(id) else {
        return saved;
    };
    for &member in &catalogue.groups()[index] {
        let other = &catalogue.parts()[member].id;
        if other != id {
            saved.set_off(other);
        }
    }
    saved
}

/// The row of the Components window: the running resolution against the resolution of the file as just read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowState {
    /// On now, on after the restart.
    On,
    /// Off now (by the user), off after the restart.
    OffByUser,
    CannotRun(CannotRun),
    /// Off now because a part it needs is off.
    OffBecause(String),
    /// Off now because it conflicts with a group member that is on.
    OffConflict(String),
    /// On now, switched off by the user: off after the restart.
    SwitchedOff,
    /// Off now, switched on by the user: on after the restart.
    SwitchedOn,
    /// On now, goes off after the restart with the part it needs (the id).
    GoesOffWith(String),
    /// On now, goes off after the restart because another member of its group (the id) was switched on.
    GoesOffForMember(String),
}

/// `None` for a part that is in neither resolution (not in the build: no row).
pub fn row_state(running: &Resolution, next: &Resolution, id: &str) -> Option<RowState> {
    let (now, later) = (running.state(id)?, next.state(id)?);
    Some(match (now, later) {
        (State::On, State::On) => RowState::On,
        // `switch_on` saves the other running member off: that is the member's cause, not a switch of the user's own.
        (State::On, State::OffByUser) => match running.mates(id).iter().find(|m| !running.is_on(m) && next.is_on(m)) {
            Some(member) => RowState::GoesOffForMember(member.clone()),
            None => RowState::SwitchedOff,
        },
        (State::On, State::OffBecause(cause)) => RowState::GoesOffWith(cause.clone()),
        (State::On, State::OffConflict(member)) => RowState::GoesOffForMember(member.clone()),
        (_, State::On) => RowState::SwitchedOn,
        (_, State::OffByUser) => RowState::OffByUser,
        (_, State::OffBecause(cause)) => RowState::OffBecause(cause.clone()),
        (_, State::CannotRun(failure)) => RowState::CannotRun(failure.clone()),
        (_, State::OffConflict(member)) => RowState::OffConflict(member.clone()),
    })
}
