//! An observed transcript can disappear or be rebound between provider operations.
#![cfg(unix)]

mod common;

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use agent_sessions::{ConversationEntry, DeleteError, ProcessStart, SessionKey, SessionProvider, SessionState};
use claude_code::adapter::ClaudeAdapter;
use common::{DENIED, LAST, World, copy_fixture_home, user_line};

fn key(id: &str) -> SessionKey {
    SessionKey::new("claude_code", id)
}

fn provider(world: &World) -> ClaudeAdapter<'_> {
    ClaudeAdapter::new(world.home.clone(), world.app.clone(), &|_| ProcessStart::Missing)
}

fn transcript(world: &World) -> std::path::PathBuf {
    world.home.dir().join(format!("projects/-p/{}.jsonl", world.session))
}

fn replace(path: &Path, id: &str, folder: &str, text: &str) {
    let replacement = path.with_extension("replacement");
    fs::write(&replacement, user_line(id, LAST, folder, text)).unwrap();
    fs::rename(replacement, path).unwrap();
}

// Trusting only a regular file at a cached path marks the old project's session ended after a foreign replacement. Bug.
#[test]
fn observing_a_listed_session_revalidates_a_changed_regular_transcript() {
    let world = World::new(false);
    let provider = provider(&world);
    let selected = key(&world.session);
    assert!(provider.list(&world.folder).sessions.iter().any(|row| row.key == selected));

    replace(&transcript(&world), &world.session, "/outside-project", "foreign prompt");

    assert_eq!(provider.observe(&world.folder, &selected).state, SessionState::Unknown);
}

// Testing only the final file's type ignores a changed parent and accepts evidence from outside the provider store. Bug.
#[test]
fn observing_a_listed_session_rejects_a_linked_ancestor() {
    let world = World::new(false);
    let provider = provider(&world);
    let selected = key(&world.session);
    assert!(provider.list(&world.folder).sessions.iter().any(|row| row.key == selected));

    let projects = world.home.dir().join("projects");
    let outside = world._tmp.path().join("external-projects");
    fs::rename(&projects, &outside).unwrap();
    symlink(outside, projects).unwrap();

    assert_eq!(provider.observe(&world.folder, &selected).state, SessionState::Unknown);
}

// Accepting any replacement in an already-open reader shows another project's records in the old session. Bug.
#[test]
fn an_open_reader_rejects_a_regular_replacement_from_another_project() {
    let world = World::new(false);
    let provider = provider(&world);
    let mut reader = provider.conversation(&world.folder, &key(&world.session)).unwrap();
    assert!(!reader.tail().unwrap().entries.is_empty());

    replace(&transcript(&world), &world.session, "/outside-project", "foreign prompt");

    let follow_refused = reader.follow().is_err();
    let tail_refused = reader.tail().is_err();
    assert_eq!((follow_refused, tail_refused), (true, true), "follow and tail must both refuse the changed source");
}

// An inode check alone accepts a redirected path if the old target was moved and the old path is now a symlink. Bug.
#[test]
fn an_open_readers_lazy_detail_and_follow_reject_a_linked_ancestor() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path().join("fixture");
    let home = copy_fixture_home("2.1.346", &root);
    let provider = ClaudeAdapter::new(home, scratch.path().join("app"), &|_| ProcessStart::Missing);
    let mut reader = provider.conversation(Path::new("/p"), &key(DENIED.strip_suffix(".jsonl").unwrap())).unwrap();
    let page = reader.tail().unwrap();
    let token = page
        .entries
        .iter()
        .find_map(|record| match record {
            ConversationEntry::Tool { detail: Some(token), .. } => Some(token),
            _ => None,
        })
        .expect("fixture includes a tool detail");
    assert!(reader.detail(token).is_ok());

    let projects = root.join("projects");
    let outside = scratch.path().join("external-projects");
    fs::rename(&projects, &outside).unwrap();
    symlink(outside, projects).unwrap();

    let detail_refused = reader.detail(token).is_err();
    let follow_refused = reader.follow().is_err();
    assert_eq!((detail_refused, follow_refused), (true, true), "detail and follow must refuse a linked ancestor");
}

// Refusing every replaced file would end a session that goes on after a restart. Bug.
#[test]
fn an_owned_same_session_replacement_can_be_followed() {
    let world = World::new(false);
    let provider = provider(&world);
    let mut reader = provider.conversation(&world.folder, &key(&world.session)).unwrap();
    assert!(matches!(
        reader.tail().unwrap().entries.as_slice(),
        [ConversationEntry::Message { text, .. }] if text == "hello"
    ));

    replace(&transcript(&world), &world.session, "/p", "replacement owned by this session");

    let fresh = reader.follow().unwrap();
    assert!(fresh.restarted);
    assert!(matches!(
        fresh.entries.as_slice(),
        [ConversationEntry::Message { text, .. }] if text == "replacement owned by this session"
    ));
}

// Treating a dangling sessions link as an empty registry permits deletion despite unverified liveness. Bug.
#[test]
fn a_dangling_registry_link_blocks_confirmed_delete_without_writing_either_store() {
    let world = World::new(true);
    let registry = world.home.dir().join("sessions");
    fs::rename(&registry, world._tmp.path().join("retained-registry")).unwrap();
    symlink(world._tmp.path().join("missing"), &registry).unwrap();

    let before = world.snapshot();
    let result = provider(&world).forget_confirmed(&world.folder, &key(&world.session));

    assert_eq!((result, world.snapshot()), (Err(DeleteError::StateChanged(SessionState::Unknown)), before));
}

// Rejecting a genuinely absent registry would prevent deleting known retained sessions on a fresh install. Bug.
#[test]
fn a_genuinely_missing_registry_allows_confirmed_deletion_of_an_owned_ended_session() {
    let world = World::new(true);
    fs::rename(world.home.dir().join("sessions"), world._tmp.path().join("retained-registry")).unwrap();
    let provider = provider(&world);
    let before = world.snapshot();

    provider.forget_confirmed(&world.folder, &key(&world.session)).unwrap();

    assert_eq!(world.snapshot(), world.without_session(before, true));
}

// A matching filename and working directory do not make a replacement's advertised foreign session ID ours. Bug.
#[test]
fn an_open_reader_rejects_a_replacement_with_a_foreign_native_id_in_the_same_folder() {
    let world = World::new(false);
    let provider = provider(&world);
    let mut reader = provider.conversation(&world.folder, &key(&world.session)).unwrap();
    assert!(!reader.tail().unwrap().entries.is_empty());

    replace(&transcript(&world), &world.other, "/p", "prompt from another native session");

    assert!(reader.follow().is_err(), "a foreign session ID cannot replace the open session");
}
