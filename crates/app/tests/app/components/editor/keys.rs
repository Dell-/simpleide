//! The Editor's keys, as data and in the window.

use workbench::shortcuts::System;

use super::large::{BLOCK, large_setup, numbered_lines, size_limit};
use super::*;
use crate::frame::process_init::{init_on_once, init_once, window_only};

const WITH_TERMINAL: &[contract::Component] =
    &[file_tree_component::COMPONENT, editor_component::COMPONENT, terminal_component::COMPONENT];

impl Fixture {
    /// Whether the active text's find bar is open, and whether with its replace row.
    pub(super) fn find_bar(&self, cx: &mut TestAppContext) -> (bool, bool) {
        let view = self.view(cx);
        cx.update(|cx| view.read(cx).find_bar(cx)).expect("drawn")
    }
}

/// (keystrokes, action, context) of every binding of `Save`.
fn save_bindings(cx: &mut TestAppContext) -> Vec<(Vec<Keystroke>, String, String)> {
    let mut found: Vec<_> = cx.update(|cx| {
        cx.key_bindings()
            .borrow()
            .bindings()
            .filter(|binding| binding.action().name() == "editor_text::Save")
            .map(|binding| {
                let keys: Vec<Keystroke> = binding.keystrokes().iter().map(|key| key.inner().clone()).collect();
                let context = binding.predicate().map(|predicate| predicate.to_string()).unwrap_or_default();
                (keys, binding.action().name().to_string(), context)
            })
            .collect()
    });
    found.sort_by_key(|(keys, ..)| format!("{keys:?}"));
    found
}

// Breaks (bug): a binding in the app-wide context (a Ctrl+S that saves from the tree), a binding per window, or keys
// that work in the first window only. Ctrl+H is the kit's own.
#[gpui_kit::test]
fn save_is_bound_once_per_process_in_the_text_views_context_only(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let _home = init_once(cx, TREE_AND_EDITOR, &Choices::all_on());
    let _first = window_only(cx, Some(&folder));
    let second = window_only(cx, Some(&folder));
    let bound = |keys: &'static str| {
        (vec![Keystroke::parse(keys).unwrap()], "editor_text::Save".to_string(), "TextItem".to_string())
    };
    assert_eq!(save_bindings(cx), [bound("ctrl-s")]);

    let path = folder.join("a.txt");
    second.keep_open(&path, "hello\nworld\n", cx);
    second.type_key("x", Some("x"), cx);
    second.type_key("ctrl-s", None, cx);
    second.wait_until("the save", cx, |_, _| std::fs::read(&path).unwrap() == b"xhello\nworld\n");
}

// Breaks (bug): Ctrl+H deletes text instead of opening replace; an editor key acts from the tree; a terminal does not
// get Ctrl+S, Ctrl+F or Ctrl+Z.
#[gpui_kit::test]
fn the_editor_keys_act_in_the_text_and_nowhere_else(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let path = folder.join("a.txt");
    std::fs::write(&path, "hello\n").unwrap();
    // The bytes the terminal's program is given, with the line discipline out of the way.
    std::fs::write(folder.join("r"), "stty raw -echo\necho ready\nhead -c 3 | od -An -tx1 > got\nstty sane\n").unwrap();
    let app = open_list(cx, WITH_TERMINAL, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| !a.tree_names(cx).is_empty());
    app.keep_open(&path, "hello\n", cx);
    app.type_key("x", Some("x"), cx);
    app.type_key("y", Some("y"), cx);
    app.type_key("backspace", None, cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("xhello\n"), "Backspace removes one");
    assert_eq!(app.find_bar(cx), (false, false));
    app.type_key("ctrl-h", None, cx);
    assert_eq!(app.find_bar(cx), (true, true), "open, with the replace row");
    assert_eq!(app.editor_text(cx).as_deref(), Some("xhello\n"), "Ctrl+H removes nothing");
    app.type_key("escape", None, cx);

    let row = app.tree_names(cx).iter().position(|name| name == "a.txt").unwrap();
    app.tree_row(row, cx);
    for key in ["ctrl-s", "ctrl-f", "ctrl-z"] {
        app.type_key(key, None, cx);
    }
    assert_eq!(app.editor_text(cx).as_deref(), Some("xhello\n"), "no undo from the tree");
    assert!(!app.find_bar(cx).0, "no find bar from the tree");
    assert!(app.first_tab_has_dot(cx));

    app.select_tab("sh 1", cx);
    app.run("sh r", cx);
    app.wait_for_text("ready", cx);
    app.keys("ctrl-s ctrl-f ctrl-z", cx);
    let got = folder.join("got");
    app.wait_until("the bytes", cx, |_, _| std::fs::read_to_string(&got).is_ok_and(|got| got == " 13 06 1a\n"));
    assert_eq!(std::fs::read(&path).unwrap(), b"hello\n", "nothing is saved");
    assert!(app.first_tab_has_dot(cx));

    app.select_tab("a.txt", cx);
    app.type_key("ctrl-s", None, cx);
    app.wait_until("the save", cx, |app, cx| {
        std::fs::read(&path).unwrap() == b"xhello\n" && !app.first_tab_has_dot(cx)
    });
}

