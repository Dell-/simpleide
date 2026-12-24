use std::fs::{self, OpenOptions};
use std::io::Write;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use agent_sessions::{
    ConversationEntry, ConversationReader, DeleteError, SessionAction, SessionKey, SessionProvider, SessionState,
};
use codex::{CodexProvider, ResumeEvidence, ResumeRequest};
use tempfile::TempDir;

const A: &str = "00000000-0000-4000-8000-000000000001";
const B: &str = "00000000-0000-4000-8000-000000000002";
const CHILD: &str = "00000000-0000-4000-8000-000000000003";
const OTHER: &str = "00000000-0000-4000-8000-000000000005";
const LEGACY: &str = include_str!("fixtures/legacy.jsonl");
const PAGED: &str = include_str!("fixtures/paged.jsonl");
const NAMES: &str = include_str!("fixtures/names.jsonl");

fn key(native: &str) -> SessionKey {
    SessionKey::new("codex", native)
}

struct Home {
    _temp: TempDir,
    root: PathBuf,
    a: PathBuf,
    b: PathBuf,
    names: PathBuf,
}

impl Home {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("provider");
        let a = rollout(&root, "17", A, LEGACY);
        let b = rollout(&root, "17", B, PAGED);
        let names = root.join("session_index.jsonl");
        fs::write(&names, NAMES).unwrap();
        Self { _temp: temp, root, a, b, names }
    }

    fn provider(&self) -> CodexProvider {
        CodexProvider::new(self.root.clone())
    }

    fn read(&self, id: &str) -> Box<dyn ConversationReader> {
        self.provider().conversation(Path::new("/p"), &key(id)).unwrap()
    }

    fn assert_original_bytes(&self) {
        assert_eq!(fs::read(&self.a).unwrap(), LEGACY.as_bytes());
        assert_eq!(fs::read(&self.b).unwrap(), PAGED.as_bytes());
        assert_eq!(fs::read(&self.names).unwrap(), NAMES.as_bytes());
    }
}

fn rollout(root: &Path, day: &str, id: &str, bytes: &str) -> PathBuf {
    let folder = root.join("sessions/2026/12").join(day);
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join(format!("rollout-2026-12-{day}T10-00-00-{id}.jsonl"));
    fs::write(&path, bytes).unwrap();
    path
}

fn append(path: &Path, text: &str) {
    OpenOptions::new().append(true).open(path).unwrap().write_all(text.as_bytes()).unwrap();
}

