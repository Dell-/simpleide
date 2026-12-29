//! The conformance module: what every component of the test build must pass, ours and an author's.
//! `check` is the module's entry; the tests of it and the subset test are in `conformance/tests.rs`.

use contract::points::{SettingsPages, Shortcuts};
use contract::{Component, Contributions, LaunchFacts, Start, VERSION};

use crate::frame::Helpers;

/// Checks `component` against the `build` list (the components of the test build, `component` among them): its id is
/// well formed (not empty; lowercase ASCII letters, digits and `-` only) and unique in the list; `written_for` is
/// `contract::VERSION`; every id in `requires` and `replaces` is in the list and neither forms a cycle; what
/// `start` gives (the points it contributes to) is exactly the points `contributes` declares; the shortcuts it gives
/// have no fault beside the frame's rows; the ids of its Settings pages are well formed and unique. The error is a message
/// that names the component by its `name` (and its `id` when that is not empty).
pub(crate) fn check(component: &Component, build: &[Component]) -> Result<(), String> {
    let helpers = tempfile::tempdir().map_err(|error| format!("{}: cannot create helper directory: {error}", component.name))?;
    check_with_facts(component, build, &Helpers(helpers.path().to_path_buf()))
}

/// Check with test-provided helper facts.
pub(crate) fn check_with_facts(component: &Component, build: &[Component], facts: &dyn LaunchFacts) -> Result<(), String> {
    let who = if component.id.is_empty() { component.name.to_string() } else { format!("{} ({})", component.name, component.id) };
    let fault = |what: String| Err(format!("{who}: {what}"));
    let id = component.id;
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
        return fault(format!("the id {id:?} is not well formed (lowercase letters, digits and '-', not empty)"));
    }
    if build.iter().filter(|other| other.id == id).count() != 1 {
        return fault("the id is not unique in the build".into());
    }
    if component.written_for != VERSION {
        return fault(format!("written for contract version {}, the build has {VERSION}", component.written_for));
    }
    for known in component.requires.iter().chain(component.replaces.as_slice()) {
        if !build.iter().any(|other| other.id == *known) {
            return fault(format!("names {known:?}, which is not in the build"));
        }
    }
    if leads_back(id, component.requires, build, |other| other.requires, &mut vec![id]) {
        return fault("requires itself through a cycle".into());
    }
    if leads_back(id, component.replaces.as_slice(), build, |other| other.replaces.as_slice(), &mut vec![id]) {
        return fault("replaces itself through a cycle".into());
    }
    if let Some(check) = component.can_run
        && let Err(failure) = check(facts)
    {
        return fault(format!("cannot run: {}. {}", failure.reason.trim_end_matches('.'), failure.fix));
    }
    let mut given = Start::new();
    (component.start)(&mut given);
    let given = given.into_contributions();
    let points: Vec<_> = given.iter().map(|(point, _)| *point).collect();
    let given_values = Contributions::new(given);
    for point in &points {
        if !component.contributes.iter().any(|declared| declared.point == *point) {
            return fault(format!("gives to {}/{} in start without declaring it", point.host, point.name));
        }
    }
    for declared in component.contributes {
        if !points.contains(&declared.point) {
            return fault(format!("declares {}/{} but start does not give to it", declared.point.host, declared.point.name));
        }
    }
    let faults = ::frame::test_support::shortcut_faults(given_values.of::<Shortcuts>());
    if !faults.is_empty() {
        return fault(format!("its shortcuts have faults: {}", faults.join("; ")));
    }
    let ids = |given: &Contributions| -> Vec<&'static str> {
        given.of::<SettingsPages>().iter().map(|page| page.id).collect()
    };
    let own = ids(&given_values);
    // The frame's own page is Keyboard Shortcuts.
    let mut known = own.clone();
    known.push("shortcuts");
    for other in build.iter().filter(|other| !own.is_empty() && other.id != id) {
        let mut given = Start::new();
        (other.start)(&mut given);
        known.extend(ids(&Contributions::new(given.into_contributions())));
    }
    for page in own {
        if page.is_empty() || !page.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
            return fault(format!("the id {page:?} of its Settings page is not well formed"));
        }
        if known.iter().filter(|other| **other == page).count() != 1 {
            return fault(format!("the id {page:?} of its Settings page is not unique"));
        }
    }
    Ok(())
}

/// Whether following `edges` (the ids a component requires, or the one it replaces) from `first` leads back to
/// `target`; `path` holds the ids on the way.
fn leads_back(
    target: &str,
    first: &[&'static str],
    build: &[Component],
    edges: fn(&Component) -> &[&'static str],
    path: &mut Vec<&'static str>,
) -> bool {
    for next in first {
        if *next == target {
            return true;
        }
        if path.contains(next) {
            continue;
        }
        path.push(next);
        let deeper = build.iter().find(|other| other.id == *next).is_some_and(|other| leads_back(target, edges(other), build, edges, path));
        path.pop();
        if deeper {
            return true;
        }
    }
    false
}

mod tests;