// Breaks (bug): Tab writes the kit's two spaces, a tab character, or what the lines around it use.
#[gpui_kit::test]
fn tab_writes_four_spaces_whatever_the_file_uses(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::write(folder.join("a.txt"), "a\n  two\n\ttab\n").unwrap();
    let app = opened(cx, &folder);
    app.open_file(folder.join("a.txt").to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("a\n  two\n\ttab\n", cx);
    app.click_text(cx);
    app.type_key("ctrl-end", None, cx);
    app.type_key("tab", None, cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("a\n  two\n\ttab\n    "));
    app.type_key("shift-tab", None, cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("a\n  two\n\ttab\n"));
    app.type_key("ctrl-home", None, cx);
    app.type_key("shift-down", None, cx);
    app.type_key("shift-end", None, cx);
    app.type_key("tab", None, cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("    a\n      two\n\ttab\n"), "selected lines move by four");
}

/// `text` open in the editor, with the keys in it and the cursor at its start.
fn editing(name: &str, text: &str, cx: &mut TestAppContext) -> (tempfile::TempDir, Fixture) {
    let (guard, folder) = dir();
    std::fs::write(folder.join(name), text).unwrap();
    let app = opened(cx, &folder);
    app.open_file(folder.join(name).to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text(text, cx);
    app.click_text(cx);
    app.type_key("ctrl-home", None, cx);
    (guard, app)
}

fn press(app: &Fixture, keys: &[&'static str], cx: &mut TestAppContext) {
    for key in keys {
        app.type_key(key, None, cx);
    }
}

// Breaks (bug): Shift+Tab does nothing on a line indented by fewer than four spaces or by a tab.
#[gpui_kit::test]
fn shift_tab_takes_away_a_tab_or_up_to_four_spaces(cx: &mut TestAppContext) {
    for (before, once, twice) in [
        ("  two\n", "two\n", "two\n"),
        ("      six\n", "  six\n", "six\n"),
        ("\ttab\n", "tab\n", "tab\n"),
        ("\t  both\n", "  both\n", "both\n"),
        ("none\n", "none\n", "none\n"),
    ] {
        let (_guard, app) = editing("a.txt", before, cx);
        press(&app, &["end", "shift-tab"], cx);
        assert_eq!(app.editor_text(cx).as_deref(), Some(once));
        press(&app, &["shift-tab"], cx);
        assert_eq!(app.editor_text(cx).as_deref(), Some(twice));
        app.type_key("x", Some("x"), cx);
        let typed = twice.replace('\n', "x\n");
        assert_eq!(app.editor_text(cx), Some(typed), "the cursor stays at the end of its line");
    }
}

// Breaks (bug): lines of different indents move apart or not at all, one key needs several undos, or typing after the
// undo replaces the indentation.
#[gpui_kit::test]
fn shift_tab_over_lines_of_different_indents_is_one_undo_step(cx: &mut TestAppContext) {
    let before = "  é two\n\n      six\nnone\n\ttab\n  not selected\n";
    let (_guard, app) = editing("a.txt", before, cx);
    app.type_key("y", Some("y"), cx);
    press(&app, &["backspace", "shift-down", "shift-down", "shift-down", "shift-down", "shift-end", "shift-tab"], cx);
    let after = "é two\n\n  six\nnone\ntab\n  not selected\n";
    assert_eq!(app.editor_text(cx).as_deref(), Some(after));
    press(&app, &["ctrl-z"], cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some(before));
    for redo in ["ctrl-y", "ctrl-shift-z"] {
        press(&app, &[redo], cx);
        assert_eq!(app.editor_text(cx).as_deref(), Some(after), "{redo}");
        press(&app, &["ctrl-z"], cx);
        assert_eq!(app.editor_text(cx).as_deref(), Some(before));
    }
    press(&app, &["ctrl-y"], cx);
    press(&app, &["ctrl-z", "ctrl-home", "end", "shift-tab", "ctrl-z"], cx);
    app.type_key("x", Some("x"), cx);
    assert_eq!(app.editor_text(cx), Some(before.replacen("two", "twox", 1)), "the cursor is back at its place");
}

#[gpui_kit::test]
fn tab_in_a_line_and_enter_after_a_bracket_write_four_spaces(cx: &mut TestAppContext) {
    let (_guard, app) = editing("a.rs", "ab\n", cx);
    press(&app, &["right", "tab"], cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("a    b\n"));
    press(&app, &["ctrl-z"], cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("ab\n"));
    press(&app, &["home", "shift-right", "tab"], cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("    ab\n"), "a selection inside a line moves its line");

    let (_guard, app) = editing("b.rs", "fn a() {\n}\n", cx);
    press(&app, &["end", "enter"], cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("fn a() {\n    \n}\n"));
    // The kit lines a new line up with a deeper line below it.
    let (_guard, app) = editing("c.rs", "fn a() {\n  b();\n}\n", cx);
    press(&app, &["end", "enter"], cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("fn a() {\n  \n  b();\n}\n"));
}

// Breaks (bug, data loss): after a click into a file, its find field or a large file's view the window's keys still act
// on the terminal used before: the close key ends its shell.
fn after_a_click_into_a_file_the_window_keys_act_on_it(
    cx: &mut TestAppContext,
    system: System,
    [close, next, split, find]: [&'static str; 4],
) {
    let (_guard, folder) = two_files();
    std::fs::write(folder.join("big.log"), numbered_lines(100)).unwrap();
    let _home = init_on_once(cx, WITH_TERMINAL, system);
    let app = window_only(cx, Some(&folder));
    large_setup(cx, size_limit(100), BLOCK);
    for (name, text) in [("a.txt", "hello\nworld\n"), ("b.txt", "second\n")] {
        app.keep_open(&folder.join(name), text, cx);
    }
    app.click("kind-terminal", cx);
    app.wait_for_shells(cx);
    app.frame(cx);
    let files = |cx: &mut TestAppContext| {
        let is_shell = |tab: &String| tab.starts_with("sh ");
        app.panels(cx).into_iter().find(|panel| !panel.tabs.iter().any(is_shell)).expect("the files' panel")
    };
    let from_the_terminal_to_the_text = |cx: &mut TestAppContext| {
        app.select_tab("sh 1", cx);
        app.frame(cx);
        app.click_text(cx);
    };
    let shell_is_there = |cx: &mut TestAppContext| app.panels(cx).iter().any(|p| p.tabs.iter().any(|t| t == "sh 1"));
    let press = |key: &str, cx: &mut TestAppContext| {
        app.keys(key, cx);
        app.frame(cx);
    };

    from_the_terminal_to_the_text(cx);
    press(next, cx);
    assert_eq!(files(cx).active, "a.txt", "{next}");

    from_the_terminal_to_the_text(cx);
    press(split, cx);
    assert_eq!(app.panels(cx).len(), 2, "{split}: a panel of files has no second one");

    from_the_terminal_to_the_text(cx);
    press(close, cx);
    app.wait_until("a.txt to close", cx, |_, cx| files(cx).tabs == ["b.txt"]);
    assert!(shell_is_there(cx), "{close}");

    app.keep_open(&folder.join("a.txt"), "hello\nworld\n", cx);
    app.click_text(cx);
    press(find, cx);
    app.select_tab("sh 1", cx);
    app.frame(cx);
    app.click("find-field", cx);
    app.frame(cx);
    press(close, cx);
    app.wait_until("a.txt to close from its find field", cx, |_, cx| files(cx).tabs == ["b.txt"]);
    assert!(shell_is_there(cx), "{close} in the find field");

    app.open_kept(&folder.join("big.log"), cx);
    app.wait_for_rows(cx);
    from_the_terminal_to_the_text(cx);
    press(close, cx);
    app.wait_until("big.log to close", cx, |_, cx| files(cx).tabs == ["b.txt"]);
    assert!(shell_is_there(cx), "{close} in the large view");
}

#[gpui_kit::test]
fn linux_keys_after_a_click_into_a_file_act_on_it(cx: &mut TestAppContext) {
    let keys = ["ctrl-w", "ctrl-pagedown", "ctrl-\\", "ctrl-f"];
    after_a_click_into_a_file_the_window_keys_act_on_it(cx, System::Linux, keys);
}

#[gpui_kit::test]
fn macos_keys_after_a_click_into_a_file_act_on_it(cx: &mut TestAppContext) {
    let keys = ["cmd-w", "cmd-}", "cmd-\\", "cmd-f"];
    after_a_click_into_a_file_the_window_keys_act_on_it(cx, System::Macos, keys);
}
