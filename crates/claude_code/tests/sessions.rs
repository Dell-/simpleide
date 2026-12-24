//! The session list. Tests that count bytes share one process:
//! every test holds `common::serial()`.
mod common;

use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use claude_code::home::ClaudeHome;
use claude_code::sessions::{Known, Listing, SessionCard, list, slug};
use common::{LAST, LAST_SECS, LATER, LATER_SECS, FIRST, FIRST_SECS, SLACK};

const A: &str = "11111111-1111-4111-8111-111111111111";
const B: &str = "22222222-2222-4222-8222-222222222222";
const C: &str = "33333333-3333-4333-8333-333333333333";
const D: &str = "44444444-4444-4444-8444-444444444444";
const E: &str = "55555555-5555-4555-8555-555555555555";
const KIB: u64 = 1024;

fn secs(n: u64) -> Option<SystemTime> {
    Some(UNIX_EPOCH + Duration::from_secs(n))
}

fn ids(listing: &Listing) -> Vec<String> {
    let mut ids: Vec<String> = listing.cards.iter().map(|c| c.id.clone()).collect();
    ids.sort();
    ids
}

fn card<'a>(listing: &'a Listing, id: &str) -> &'a SessionCard {
    listing.cards.iter().find(|c| c.id == id).unwrap_or_else(|| panic!("no card {id}: {:?}", ids(listing)))
}

fn fixture_home() -> ClaudeHome {
    ClaudeHome::at(common::fixture_dir("2.1.341"))
}

/// Break: only `/` turned into `-` (a dotted folder name keeps its dot), or the leading `-` lost. A bug.
#[test]
fn the_slug_turns_slashes_and_dots_into_dashes() {
    let _guard = common::serial();
    assert_eq!(slug(Path::new("/p")), "-p");
    assert_eq!(slug(Path::new("/p/sub")), "-p-sub");
    assert_eq!(slug(Path::new("/p-sub")), "-p-sub", "the two folders share one slug");
    assert_eq!(slug(Path::new("/work/my.app/src")), "-work-my-app-src");
}

/// Break: a slug prefix taken for a subfolder (`/p-x` listed under `/p`); the subfolder wrong or set for the
/// folder itself; a slug folder from the folder's own slug only; the subagent files of a session listed as sessions.
/// Bugs.
#[test]
fn the_list_of_a_folder_holds_its_own_and_its_subfolders_sessions() {
    let _guard = common::serial();
    let listing = list(&fixture_home(), Path::new("/p"), &Known::new());
    assert!(listing.faults.is_empty(), "{:?}", listing.faults);
    assert_eq!(ids(&listing), vec![A, B, C, D], "not /q's, not /p-x's, not /p-sub's, no subagent file");
    assert_eq!(card(&listing, D).subfolder.as_deref(), Some("sub"));
    for id in [A, B, C] {
        assert_eq!(card(&listing, id).subfolder, None, "{id} is in the folder itself");
    }
}

/// The slug collision: `/p/sub` and `/p-sub` share the folder `-p-sub`. Break: the folder accepted or refused whole
/// by its first file instead of per transcript (by the `cwd` of each transcript's first record). A bug.
#[test]
fn a_shared_slug_folder_is_filtered_per_transcript() {
    let _guard = common::serial();
    let sub = list(&fixture_home(), Path::new("/p/sub"), &Known::new());
    assert_eq!(ids(&sub), vec![D], "only the transcript whose cwd is /p/sub");
    assert_eq!(card(&sub, D).subfolder, None);
    let sibling = list(&fixture_home(), Path::new("/p-sub"), &Known::new());
    assert_eq!(ids(&sibling), vec![E], "only the transcript whose cwd is /p-sub");
}

/// Break: a card with an empty title line (no title record and no message), the first message
/// preferred over the title record, or the times taken from the wrong records (the title record has none). Bugs.
#[test]
fn a_card_has_the_title_record_else_the_first_message_else_none_and_its_times() {
    let _guard = common::serial();
    let listing = list(&fixture_home(), Path::new("/p"), &Known::new());
    let a = card(&listing, A);
    assert_eq!(a.title.as_deref(), Some("Login bug fix"), "the title record wins over the first message");
    assert_eq!(a.first, secs(FIRST_SECS));
    assert_eq!(a.last, secs(LAST_SECS));
    let b = card(&listing, B);
    assert_eq!(b.title.as_deref(), Some("Add a retry to the upload step"));
    assert_eq!((b.first, b.last), (secs(1_796_202_000), secs(1_796_202_600)));
    let c = card(&listing, C);
    assert_eq!(c.title, None, "no title record, no user message");
    assert_eq!((c.first, c.last), (secs(1_796_284_800), secs(1_796_284_800)));
}

