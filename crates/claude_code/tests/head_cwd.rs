//! The folder of a session is read from the first record of the head that has a `cwd`, of any kind.
mod common;

use std::fs;
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

use claude_code::home::ClaudeHome;
use claude_code::sessions::{Known, list};

const ID: &str = "11111111-1111-4111-8111-111111111111";

/// Break: the `cwd` taken only from user, assistant and system rows, so a first prompt cut by the head window (a
/// pasted screenshot) hides the session from Home. A bug.
#[test]
fn a_first_prompt_larger_than_the_head_does_not_hide_the_session() {
    let _guard = common::serial();
    let tmp = tempfile::tempdir().unwrap();
    let projects = tmp.path().join("projects/-p");
    fs::create_dir_all(&projects).unwrap();
    let attachment = format!("{{\"type\":\"attachment\",\"sessionId\":\"{ID}\",\"cwd\":\"/p\",\"attachment\":{{}}}}\n");
    let big = common::user_line(ID, common::FIRST, "/p", &"x".repeat(70 * 1024));
    let last = common::assistant_line(ID, common::LAST, "/p", "Done");
    fs::write(projects.join(format!("{ID}.jsonl")), format!("{attachment}{big}{last}")).unwrap();

    let listing = list(&ClaudeHome::at(tmp.path()), Path::new("/p"), &Known::new());
    assert!(listing.faults.is_empty(), "{:?}", listing.faults);
    assert_eq!(listing.cards.len(), 1, "the session is listed: {listing:?}");
    assert_eq!(listing.cards[0].last, Some(UNIX_EPOCH + Duration::from_secs(common::LAST_SECS)));
}
