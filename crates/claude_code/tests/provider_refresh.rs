//! Regression cases for project refresh and updates to rows already read by the provider.
mod common;

use std::fs::{self, OpenOptions};
use std::io::Write;

use agent_sessions::{ConversationEntry, ProcessStart, SessionKey, SessionProvider};
#[cfg(target_os = "linux")]
use agent_sessions::SessionState;
use claude_code::adapter::ClaudeAdapter;
#[cfg(target_os = "linux")]
use common::title_line;
use common::{FIRST, LAST, World, tool_call, tool_result, user_line};
use serde_json::json;

#[cfg(target_os = "linux")]
fn add_large_transcripts(world: &World) {
    let dir = world.home.dir().join("projects/-p");
    for digit in ['c', 'd', 'e', 'f'] {
        let id = common::uuid_of(digit);
        let prompt = user_line(&id, FIRST, "/p", "Padded session");
        let padding = common::assistant_line(&id, LAST, "/p", &"x".repeat(100_000));
        fs::write(dir.join(format!("{id}.jsonl")), prompt + &padding).unwrap();
    }
}

// Discarding the previous listing's knowledge re-reads every unchanged transcript. A bug.
#[cfg(target_os = "linux")]
#[test]
fn refreshing_unchanged_listing_reuses_transcript_summaries() {
    let _serial = common::serial();
    let world = World::new(false);
    add_large_transcripts(&world);
    let provider = ClaudeAdapter::new(world.home.clone(), world.app.clone(), &|_| ProcessStart::Missing);
    let first = provider.list(&world.folder);
    assert!(first.sessions.len() >= 6);

    let before = common::bytes_read();
    let again = provider.list(&world.folder);
    let bytes = common::bytes_read() - before;
    assert_eq!(again.sessions.len(), first.sessions.len());
    // Allow metadata and the measuring read, but less than one of the four padded transcripts.
    assert!(bytes < 100_000, "unchanged refresh re-read {bytes} bytes");

    let path = world.home.dir().join(format!("projects/-p/{}.jsonl", world.session));
    OpenOptions::new()
        .append(true)
        .open(path)
        .unwrap()
        .write_all(title_line(&world.session, "Updated title").as_bytes())
        .unwrap();
    let updated = provider.list(&world.folder);
    assert!(
        updated
            .sessions
            .iter()
            .any(|card| card.key.native() == world.session && card.title.as_deref() == Some("Updated title"))
    );
}

// Re-listing and parsing every transcript for each row turns one liveness refresh into repeated project reads. A bug.
#[cfg(target_os = "linux")]
#[test]
fn observing_listed_rows_does_not_reread_transcripts() {
    let _serial = common::serial();
    let world = World::new(false);
    add_large_transcripts(&world);
    let provider = ClaudeAdapter::new(world.home.clone(), world.app.clone(), &|_| ProcessStart::Missing);
    let listed = provider.list(&world.folder);
    assert!(listed.sessions.len() >= 6);

    let before = common::bytes_read();
    for card in listed.sessions {
        assert_eq!(provider.observe(&world.folder, &card.key).state, SessionState::Ended);
    }
    let bytes = common::bytes_read() - before;
    assert!(bytes < 100_000, "observing listed rows re-read {bytes} bytes");
}

// Appending a revised tool row as a new entry duplicates it; matching by label targets the wrong call. Bugs.
#[test]
fn follow_updates_the_right_existing_tool_call_and_separately_appends_the_new_row() {
    let _serial = common::serial();
    let world = World::new(false);
    let path = world.home.dir().join(format!("projects/-p/{}.jsonl", world.session));
    let shared_input = json!({ "file_path": "/p/fixture.txt" });
    let contents = user_line(&world.session, FIRST, "/p", "Read the fixture twice")
        + &tool_call("first-read", "Read", shared_input.clone())
        + &tool_call("second-read", "Read", shared_input);
    fs::write(&path, contents).unwrap();

    let provider = ClaudeAdapter::new(world.home.clone(), world.app.clone(), &|_| ProcessStart::Missing);
    let selected = SessionKey::new("claude_code", &world.session);
    let mut reader = provider.conversation(&world.folder, &selected).unwrap();
    let initial = reader.tail().unwrap();
    assert!(matches!(
        initial.entries.as_slice(),
        [
            ConversationEntry::Message { .. },
            ConversationEntry::Tool { detail: None, .. },
            ConversationEntry::Tool { detail: None, .. }
        ]
    ));

    let more =
        tool_result("second-read", "The second call's result") + &user_line(&world.session, LAST, "/p", "A new prompt");
    OpenOptions::new().append(true).open(path).unwrap().write_all(more.as_bytes()).unwrap();
    let page = reader.follow().unwrap();
    assert!(
        matches!(page.entries.as_slice(), [ConversationEntry::Message { text, .. }] if text == "A new prompt"),
        "only the genuine append belongs in entries: {:?}",
        page.entries
    );
    assert!(
        matches!(
            page.updates.as_slice(),
            [(2, ConversationEntry::Tool { detail: Some(detail), .. })]
                if reader.detail(detail).unwrap().contains("The second call's result")
        ),
        "the second, identically labeled tool call owns the new result: {:?}",
        page.updates
    );

    let next = reader.follow().unwrap();
    assert!(next.entries.is_empty() && next.updates.is_empty());
}