/// Break: Home reading whole transcripts (48 MB), skipping the large file, re-reading unchanged files, or
/// re-reading every file when one changed. Bugs.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "counts the bytes read through /proc/self/io")]
fn a_48_mb_transcript_costs_two_windows_and_an_unchanged_list_reads_nothing() {
    let _guard = common::serial();
    let tmp = tempfile::tempdir().unwrap();
    let projects = tmp.path().join("projects/-p");
    let big = "99999999-9999-4999-8999-999999999999";
    let head = common::user_line(big, FIRST, "/p", "Plan the migration");
    let tail = format!("{}{}", common::title_line(big, "Migration plan"), common::assistant_line(big, LAST, "/p", "Done"));
    common::write_sparse(&projects.join(format!("{big}.jsonl")), &head, &tail, 48 * 1024 * KIB);
    let home = ClaudeHome::at(tmp.path());
    let folder = Path::new("/p");

    let before = common::bytes_read();
    let first = list(&home, folder, &Known::new());
    let used = common::bytes_read() - before;
    assert!(used <= 128 * KIB + SLACK, "the 48 MB transcript cost {used} bytes");
    assert!(first.faults.is_empty(), "{:?}", first.faults);
    let c = card(&first, big);
    assert_eq!(c.title.as_deref(), Some("Migration plan"), "the title is in the tail");
    assert_eq!((c.first, c.last), (secs(FIRST_SECS), secs(LAST_SECS)));

    let before = common::bytes_read();
    let second = list(&home, folder, &first.known());
    let used = common::bytes_read() - before;
    assert!(used <= SLACK, "an unchanged list read {used} bytes");
    assert_eq!(card(&second, big), c, "the card is kept");

    // A new small transcript: only it is read.
    let small = "88888888-8888-4888-8888-888888888888";
    let small_path = projects.join(format!("{small}.jsonl"));
    let text = format!("{}{}", common::user_line(small, FIRST, "/p", "Small"), common::assistant_line(small, LAST, "/p", "ok"));
    fs::write(&small_path, &text).unwrap();
    let before = common::bytes_read();
    let third = list(&home, folder, &second.known());
    let used = common::bytes_read() - before;
    assert!(used <= 2 * text.len() as u64 + SLACK, "a new small file cost {used} bytes");
    assert_eq!(ids(&third), vec![small, big]);

    // It grows: only it is read again, and its card follows.
    let grown = format!("{text}{}", common::assistant_line(small, LATER, "/p", "more"));
    fs::write(&small_path, &grown).unwrap();
    let before = common::bytes_read();
    let fourth = list(&home, folder, &third.known());
    let used = common::bytes_read() - before;
    assert!(used <= 2 * grown.len() as u64 + SLACK, "the grown file cost {used} bytes");
    assert_eq!(card(&fourth, small).last, secs(LATER_SECS));
    assert_eq!(card(&fourth, big), c);

    // It is rewritten at the same length with a new modification time: the length alone would keep the old card.
    let rewritten = grown.replace("Small", "Other");
    assert_eq!(rewritten.len(), grown.len());
    fs::write(&small_path, &rewritten).unwrap();
    let file = fs::OpenOptions::new().write(true).open(&small_path).unwrap();
    file.set_modified(SystemTime::now() + Duration::from_secs(3600)).unwrap();
    drop(file);
    let before = common::bytes_read();
    let fifth = list(&home, folder, &fourth.known());
    let used = common::bytes_read() - before;
    assert!(used <= 2 * rewritten.len() as u64 + SLACK, "the rewritten file cost {used} bytes");
    assert_eq!(card(&fifth, small).title.as_deref(), Some("Other"));
}

/// Break: "Claude Code never ran here" shown as a fault; a missing home as an error. A bug.
#[test]
fn a_home_without_sessions_gives_an_empty_listing_and_no_fault() {
    let _guard = common::serial();
    let tmp = tempfile::tempdir().unwrap();
    let folder = Path::new("/p");

    let empty = tmp.path().join("empty");
    fs::create_dir(&empty).unwrap();
    let listing = list(&ClaudeHome::at(&empty), folder, &Known::new());
    assert!(listing.cards.is_empty() && listing.faults.is_empty(), "no projects/: {listing:?}");

    let other = tmp.path().join("other");
    fs::create_dir_all(other.join("projects/-q")).unwrap();
    fs::write(other.join("projects/-q").join(format!("{A}.jsonl")), common::user_line(A, FIRST, "/q", "Hi")).unwrap();
    let listing = list(&ClaudeHome::at(&other), folder, &Known::new());
    assert!(listing.cards.is_empty() && listing.faults.is_empty(), "no slug folder: {listing:?}");

    let missing = tmp.path().join("does-not-exist");
    let listing = list(&ClaudeHome::at(&missing), folder, &Known::new());
    assert!(listing.cards.is_empty() && listing.faults.is_empty(), "no home folder: {listing:?}");
}
