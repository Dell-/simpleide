//! A card's title comes from the first message of the user, not from the first user row (a `<bash-input>`
//! row is no title).
mod common;

use std::fs;
use std::path::Path;

use claude_code::home::ClaudeHome;
use claude_code::sessions::{Known, list};

const ID: &str = "11111111-1111-4111-8111-111111111111";

/// A user row of the given extra field (`"isMeta":true` and alike).
fn row(extra: &str, text: &str) -> String {
    format!(
        "{{\"type\":\"user\",{extra},\"sessionId\":\"{ID}\",\"timestamp\":\"{}\",\"cwd\":\"/p\",\"message\":{{\"role\":\"user\",\"content\":\"{text}\"}}}}\n",
        common::FIRST
    )
}

/// Break: the first user row taken as the title whatever it is. A bug.
#[test]
fn the_title_is_the_first_message_of_the_user() {
    let _guard = common::serial();
    let tmp = tempfile::tempdir().unwrap();
    let projects = tmp.path().join("projects/-p");
    fs::create_dir_all(&projects).unwrap();
    let text = [
        row("\"isMeta\":true", "<bash-input>ls</bash-input>"),
        row("\"toolUseResult\":{}", "a tool result"),
        row("\"rowSource\":\"hook\"", "from a hook"),
        row("\"isCompactSummary\":true", "a summary"),
        row("\"uuid\":\"u1\"", "The user's question"),
        row("\"uuid\":\"u2\"", "A later question"),
    ]
    .concat();
    fs::write(projects.join(format!("{ID}.jsonl")), text).unwrap();
    let listing = list(&ClaudeHome::at(tmp.path()), Path::new("/p"), &Known::new());
    assert_eq!(listing.cards[0].title.as_deref(), Some("The user's question"));
}