fn messages(entries: &[ConversationEntry]) -> Vec<&str> {
    entries
        .iter()
        .filter_map(|entry| match entry {
            ConversationEntry::Message { text, .. } | ConversationEntry::Reply { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

// Bug: scope uses a string prefix or loses the provider, creation directory or deterministic activity order.
#[test]
fn project_membership_uses_key_and_directory_components() {
    let home = Home::new();
    let provider = home.provider();
    let sibling = LEGACY.replace(A, OTHER).replace(r#""cwd":"/p""#, r#""cwd":"/p2""#);
    rollout(&home.root, "17", OTHER, &sibling);
    let listing = provider.list(Path::new("/p"));
    assert!(listing.faults.is_empty(), "{:?}", listing.faults);
    let rows: Vec<_> =
        listing.sessions.iter().map(|row| (&row.key, row.folder.as_path(), row.title.as_deref())).collect();
    assert_eq!(
        rows,
        vec![
            (&key(A), Path::new("/p"), Some("Inspect map")),
            (&key(B), Path::new("/p/src"), Some("Describe the diagram.")),
        ]
    );
    assert_eq!(listing.sessions[0].first, Some(UNIX_EPOCH + Duration::from_secs(1797501600)));
    assert_eq!(listing.sessions[0].last, Some(UNIX_EPOCH + Duration::from_secs(1797501604)));
    let nested = provider.list(Path::new("/p/src"));
    assert_eq!(nested.sessions.iter().map(|row| row.key.clone()).collect::<Vec<_>>(), [key(B)]);
    assert!(provider.conversation(Path::new("/p"), &key(OTHER)).is_err());
    assert!(provider.conversation(Path::new("/p"), &SessionKey::new("claude-code", A)).is_err());
    home.assert_original_bytes();
}

// Bug: malformed or unsupported envelopes either suppress healthy data or become actionable sessions.
#[test]
fn damaged_or_unsupported_source_does_not_hide_healthy_sibling() {
    let home = Home::new();
    let provider = home.provider();
    for damaged in [
        LEGACY.replace("0.179.0", "99.0.0"),
        LEGACY.replace(r#""source":"cli""#, r#""source":"cli","history_mode":"other""#),
        "{broken header}\n".to_owned(),
    ] {
        fs::write(&home.a, &damaged).unwrap();
        let listing = provider.list(Path::new("/p"));
        assert_eq!(listing.sessions.iter().map(|row| row.key.clone()).collect::<Vec<_>>(), [key(B)]);
        assert!(!listing.faults.is_empty());
        assert!(provider.conversation(Path::new("/p"), &key(A)).is_err());
        assert_eq!(fs::read_to_string(&home.a).unwrap(), damaged);
    }
    let missing = CodexProvider::new(home.root.join("absent")).list(Path::new("/p"));
    assert!(missing.sessions.is_empty());
    assert!(!missing.faults.is_empty());
}

// Bug: newest-file-wins silently binds a stale selection to a different history with the same key.
#[test]
fn ambiguous_rollout_is_not_selected() {
    let home = Home::new();
    let provider = home.provider();
    let duplicate =
        LEGACY.replace(r#""cwd":"/p""#, r#""cwd":"/p/src""#).replace("Explain src/map.rs", "Show another map.");
    rollout(&home.root, "18", A, &duplicate);
    let listing = provider.list(Path::new("/p"));
    assert_eq!(listing.sessions.iter().map(|row| row.key.clone()).collect::<Vec<_>>(), [key(B)]);
    assert!(listing.faults.iter().any(|fault| fault.key.as_ref() == Some(&key(A))));
    assert!(provider.conversation(Path::new("/p"), &key(A)).is_err());
    home.assert_original_bytes();
}

// Bug: stale cached list ignores name changes or ranks by mtime instead of complete record activity.
#[test]
fn list_refresh_uses_complete_activity_and_latest_name() {
    let home = Home::new();
    let provider = home.provider();
    let (old, new) = NAMES.split_once('\n').unwrap();
    fs::write(&home.names, format!("{old}\n")).unwrap();
    let list = || provider.list(Path::new("/p"));
    assert_eq!(list().sessions[0].title.as_deref(), Some("Original title"));
    append(&home.names, new);
    assert_eq!(list().sessions[0].title.as_deref(), Some("Inspect map"));
    fs::remove_file(&home.names).unwrap();
    assert_eq!(list().sessions[0].title.as_deref(), Some("Explain src/map.rs"));
    let newer = PAGED
        .lines()
        .last()
        .unwrap()
        .replace("10:00:04", "10:00:08")
        .replace("1797501604000", "1797501608000")
        .replace("i4", "i5")
        .replace("ordinal\":4", "ordinal\":5");
    append(&home.b, &newer);
    assert_eq!(list().sessions[0].key, key(A));
    append(&home.b, "\n");
    assert_eq!(list().sessions[0].key, key(B));
    assert_eq!(fs::read_to_string(&home.b).unwrap(), format!("{PAGED}{newer}\n"));
}

// Bug: completion and raw model events are counted as extra messages, or a tool target is lost.
#[test]
fn legacy_conversation_uses_visible_events_and_recorded_tool_target() {
    let home = Home::new();
    let mut reader = home.read(A);
    let page = reader.tail().unwrap();
    assert_eq!(messages(&page.entries), ["Explain src/map.rs", "It exports a lookup table."]);
    assert!(matches!(page.entries.first(), Some(ConversationEntry::Message { .. })));
    assert!(page.entries.iter().any(|entry| matches!(entry,
        ConversationEntry::Tool { verb, target, .. } if verb == "read_file" && target == "src/map.rs")));
    home.assert_original_bytes();
}

// Bug: reverse paging duplicates or reverses items, or uses a raw path as a detail lookup.
#[test]
fn paginated_history_pages_in_display_order_with_scoped_lazy_details() {
    let home = Home::new();
    let provider = home.provider().with_page_lines(NonZeroUsize::new(2).unwrap());
    let mut reader = provider.conversation(Path::new("/p"), &key(B)).unwrap();
    let newest = reader.tail().unwrap();
    let [ConversationEntry::Subagent { label, detail }, ConversationEntry::Reply { text, .. }] =
        newest.entries.as_slice()
    else {
        panic!("expected recorded child and answer, got {:?}", newest.entries)
    };
    assert_eq!(text, "It shows the data flow.");
    let child = detail.as_ref().map(|token| reader.detail(token).unwrap()).unwrap_or_else(|| label.clone());
    assert!(child.contains(CHILD));
    let older = reader.before().unwrap();
    let [ConversationEntry::Message { text, .. }, ConversationEntry::Tool { verb, detail: Some(token), .. }] =
        older.entries.as_slice()
    else {
        panic!("expected prompt and command, got {:?}", older.entries)
    };
    assert_eq!(text, "Describe the diagram.");
    assert_eq!(verb, "pwd");
    assert!(reader.detail(token).unwrap().contains("/p/src"));
    assert!(reader.detail("/p/src/diagram.png").is_err());
    assert!(home.read(A).detail(token).is_err());
    assert!(reader.before().unwrap().entries.is_empty());
    home.assert_original_bytes();
}

// Bug: reading a complete-looking final row before LF loses it on append or displays it twice.
#[test]
fn final_row_becomes_visible_once_its_lf_arrives() {
    let home = Home::new();
    let pending = PAGED.strip_suffix('\n').unwrap();
    fs::write(&home.b, pending).unwrap();
    let mut reader = home.read(B);
    assert_eq!(messages(&reader.tail().unwrap().entries), ["Describe the diagram."]);
    assert!(reader.follow().unwrap().entries.is_empty());
    assert_eq!(fs::read_to_string(&home.b).unwrap(), pending);
    append(&home.b, "\n");
    assert_eq!(messages(&reader.follow().unwrap().entries), ["It shows the data flow."]);
    assert!(reader.follow().unwrap().entries.is_empty());
    home.assert_original_bytes();
}

// Bug: append offsets and a detail token survive an atomic replacement, allowing stale or misattributed data.
#[test]
fn source_replacement_invalidates_pages_and_details() {
    let home = Home::new();
    let mut reader = home.read(B);
    let entries = reader.tail().unwrap().entries;
    let token = entries
        .iter()
        .find_map(|entry| match entry {
            ConversationEntry::Tool { detail, .. } => detail.clone(),
            _ => None,
        })
        .expect("command detail from original file");
    let replace = |text: &str| {
        let tmp = home.b.with_extension("swap");
        fs::write(&tmp, text).unwrap();
        fs::rename(tmp, &home.b).unwrap();
    };
    let prefix = PAGED.split_inclusive('\n').take(2).collect::<String>();
    replace(&prefix);
    assert!(reader.detail(&token).is_err());
    let page = reader.follow().unwrap();
    assert!(page.restarted);
    assert_eq!(messages(&page.entries), ["Describe the diagram."]);

    // Keep the replacement the same size as the preceding source while changing its header identity.
    let mismatched = prefix.replace(B, A);
    assert_eq!(mismatched.len(), prefix.len());
    replace(&mismatched);
    assert!(reader.follow().is_err());
    assert!(home.provider().conversation(Path::new("/p"), &key(B)).is_err());
    assert_eq!(fs::read_to_string(&home.b).unwrap(), mismatched);
}

// Bug: a bad detail or a different thread's record creates a user message or hides intact messages.
#[test]
fn damaged_details_and_wrong_thread_rows_do_not_invent_conversation() {
    let home = Home::new();
    let a = LEGACY.replace(r#"{\"path\":\"src/map.rs\"}"#, "invalid arguments");
    assert_ne!(a, LEGACY);
    fs::write(&home.a, &a).unwrap();
    let mut legacy = home.read(A);
    assert_eq!(messages(&legacy.tail().unwrap().entries), ["Explain src/map.rs", "It exports a lookup table."]);

    let mut b = PAGED.replace(r#","aggregated_output":"/p/src""#, "");
    let valid_answer = b.lines().last().unwrap().to_string();
    let foreign_answer = valid_answer.replace(B, CHILD).replace("It shows the data flow.", "Foreign answer");
    b.push_str(&format!("{{malformed\n{foreign_answer}\n"));
    fs::write(&home.b, &b).unwrap();
    let mut paged = home.read(B);
    let page = paged.tail().unwrap();
    assert_eq!(messages(&page.entries), ["Describe the diagram.", "It shows the data flow."]);
    assert!(
        page.entries
            .iter()
            .any(|entry| matches!(entry, ConversationEntry::Tool { verb, detail: None, .. } if verb == "pwd"))
    );
    assert!(page.entries.iter().any(|entry| matches!(entry, ConversationEntry::Unknown { .. })));
    assert_eq!(fs::read_to_string(&home.a).unwrap(), a);
    assert_eq!(fs::read_to_string(&home.b).unwrap(), b);
}

// Bug: a link in a scanned directory or a replaced parent lets a retained reader follow another store.
#[cfg(unix)]
#[test]
fn linked_parent_is_not_a_discovery_or_follow_source() {
    use std::os::unix::fs::symlink;

    let home = Home::new();
    let outside = home.root.with_file_name("outside");
    let outside_b = rollout(&outside, "18", OTHER, &PAGED.replace(B, OTHER));
    symlink(outside_b.parent().unwrap(), home.root.join("sessions/2026/12/18")).unwrap();

    let provider = home.provider();
    assert_eq!(provider.list(Path::new("/p")).sessions.len(), 2);
    assert!(provider.conversation(Path::new("/p"), &key(OTHER)).is_err());

    let mut reader = home.read(B);
    reader.tail().unwrap();
    let day = home.b.parent().unwrap();
    let moved = home.root.with_file_name("moved-day");
    fs::rename(day, &moved).unwrap();
    symlink(&moved, day).unwrap();
    assert!(reader.follow().is_err());
    assert!(provider.conversation(Path::new("/p"), &key(B)).is_err());
}

// Bug: a skipped ordinal is presented as a continuous, complete paginated history.
#[test]
fn missing_ordinal_exposes_incomplete_history() {
    let home = Home::new();
    let incomplete = PAGED.split_inclusive('\n').filter(|row| !row.contains(r#""ordinal":2"#)).collect::<String>();
    fs::write(&home.b, &incomplete).unwrap();
    let page = home.read(B).tail().unwrap();
    assert!(page.entries.iter().any(|entry| matches!(entry, ConversationEntry::Unknown { .. })));
    assert_eq!(messages(&page.entries), ["Describe the diagram.", "It shows the data flow."]);
    assert_eq!(fs::read_to_string(&home.b).unwrap(), incomplete);
}

// Bug: inherited metadata overrides the thread identity established by the first header.
#[test]
fn inherited_header_cannot_reidentify_a_paginated_source() {
    let home = Home::new();
    let inherited = LEGACY.lines().next().unwrap();
    append(&home.b, &format!("{inherited}\n"));
    let provider = home.provider();
    let listing = provider.list(Path::new("/p/src"));
    assert_eq!(listing.sessions.iter().map(|row| row.key.clone()).collect::<Vec<_>>(), [key(B)]);
    assert_eq!(messages(&home.read(B).tail().unwrap().entries), ["Describe the diagram.", "It shows the data flow."]);
    assert_eq!(fs::read_to_string(&home.b).unwrap(), format!("{PAGED}{inherited}\n"));
}

// Bug: a valid empty conversation is reported as unreadable or given a fabricated prompt.
#[test]
fn metadata_only_history_is_openable() {
    let home = Home::new();
    let header = LEGACY.split_inclusive('\n').next().unwrap();
    fs::write(&home.a, header).unwrap();
    let listing = home.provider().list(Path::new("/p"));
    assert!(listing.faults.is_empty());
    assert!(listing.sessions.iter().any(|row| row.key == key(A)));
    assert!(home.read(A).tail().unwrap().entries.is_empty());
    assert_eq!(fs::read_to_string(&home.a).unwrap(), header);
}

// Bug: an unavailable live route is enabled merely because a retained turn completed.
#[test]
fn retained_history_attests_no_live_actions() {
    let home = Home::new();
    let provider = home.provider();
    let project = Path::new("/p");
    let session = key(A);
    let observed = provider.observe(project, &session);
    assert_eq!(observed.state, SessionState::Unknown);
    assert!(observed.pid.is_none());
    let caps = provider.capabilities(&session);
    assert!(!caps.permits(SessionAction::Resume, SessionState::Ended));
    assert!(!caps.permits(SessionAction::Send, SessionState::Idle));
    assert!(!caps.permits(SessionAction::Delete, SessionState::Ended));
    home.assert_original_bytes();
}

// Bug: confirmation bypasses absent deletion evidence or routes a foreign key by native UUID.
#[test]
fn confirmed_deletion_leaves_native_records_intact() {
    let home = Home::new();
    let provider = home.provider();
    let project = Path::new("/p");
    assert_eq!(provider.forget_confirmed(project, &key(B)), Err(DeleteError::Unavailable));
    assert!(provider.forget_confirmed(project, &SessionKey::new("claude-code", B)).is_err());
    home.assert_original_bytes();
}

// Bug: planning substitutes a title/picker, uses the wrong cwd/root or drops the binary chosen by the caller.
#[test]
fn trusted_ended_state_plans_only_the_selected_native_uuid() {
    let home = Home::new();
    let project = home.root.with_file_name("project");
    fs::create_dir(&project).unwrap();
    let a = LEGACY.replace(r#""cwd":"/p""#, &format!(r#""cwd":"{}""#, project.display()));
    fs::write(&home.a, &a).unwrap();
    let provider = home.provider();
    let evidence = ResumeEvidence {
        key: key(A),
        root: home.root.clone(),
        generation: 14,
        state: SessionState::Ended,
        executable: Some(PathBuf::from("/fixture/bin/codex")),
    };
    let mut recorder = Vec::new();
    let selection = provider.select_resume(&project, &key(A)).unwrap();
    recorder.extend(provider.preflight_resume(&selection, &evidence, &evidence));
    assert_eq!(
        recorder,
        [ResumeRequest {
            program: PathBuf::from("/fixture/bin/codex"),
            args: vec!["resume".to_owned(), "00000000-0000-4000-8000-000000000001".to_owned()],
            cwd: project,
            root: home.root.clone(),
        }]
    );
    assert_eq!(fs::read_to_string(&home.a).unwrap(), a);
}

// Bug: dispatch can fall back after a stale generation, lost binary, mismatched key or unverified state.
#[test]
fn resume_plans_nothing_after_evidence_changes() {
    let home = Home::new();
    let project = home.root.with_file_name("project");
    fs::create_dir(&project).unwrap();
    fs::write(&home.a, LEGACY.replace(r#""cwd":"/p""#, &format!(r#""cwd":"{}""#, project.display()))).unwrap();
    let provider = home.provider();
    let evidence = ResumeEvidence {
        key: key(A),
        root: home.root.clone(),
        generation: 14,
        state: SessionState::Ended,
        executable: Some(PathBuf::from("/fixture/bin/codex")),
    };
    let mut recorder = Vec::new();
    let selection = provider.select_resume(&project, &key(A)).unwrap();
    for current in [
        ResumeEvidence { generation: 15, ..evidence.clone() },
        ResumeEvidence { executable: None, ..evidence.clone() },
        ResumeEvidence { root: home.root.with_file_name("other"), ..evidence.clone() },
        ResumeEvidence { key: SessionKey::new("claude-code", A), ..evidence.clone() },
        ResumeEvidence { key: key(B), ..evidence.clone() },
        ResumeEvidence { state: SessionState::Unknown, ..evidence.clone() },
        ResumeEvidence { state: SessionState::Idle, ..evidence.clone() },
        ResumeEvidence { state: SessionState::Working, ..evidence.clone() },
        ResumeEvidence { state: SessionState::Waiting, ..evidence.clone() },
    ] {
        recorder.extend(provider.preflight_resume(&selection, &evidence, &current));
    }
    for state in [SessionState::Unknown, SessionState::Idle, SessionState::Working, SessionState::Waiting] {
        let unverified = ResumeEvidence { state, ..evidence.clone() };
        recorder.extend(provider.preflight_resume(&selection, &unverified, &unverified));
    }
    fs::write(&home.a, PAGED).unwrap();
    recorder.extend(provider.preflight_resume(&selection, &evidence, &evidence));
    assert!(recorder.is_empty(), "{recorder:?}");
}

// Bug: a paginated completed item can impersonate a typed legacy envelope inside its payload.
#[test]
fn paginated_items_cannot_use_legacy_tags() {
    let home = Home::new();
    let spoof = |ordinal: usize, item: &str| {
        format!(
            r#"{{"timestamp":"2026-12-17T10:00:01.000Z","type":"event_msg","payload":{{"type":"item_completed","thread_id":"{B}","turn_id":"00000000-0000-4000-8000-000000000004","completed_at_ms":1797501601000,"item":{item}}},"ordinal":{ordinal}}}"#
        )
    };
    let rows: Vec<_> = PAGED.lines().collect();
    let padded = format!(
        "{}\n{}\n{}\n{}\n{}\n",
        rows[0],
        spoof(1, r#"{"type":"user_message","id":"s1","message":"Spoofed prompt."}"#),
        spoof(2, r#"{"type":"agent_message","id":"s2","message":"Spoofed reply."}"#),
        spoof(3, r#"{"type":"function_call","id":"s3","name":"fake_tool","arguments":"{\"path\":\"bogus\"}"}"#),
        rows[1].replace(r#""ordinal":1"#, r#""ordinal":4"#),
    );
    fs::write(&home.b, &padded).unwrap();
    let provider = home.provider();
    let page = home.read(B).tail().unwrap();
    assert_eq!(messages(&page.entries), ["Describe the diagram."]);
    assert!(!page.entries.iter().any(|entry| matches!(entry, ConversationEntry::Tool { .. })));
    let listing = provider.list(Path::new("/p/src"));
    assert_eq!(listing.sessions[0].title.as_deref(), Some("Describe the diagram."));
}

// Bug: refreshing cached, unchanged histories rereads their headers or checkpoint bytes.
#[cfg(target_os = "linux")]
#[test]
fn unchanged_list_refresh_reuses_rollout_records() {
    fn bytes_read() -> u64 {
        let io = fs::read_to_string("/proc/thread-self/io").unwrap();
        io.lines().find_map(|line| line.strip_prefix("rchar:")).unwrap().trim().parse().unwrap()
    }

    let home = Home::new();
    let payload = "x".repeat(24 * 1024);
    let row = format!(
        r#"{{"timestamp":"2026-12-17T10:00:05.000Z","type":"event_msg","payload":{{"type":"fixture_note","text":"{payload}"}}}}"#
    );
    // Keep the cold history small enough to finish in one bounded scan.
    append(&home.a, &format!("{row}\n"));
    let provider = home.provider();
    let initial = provider.list(Path::new("/p"));
    assert!(initial.faults.is_empty());
    assert!(initial.sessions.iter().any(|row| row.key == key(A)));
    let before = bytes_read();
    let refreshed = provider.list(Path::new("/p"));
    let consumed = bytes_read() - before;
    assert_eq!(refreshed.sessions, initial.sessions);
    assert!(refreshed.faults.is_empty());
    // Allow the small name index and the measurement itself even when both are read on every refresh.
    assert!(consumed < 2048, "unchanged refresh read {consumed} bytes");
}

// Bug: already-issued reader or detail capability still serves one physical source after its key became ambiguous.
#[test]
fn reader_refuses_follow_and_details_after_duplicate_appears() {
    let home = Home::new();
    let mut reader = home.read(B);
    let page = reader.tail().unwrap();
    let detail = page
        .entries
        .iter()
        .find_map(|entry| match entry {
            ConversationEntry::Tool { detail, .. } => detail.as_deref(),
            _ => None,
        })
        .expect("recorded command detail exists");
    assert!(reader.detail(detail).unwrap().contains("/p/src"));
    rollout(&home.root, "18", B, &PAGED.replace("Describe the diagram.", "Competing session."));
    assert!(home.provider().conversation(Path::new("/p"), &key(B)).is_err());
    let rejected_detail = reader.detail(detail).is_err();
    let rejected_follow = reader.follow().is_err();
    assert!(
        rejected_detail && rejected_follow,
        "existing reader accepted ambiguous source (detail refused: {rejected_detail}, follow refused: {rejected_follow})"
    );
}

fn resume_project(home: &Home) -> (PathBuf, String, ResumeEvidence) {
    let project = home.root.with_file_name("project");
    fs::create_dir(&project).unwrap();
    let history = LEGACY.replace(r#""cwd":"/p""#, &format!(r#""cwd":"{}""#, project.display()));
    fs::write(&home.a, &history).unwrap();
    let evidence = ResumeEvidence {
        key: key(A),
        root: home.root.clone(),
        generation: 8,
        state: SessionState::Ended,
        executable: Some(PathBuf::from("/fixture/bin/codex")),
    };
    (project, history, evidence)
}

// Bug: refreshing a replaced or moved rollout silently rebinds a previously issued selection.
#[test]
fn stale_selection_never_rebinds_after_source_replacement_or_move() {
    let home = Home::new();
    let (project, history, evidence) = resume_project(&home);
    let provider = home.provider();
    let selected = provider.select_resume(&project, &key(A)).unwrap();
    assert!(provider.preflight_resume(&selected, &evidence, &evidence).is_ok());

    let replacement = home.a.with_extension("swap");
    fs::write(&replacement, &history).unwrap();
    fs::rename(replacement, &home.a).unwrap();
    assert_eq!(provider.list(&project).sessions[0].key, key(A));
    assert!(
        provider.preflight_resume(&selected, &evidence, &evidence).is_err(),
        "same-byte replacement reused an old selection"
    );
    let refreshed = provider.select_resume(&project, &key(A)).unwrap();
    assert!(provider.preflight_resume(&refreshed, &evidence, &evidence).is_ok());

    let relocated = rollout(&home.root, "18", A, "");
    fs::rename(&home.a, relocated).unwrap();
    assert_eq!(provider.list(&project).sessions[0].key, key(A));
    assert!(provider.preflight_resume(&refreshed, &evidence, &evidence).is_err(), "move reused an old selection");
    let moved = provider.select_resume(&project, &key(A)).unwrap();
    assert!(provider.preflight_resume(&moved, &evidence, &evidence).is_ok());
}

// Bug: a healthy history above the initial scan window can never finish verification, or is silently shown as complete.
#[test]
fn large_healthy_history_becomes_resumable_after_bounded_selection_retries() {
    let home = Home::new();
    let (project, _, evidence) = resume_project(&home);
    let payload = "x".repeat(64 * 1024);
    let row = format!(
        r#"{{"timestamp":"2026-12-17T10:00:05.000Z","type":"event_msg","payload":{{"type":"fixture_note","text":"{payload}"}}}}"#
    );
    append(&home.a, &format!("{row}\n").repeat(40));
    let provider = home.provider();
    let listing = provider.list(&project);
    assert_eq!(listing.sessions[0].key, key(A));
    assert!(listing.faults.iter().any(|fault| fault.key.as_ref() == Some(&key(A))));
    assert!(provider.select_resume(&project, &key(A)).is_err(), "entire history verified in one oversized pass");
    let verified = (0..8)
        .find_map(|_| provider.select_resume(&project, &key(A)).ok())
        .expect("healthy complete source progresses to verified selection");
    let planned = provider.preflight_resume(&verified, &evidence, &evidence).unwrap();
    assert_eq!(planned.args, ["resume", A]);
    assert_eq!(planned.cwd, project);
}

// Bug: an incomplete discovery scan authorizes a visible source whose competing rollout could be outside its budget.
#[test]
fn incomplete_catalog_cannot_authorize_an_unverified_unique_key() {
    let home = Home::new();
    let (project, _, evidence) = resume_project(&home);
    let provider = home.provider();
    let previous = provider.select_resume(&project, &key(A)).unwrap();
    let barrier = home.root.join("sessions/2026/12/18");
    fs::create_dir(&barrier).unwrap();
    for i in 0..16_420 {
        fs::File::create(barrier.join(format!("ignored-{i}"))).unwrap();
    }
    // A copy behind the discovery limit makes uniqueness genuinely ambiguous.
    let competitor = rollout(&home.root, "19", A, &fs::read_to_string(&home.a).unwrap());
    let listing = provider.list(&project);
    assert!(!listing.faults.is_empty(), "catalog must report its partial scan");
    assert!(listing.sessions.iter().any(|row| row.key == key(A)), "visible row must survive the partial scan");
    assert!(provider.conversation(&project, &key(A)).is_err(), "incomplete catalog opened an unverified key");
    assert!(provider.select_resume(&project, &key(A)).is_err());
    assert!(provider.preflight_resume(&previous, &evidence, &evidence).is_err());

    fs::remove_file(competitor).unwrap();
    fs::remove_dir_all(barrier).unwrap();
    assert!(!provider.conversation(&project, &key(A)).unwrap().tail().unwrap().entries.is_empty());
    assert!(!home.read(B).tail().unwrap().entries.is_empty());
}

// Bug: reaching the exact traversal budget drops eligible rows and quietly reports an empty result.
#[test]
fn exact_catalog_budget_cannot_silently_hide_a_rollout() {
    let home = Home::new();
    let provider = home.provider();
    let project = Path::new("/p");
    let unpadded = provider.list(project);
    assert!(unpadded.faults.is_empty());
    assert_eq!(unpadded.sessions.iter().map(|row| row.key.clone()).collect::<Vec<_>>(), [key(A), key(B)]);
    for native in [A, B] {
        assert!(provider.conversation(project, &key(native)).is_ok());
    }

    // Match the boundary fixture to the existing 16,384-entry budget. The three ancestor
    // directories have three entries each and the leaf has two dot entries plus two rollout files.
    let day = home.a.parent().unwrap();
    for i in 0..(16_384 - 3 * 3 - 2 - 2) {
        fs::File::create(day.join(format!("padding-{i}"))).unwrap();
    }

    let listing = provider.list(project);
    if listing.faults.is_empty() {
        assert_eq!(
            listing.sessions.iter().map(|row| row.key.clone()).collect::<Vec<_>>(),
            [key(A), key(B)],
            "discovery omitted eligible rows without reporting a partial catalog"
        );
        for native in [A, B] {
            assert!(!provider.conversation(project, &key(native)).unwrap().tail().unwrap().entries.is_empty());
            assert!(provider.select_resume(project, &key(native)).is_ok());
        }
    } else {
        assert!(listing.faults.iter().any(|fault| fault.key.is_none()), "partial scan needs a catalog fault");
        for native in [A, B] {
            assert!(provider.conversation(project, &key(native)).is_err());
            assert!(provider.select_resume(project, &key(native)).is_err());
        }
    }
    home.assert_original_bytes();
}
