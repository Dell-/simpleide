//! The headless provider boundary uses injected fixture roots and never launches an agent.
mod common;

use std::cell::Cell;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

use agent_sessions::{ConversationEntry, DeleteError, ProcessStart, SessionKey, SessionProvider, SessionState};
use claude_code::adapter::ClaudeAdapter;
use claude_code::home::ClaudeHome;
use common::{
    DENIED, FIRST, FIRST_SECS, LAST, World, assistant_line, copy_fixture_home, registry_json, title_line, user_line,
    write_session_file, write_sparse,
};

fn key(id: &str) -> SessionKey {
    SessionKey::new("claude_code", id)
}

fn adapter<'a>(world: &World, start: &'a dyn Fn(u32) -> ProcessStart) -> ClaudeAdapter<'a> {
    ClaudeAdapter::new(world.home.clone(), world.app.clone(), start)
}

// Ignoring the retained records' folder or timestamps brings a neighboring project's session into Home. Bug.
#[test]
fn normalized_listing_uses_fixture_metadata_and_real_folder_boundaries() {
    let world = World::new(false);
    let dir = world.home.dir().join("projects/-p-side");
    fs::create_dir(&dir).unwrap();
    let sub = common::uuid_of('c');
    let neighbor = common::uuid_of('d');
    fs::write(
        dir.join(format!("{sub}.jsonl")),
        user_line(&sub, FIRST, "/p/side", "initial") + &title_line(&sub, "Chosen title"),
    )
    .unwrap();
    fs::write(dir.join(format!("{neighbor}.jsonl")), user_line(&neighbor, FIRST, "/p-side", "neighbor")).unwrap();

    let listing = adapter(&world, &|_| ProcessStart::Missing).list(&world.folder);
    let card = listing.sessions.iter().find(|card| card.key == key(&sub)).expect("visible subfolder session");
    assert_eq!(card.folder, Path::new("/p/side"));
    assert_eq!(card.title.as_deref(), Some("Chosen title"));
    assert_eq!(card.first, Some(UNIX_EPOCH + Duration::from_secs(FIRST_SECS)));
    assert!(listing.sessions.iter().all(|card| card.key != key(&neighbor)));
}

