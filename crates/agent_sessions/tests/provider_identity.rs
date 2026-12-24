use std::collections::HashSet;
use std::path::{Component, Path};

use agent_sessions::{Capabilities, SessionAction, SessionKey, SessionState};

// Removing the provider from equality or encoding makes two providers share a stored thread. Bug.
#[test]
fn equal_native_ids_keep_distinct_keys_and_storage_names() {
    let id = "foreign../nested\\with:spaces and \u{3bb}";
    let first = SessionKey::new("fixture-a", id);
    let second = SessionKey::new("fixture-b", id);

    assert_eq!(HashSet::from([first.clone(), second.clone()]).len(), 2);
    assert_ne!(first.storage_name(), second.storage_name());
    for key in [first, second] {
        let name = key.storage_name();
        assert!(name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')));
        assert!(matches!(Path::new(&name).components().collect::<Vec<_>>().as_slice(), [Component::Normal(_)]));
        let decoded = SessionKey::from_storage_name(&name).expect("valid storage name");
        assert_eq!(decoded.provider(), key.provider());
        assert_eq!(decoded.native(), id);
    }
    assert!(SessionKey::from_storage_name("../foreign").is_none());
}

// Treating unknown liveness as ended/idle or capability flags as advisory lets unsafe actions through. Bug.
#[test]
fn state_and_capability_are_both_required_for_an_action() {
    use SessionAction::{Delete, Resume, Send};
    use SessionState::{Ended, Idle, Unknown, Working};

    let supported = Capabilities { resume: true, send: true, delete: true };
    for action in [Delete, Resume, Send] {
        assert!(!supported.permits(action, Unknown), "{action:?}: liveness is unknown");
        assert!(!Capabilities::default().permits(action, Ended));
        assert!(!Capabilities::default().permits(action, Idle));
    }
    assert!(supported.permits(Delete, Ended));
    assert!(supported.permits(Resume, Ended));
    assert!(supported.permits(Send, Idle));
    assert!(!supported.permits(Resume, Working));
    assert!(!supported.permits(Delete, Working));
    assert!(!supported.permits(Send, Ended));
}
