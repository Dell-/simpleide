//! The search of the page of keyboard shortcuts: what it keeps for a typed name or key.

use ::frame::test_support::settings_lines;
use component_set::Choices;
use gpui_kit::{AppContext as _, TestAppContext};
use workbench::shortcuts::System;

use super::settings_page::{DRAWN, SIGNED, names, opened, whole_page};
use super::support::Fixture;

pub(super) const NOTHING: &str = "No shortcut matches the search.";

impl Fixture {
    /// The first field of each of the page's lines.
    pub(super) fn found(&self, cx: &mut TestAppContext) -> Vec<String> {
        let lines = cx.update_window(self.window.into(), |_, window, cx| settings_lines(window, cx)).unwrap();
        names(&lines.expect("Settings is open")).into_iter().map(str::to_owned).collect()
    }
}

// Break (bug): a key written in words or as another system writes it is not found, a grey line or a name is not
// searched, a group without a found row stays, or Escape closes the window with text in the search.
#[gpui_kit::test]
fn the_search_keeps_the_rows_that_hold_the_text(cx: &mut TestAppContext) {
    let (_home, app) = opened(cx, DRAWN, System::Linux, &Choices::all_on());
    let all = app.found(cx);
    for query in ["Ctrl+W", "ctrl+w", "ctrl w", "Ctrl-W"] {
        app.typed(query, cx);
        let found = app.found(cx);
        assert!(found.iter().any(|name| name == "Close the tab"), "{query}: {found:?}");
        assert!(!found.iter().any(|name| name == "Menu of the tab"), "{query}: {found:?}");
        app.pressed("escape", cx);
        assert_eq!(app.found(cx), all, "Escape after {query}");
    }
    for (query, row) in [("alt+shift+page down", "Many"), ("GOES to the program", "Kept"), ("a click", "Told")] {
        app.typed(query, cx);
        let found = app.found(cx);
        assert!(found.iter().any(|name| name == row), "{query}: {found:?}");
        app.pressed("escape", cx);
    }
    app.typed("f7", cx);
    assert_eq!(app.found(cx), ["Action", "Terminal", "In a terminal.", "Kept"]);
    assert_eq!(app.placed(&["settings-nav-tabs".into()], cx), None);
    assert!(app.placed(&["settings-nav-terminal".into()], cx).is_some());
    app.pressed("escape", cx);
    app.typed("no such key", cx);
    assert_eq!(app.found(cx), ["Action", NOTHING]);
    app.pressed("escape", cx);
    assert_eq!(app.found(cx), all);
    app.pressed("escape", cx);
    assert!(cx.update_window(app.window.into(), |_, window, cx| settings_lines(window, cx)).unwrap().is_none());
}

/// Types each of `found`, which finds its rows, and each of `nothing`, which finds none.
fn searched(app: &Fixture, found: &[(&str, &[&str])], nothing: &[&str], cx: &mut TestAppContext) {
    for (query, held) in found {
        app.typed(query, cx);
        let rows = app.found(cx);
        assert!(held.iter().all(|row| rows.iter().any(|name| name == row)), "{query}: {rows:?}");
        assert!(!rows.iter().any(|name| name == "Save"), "{query}: {rows:?}");
        app.pressed("escape", cx);
    }
    for query in nothing {
        app.typed(query, cx);
        assert_eq!(app.found(cx), ["Action", NOTHING], "{query}");
        app.pressed("escape", cx);
    }
}

// Break (bug): a key of a real component is not found by what a person types for it, or a row is found by a key it
// does not show.
#[gpui_kit::test]
fn on_linux_the_search_finds_the_keys_of_linux_alone(cx: &mut TestAppContext) {
    let (_home, app) = whole_page(cx, System::Linux);
    let found: &[(&str, &[&str])] = &[
        ("ctrl+w", &["Close the tab", "Delete the word before the cursor"]),
        ("F3", &["Next match"]),
        ("ctrl+shift+e", &["Go to the file tree"]),
    ];
    searched(&app, found, &["command shift e"], cx);
}

#[gpui_kit::test]
fn on_macos_the_search_finds_the_keys_of_macos_alone(cx: &mut TestAppContext) {
    let (_home, app) = whole_page(cx, System::Macos);
    let found: &[(&str, &[&str])] = &[("command shift e", &["Go to the file tree"]), ("⇧⌘E", &["Go to the file tree"])];
    searched(&app, found, &["ctrl+shift+e"], cx);
}

// Break (bug): a key typed half way, or with spaces around its joiner, finds nothing; a sign that is the key itself is
// taken for a joiner.
#[gpui_kit::test]
fn the_search_holds_while_a_key_is_being_typed(cx: &mut TestAppContext) {
    let (_home, app) = opened(cx, SIGNED, System::Linux, &Choices::all_on());
    for query in ["ctrl+", "ctrl-", "ctrl + w", "ctrl - w"] {
        app.typed(query, cx);
        let found = app.found(cx);
        assert!(found.iter().any(|name| name == "Close the tab"), "{query}: {found:?}");
        app.pressed("escape", cx);
    }
}

#[gpui_kit::test]
fn a_macos_sign_is_joined_to_its_key_while_it_is_typed(cx: &mut TestAppContext) {
    let (_home, app) = opened(cx, SIGNED, System::Macos, &Choices::all_on());
    for (query, row) in [
        ("⌘+w", "Close the tab"),
        ("cmd+", "Close the tab"),
        ("cmd--", "Minus"),
        ("cmd + -", "Minus"),
        ("⌘-", "Minus"),
        ("⌘+-", "Minus"),
    ] {
        app.typed(query, cx);
        let found = app.found(cx);
        assert!(found.iter().any(|name| name == row), "{query}: {found:?}");
        app.pressed("escape", cx);
    }
    app.typed("cmd--", cx);
    assert!(!app.found(cx).iter().any(|name| name == "Close the tab"), "the minus is a key");
}