// Matching only the PID marks a retained session live when the PID has been reused. Bug.
#[test]
fn observation_rejects_reused_pid_and_keeps_unknown_telemetry_unknown() {
    let world = World::new(false);
    write_session_file(&world.home, "8.json", &registry_json(8, &world.session, r#","status":"busy""#));
    let evidence = Cell::new(ProcessStart::Known(100000));
    let get_start = |pid| if pid == 8 { evidence.get() } else { ProcessStart::Missing };
    let provider = adapter(&world, &get_start);
    let selected = key(&world.session);

    let observation = provider.observe(&world.folder, &selected);
    assert_eq!(observation.state, SessionState::Working);
    assert_eq!(observation.pid, Some(8));

    evidence.set(ProcessStart::Known(99999));
    let observation = provider.observe(&world.folder, &selected);
    assert_eq!(observation.state, SessionState::Ended);
    assert_eq!(observation.pid, None);

    evidence.set(ProcessStart::Unknown);
    let observation = provider.observe(&world.folder, &selected);
    assert_eq!(observation.state, SessionState::Unknown);
    assert_eq!(observation.pid, None);
}

// Returning the whole transcript from tail, retaining incomplete lines, or losing the append cursor breaks paging. Bug.
#[test]
fn conversation_preserves_the_page_boundary_and_follows_only_completed_rows() {
    let world = World::new(false);
    let path = world.home.dir().join(format!("projects/-p/{}.jsonl", world.session));
    let head = user_line(&world.session, FIRST, "/p", "First page");
    let tail = assistant_line(&world.session, LAST, "/p", "Latest reply");
    write_sparse(&path, &head, &tail, 5 * 1024 * 1024);
    let provider = adapter(&world, &|_| ProcessStart::Missing);
    let mut reader = provider.conversation(&world.folder, &key(&world.session)).unwrap();

    assert!(
        matches!(reader.tail().unwrap().entries.as_slice(), [ConversationEntry::Reply { text, .. }] if text == "Latest reply")
    );
    assert!(
        matches!(reader.before().unwrap().entries.as_slice(), [ConversationEntry::Message { text, .. }] if text == "First page")
    );
    assert!(reader.before().unwrap().entries.is_empty());

    let appended = assistant_line(&world.session, LAST, "/p", "Appended");
    let mut file = OpenOptions::new().append(true).open(path).unwrap();
    file.write_all(appended.trim_end().as_bytes()).unwrap();
    assert!(reader.follow().unwrap().entries.is_empty());
    file.write_all(b"\n").unwrap();
    assert!(
        matches!(reader.follow().unwrap().entries.as_slice(), [ConversationEntry::Reply { text, .. }] if text == "Appended")
    );
    assert!(reader.follow().unwrap().entries.is_empty());
}

// A reusable byte offset without source identity can fetch a different session or a replacement file. Bug.
#[cfg(unix)]
#[test]
fn a_lazy_detail_only_reads_its_original_transcript() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path().join("fixture");
    let home: ClaudeHome = copy_fixture_home("2.1.346", &root);
    let provider = ClaudeAdapter::new(home, scratch.path().join("app"), &|_| ProcessStart::Missing);
    let id = DENIED.strip_suffix(".jsonl").unwrap();
    let mut reader = provider.conversation(Path::new("/p"), &key(id)).unwrap();
    let page = reader.tail().unwrap();
    let token = page
        .entries
        .iter()
        .find_map(|entry| match entry {
            ConversationEntry::Tool { verb, detail, .. } if verb == "Write" => detail.as_deref(),
            _ => None,
        })
        .expect("fixture tool result is available lazily");
    assert!(
        reader.detail(token).unwrap().contains("User rejected tool use")
            || reader.detail(token).unwrap().contains("tool use was rejected")
    );

    let other_id = common::ONE_PROMPT.strip_suffix(".jsonl").unwrap();
    let mut other = provider.conversation(Path::new("/p"), &key(other_id)).unwrap();
    other.tail().unwrap();
    assert!(other.detail(token).is_err());

    let original = root.join("projects/-p").join(DENIED);
    let replacement = original.with_extension("next");
    fs::copy(&original, &replacement).unwrap();
    fs::rename(&replacement, &original).unwrap();
    assert!(reader.detail(token).is_err());
    assert!(reader.follow().unwrap().restarted);
}

// Passing only the native UUID, or relying on a prior ended observation, can delete a live or foreign session. Bug.
#[test]
fn confirmed_delete_rejects_foreign_key_and_rechecks_liveness() {
    let world = World::new(true);
    let get_start = |pid| if pid == 8 { ProcessStart::Known(100000) } else { ProcessStart::Missing };
    let provider = adapter(&world, &get_start);
    let foreign = SessionKey::new("fixture-other", &world.session);
    let before = world.snapshot();
    assert!(provider.forget_confirmed(&world.folder, &foreign).is_err());
    assert_eq!(world.snapshot(), before);
    assert_eq!(provider.observe(&world.folder, &key(&world.session)).state, SessionState::Ended);

    write_session_file(&world.home, "8.json", &registry_json(8, &world.session, r#","status":"busy""#));
    let before = world.snapshot();
    assert!(matches!(
        provider.forget_confirmed(&world.folder, &key(&world.session)),
        Err(DeleteError::StateChanged(SessionState::Working))
    ));
    assert_eq!(world.snapshot(), before);
}

// Removing the session's own rows through the shared interface must never clear another provider's local state. Bug.
#[test]
fn confirmed_ended_delete_only_removes_owned_rows_and_legacy_claude_data() {
    let world = World::new(true);
    let other = world.app.join("other-provider");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join(&world.session), "other provider thread").unwrap();
    let before = world.snapshot();

    adapter(&world, &|_| ProcessStart::Missing).forget_confirmed(&world.folder, &key(&world.session)).unwrap();

    assert_eq!(world.snapshot(), world.without_session(before, true));
}

// Reporting success or dropping the path of a failed legacy deletion hides data from a retry. Bug.
#[test]
fn partial_delete_reports_the_failed_path_and_preserves_remaining_files() {
    let world = World::new(true);
    let (_, app_paths, _) = common::session_files(&world.session);
    let failed_path = world.app.join(&app_paths[0]);
    fs::remove_file(&failed_path).unwrap();
    fs::create_dir(&failed_path).unwrap();
    fs::write(failed_path.join("keep"), "removal blocked").unwrap();
    let pending_lock = world.app.join(&app_paths[1]);

    let Err(DeleteError::Partial { remaining, reason }) =
        adapter(&world, &|_| ProcessStart::Missing).forget_confirmed(&world.folder, &key(&world.session))
    else {
        panic!("a failed removal must report remaining session files");
    };
    assert!(remaining.contains(&failed_path));
    assert!(!reason.is_empty());
    assert_eq!(fs::read_to_string(failed_path.join("keep")).unwrap(), "removal blocked");
    assert!(!pending_lock.exists() || remaining.contains(&pending_lock));
}

// Following a linked parent would delete the selected UUID from a different directory. Bug.
#[cfg(unix)]
#[test]
fn deleting_a_session_never_enters_a_linked_parent() {
    use std::os::unix::fs::symlink;
    let world = World::new(false);
    let history = world.home.dir().join("file-history");
    let external = world._tmp.path().join("outside");
    fs::rename(&history, &external).unwrap();
    symlink(&external, &history).unwrap();
    let before = common::snapshot(&external);
    let _ = adapter(&world, &|_| ProcessStart::Missing).forget_confirmed(&world.folder, &key(&world.session));
    assert_eq!(common::snapshot(&external), before);
    assert!(history.symlink_metadata().unwrap().is_symlink());
}
