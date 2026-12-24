#![cfg(unix)]

mod common;

use common::v;
use update::{Build, Scan, ScanProblem, Stamp, UpdateState, Updates};

fn build(version: &str) -> Build {
    Build {
        version: v(version),
        commit: None,
        published: None,
        notes: vec![],
        binary: format!("/u/simple-ide-{version}").into(),
        manifest: format!("/u/simple-ide-{version}.manifest").into(),
    }
}

fn state_of(own: &str, installed: Option<&str>, newest: Option<&str>) -> UpdateState {
    let mut updates = Updates::new(v(own));
    updates.take(Scan { installed: installed.map(v), newest: newest.map(build), problems: vec![] });
    updates.state().clone()
}

#[test]
fn the_table_of_states() {
    use UpdateState::{Current, RestartWaiting, Waiting};
    assert_eq!(state_of("0.2.0", None, None), Current);
    assert_eq!(state_of("0.2.0", Some("0.2.0"), Some("0.2.0")), Current);
    assert_eq!(state_of("0.2.0", Some("0.2.0"), Some("0.1.0")), Current);
    assert_eq!(state_of("0.2.0", Some("0.2.0"), Some("0.3.0")), Waiting(build("0.3.0")));
    assert_eq!(state_of("0.2.0", None, Some("0.3.0")), Waiting(build("0.3.0")));
    assert_eq!(state_of("0.2.0", Some("0.3.0"), None), RestartWaiting(v("0.3.0")));
    assert_eq!(state_of("0.2.0", Some("0.3.0"), Some("0.3.0")), RestartWaiting(v("0.3.0")));
    assert_eq!(state_of("0.2.0", Some("0.3.0"), Some("0.4.0")), Waiting(build("0.4.0")));
    assert_eq!(state_of("0.2.0", Some("0.3.0"), Some("0.2.5")), RestartWaiting(v("0.3.0")));
    assert_eq!(state_of("0.2.0", Some("0.1.0"), None), Current);
}

#[test]
fn a_new_state_is_reported_once() {
    let mut updates = Updates::new(v("0.2.0"));
    let scan = Scan { installed: None, newest: Some(build("0.3.0")), problems: vec![] };
    assert!(updates.take(scan.clone()).state_changed);
    assert!(!updates.take(scan).state_changed);
    assert!(updates.take(Scan::default()).state_changed);
    assert_eq!(updates.state(), &UpdateState::Current);
}

fn unreadable(len: u64) -> ScanProblem {
    ScanProblem::Unreadable { path: "/u/a.manifest".into(), reason: "bad".into(), stamp: Stamp { len, modified: None } }
}

#[test]
fn an_unreadable_manifest_is_reported_once_and_again_when_it_changes() {
    let mut updates = Updates::new(v("0.2.0"));
    let with = |p: ScanProblem| Scan { installed: None, newest: None, problems: vec![p] };
    assert_eq!(updates.take(with(unreadable(10))).newly_unreadable, vec![unreadable(10)]);
    assert!(updates.take(with(unreadable(10))).newly_unreadable.is_empty());
    assert_eq!(updates.take(with(unreadable(11))).newly_unreadable, vec![unreadable(11)]);
}

#[test]
fn an_incomplete_build_is_never_reported_as_unreadable() {
    let mut updates = Updates::new(v("0.2.0"));
    let problem = ScanProblem::Incomplete { path: "/u/a.manifest".into(), reason: "no binary".into() };
    let change = updates.take(Scan { installed: None, newest: None, problems: vec![problem] });
    assert!(change.newly_unreadable.is_empty());
    assert!(!change.state_changed);
}
