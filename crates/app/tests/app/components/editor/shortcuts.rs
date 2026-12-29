//! The Editor's rows: what each system binds for them, and what its keys do.

use editor_component::test_support::{Hold, Step};
use gpui_kit::OperatingSystem;
use workbench::shortcuts::System;

use super::large::{BLOCK, CAP, folder_with, large_setup, numbered_lines, size_limit};
use super::large_select::keep_clipboard;
use super::*;
use crate::frame::process_init::{init_on_once, window_only};

/// (action, key, context) of every binding of the Editor's actions and of the kit's find keys it has rows for.
fn bound(cx: &mut TestAppContext) -> Vec<(String, String, String)> {
    cx.update(|cx| {
        let keymap = cx.key_bindings();
        let mut found: Vec<_> = keymap
            .borrow()
            .bindings()
            .filter_map(|binding| {
                let name = binding.action().name();
                let context = binding.predicate().map_or_else(String::new, |predicate| predicate.to_string());
                let editors = name.starts_with("editor_text::")
                    || name.starts_with("editor_large::")
                    || ["input::Search", "input::Replace"].contains(&name)
                    || (name == "input::Escape" && context == "LargeText");
                if !editors {
                    return None;
                }
                let keys: Vec<String> =
                    binding.keystrokes().iter().map(|key| key.unparse(OperatingSystem::Mac)).collect();
                Some((name.to_string(), keys.join(" "), context))
            })
            .collect();
        found.sort();
        found
    })
}

fn rows(context: &str, rows: &[(&str, &str)]) -> Vec<(String, String, String)> {
    rows.iter().map(|(action, key)| (action.to_string(), key.to_string(), context.to_string())).collect()
}

fn expected(system: System) -> Vec<(String, String, String)> {
    let mac = system == System::Macos;
    let pick = |macos: &'static [(&'static str, &'static str)], pc: &'static [(&'static str, &'static str)]| {
        if mac { macos } else { pc }
    };
    let mut all = rows("TextItem", pick(&[("editor_text::Save", "cmd-s")], &[("editor_text::Save", "ctrl-s")]));
    all.extend(rows("Input || LargeText", pick(&[("input::Search", "cmd-f")], &[("input::Search", "ctrl-f")])));
    all.extend(rows(
        "Input",
        pick(&[("input::Replace", "alt-cmd-f"), ("input::Replace", "cmd-shift-f")], &[("input::Replace", "ctrl-h")]),
    ));
    all.extend(rows(
        "TextItem || LargeText || Input",
        pick(
            &[("editor_text::NextMatch", "cmd-g"), ("editor_text::PreviousMatch", "cmd-shift-g")],
            &[("editor_text::NextMatch", "f3"), ("editor_text::PreviousMatch", "shift-f3")],
        ),
    ));
    all.extend(rows(
        "TextItem",
        pick(&[("editor_text::TogglePreview", "cmd-shift-v")], &[("editor_text::TogglePreview", "ctrl-shift-v")]),
    ));
    let large = [
        ("input::Escape", "escape"),
        ("editor_large::LineUp", "up"),
        ("editor_large::LineDown", "down"),
        ("editor_large::PageUp", "pageup"),
        ("editor_large::PageDown", "pagedown"),
        ("editor_large::SelectUp", "shift-up"),
        ("editor_large::SelectDown", "shift-down"),
        ("editor_large::SelectPageUp", "shift-pageup"),
        ("editor_large::SelectPageDown", "shift-pagedown"),
        ("editor_large::SelectHome", "shift-home"),
        ("editor_large::SelectEnd", "shift-end"),
    ];
    all.extend(rows("LargeText", &large));
    all.extend(rows(
        "LargeText",
        pick(
            &[
                ("editor_large::First", "cmd-up"),
                ("editor_large::Last", "cmd-down"),
                ("editor_large::SelectFirst", "cmd-shift-up"),
                ("editor_large::SelectLast", "cmd-shift-down"),
                ("editor_large::SelectAll", "cmd-a"),
                ("editor_large::Copy", "cmd-c"),
            ],
            &[
                ("editor_large::First", "ctrl-home"),
                ("editor_large::Last", "ctrl-end"),
                ("editor_large::SelectFirst", "ctrl-shift-home"),
                ("editor_large::SelectLast", "ctrl-shift-end"),
                ("editor_large::SelectAll", "ctrl-a"),
                ("editor_large::Copy", "ctrl-c"),
                ("editor_large::Copy", "ctrl-insert"),
            ],
        ),
    ));
    all.sort();
    all
}

// Breaks (bug): a lost key; a Cmd key left on Linux; macOS Replace loses one of its two; a key bound per window.
// One test per system: a second init in one app keeps the first one's fixed bindings.
fn binds_the_keys_of(system: System, cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let _home = init_on_once(cx, TREE_AND_EDITOR, system);
    let _first = window_only(cx, Some(&folder));
    let _second = window_only(cx, Some(&folder));
    assert_eq!(bound(cx), expected(system), "{system:?}");
}

#[gpui_kit::test]
fn macos_binds_the_editors_keys_and_no_other(cx: &mut TestAppContext) {
    binds_the_keys_of(System::Macos, cx);
}

#[gpui_kit::test]
fn windows_binds_the_editors_keys_and_no_other(cx: &mut TestAppContext) {
    binds_the_keys_of(System::Windows, cx);
}

#[gpui_kit::test]
fn linux_binds_the_editors_keys_and_no_other(cx: &mut TestAppContext) {
    binds_the_keys_of(System::Linux, cx);
}

fn on(cx: &mut TestAppContext, system: System, folder: &Path) -> (tempfile::TempDir, Fixture) {
    let home = init_on_once(cx, TREE_AND_EDITOR, system);
    let app = window_only(cx, Some(folder));
    app.wait_for_files("listing", cx, |a, cx| !a.tree_names(cx).is_empty());
    (home, app)
}

/// Breaks (bug): the large view's Copy left behind the Text row; Save that writes a large file.
fn copy_and_select_all(system: System, select_all: &'static str, copies: &[&'static str], cx: &mut TestAppContext) {
    let text = numbered_lines(2_000);
    let (_guard, folder) = folder_with(&[("big.log", text.as_bytes()), ("a.txt", b"short\n")]);
    let (_home, app) = on(cx, system, &folder);
    large_setup(cx, size_limit(100), BLOCK);

    app.keep_open(&folder.join("a.txt"), "short\n", cx);
    for copy in copies {
        app.type_key(select_all, None, cx);
        assert_eq!(app.copy_by(copy, cx), "short\n", "{system:?} {copy} in a small file");
    }

    let big = folder.join("big.log");
    let written = std::fs::metadata(&big).unwrap().modified().unwrap();
    app.open_kept(&big, cx);
    app.wait_for_rows(cx);
    app.wait_for_scan(cx);
    app.frame(cx);
    keep_clipboard(cx);
    for copy in copies {
        app.view_key(select_all, cx);
        assert_eq!(app.copy_by(copy, cx), text, "{system:?} {copy} in a large file");
    }
    app.view_key(if system == System::Macos { "cmd-s" } else { "ctrl-s" }, cx);
    assert_eq!(std::fs::metadata(&big).unwrap().modified().unwrap(), written, "{system:?}: nothing is saved");
}

#[gpui_kit::test]
fn macos_copy_and_select_all_keys_act_in_a_small_and_a_large_file(cx: &mut TestAppContext) {
    copy_and_select_all(System::Macos, "cmd-a", &["cmd-c"], cx);
}

#[gpui_kit::test]
fn windows_copy_and_select_all_keys_act_in_a_small_and_a_large_file(cx: &mut TestAppContext) {
    copy_and_select_all(System::Windows, "ctrl-a", &["ctrl-c", "ctrl-insert"], cx);
}

#[gpui_kit::test]
fn linux_copy_and_select_all_keys_act_in_a_small_and_a_large_file(cx: &mut TestAppContext) {
    copy_and_select_all(System::Linux, "ctrl-a", &["ctrl-c", "ctrl-insert"], cx);
}

// Breaks (bug): the kit's own key wins over the rows, so one of macOS's two Replace keys opens no replace row.
#[gpui_kit::test]
fn both_replace_keys_of_macos_open_the_replace_row(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let (_home, app) = on(cx, System::Macos, &folder);
    app.keep_open(&folder.join("a.txt"), "hello\nworld\n", cx);
    for key in ["alt-cmd-f", "cmd-shift-f"] {
        app.type_key(key, None, cx);
        assert_eq!(app.find_bar(cx), (true, true), "{key}");
        app.type_key("escape", None, cx);
    }
    assert_eq!(app.editor_text(cx).as_deref(), Some("hello\nworld\n"));
}

const WITH_TERMINAL: &[contract::Component] =
    &[file_tree_component::COMPONENT, editor_component::COMPONENT, terminal_component::COMPONENT];
/// Three matches of `needle`, in a file long enough to be large under the tests' limit.
fn three_needles() -> String {
    format!("one needle\ntwo needle\nthree needle\n{}", "filler\n".repeat(30))
}

impl Fixture {
    fn wait_for_match(&self, expected: &str, what: &str, cx: &mut TestAppContext) {
        self.wait_within(CAP, &format!("{what}: {expected}"), cx, |app, cx| {
            app.text_view(cx, |view, cx| view.find_status(cx)).flatten().is_some_and(|words| words.text == expected)
        });
    }

    fn steps_both_ways(&self, focus: &str, cx: &mut TestAppContext) {
        self.type_key("f3", None, cx);
        self.wait_for_match("2/3", focus, cx);
        self.type_key("shift-f3", None, cx);
        self.wait_for_match("1/3", focus, cx);
    }

    fn steps_through_the_matches(&self, tab: &str, cx: &mut TestAppContext) {
        self.type_key("ctrl-f", None, cx);
        self.paste("needle", cx);
        self.wait_for_match("1/3", "typed", cx);
        self.steps_both_ways("in the find field", cx);
        self.click_text(cx);
        self.steps_both_ways("in the text", cx);
        self.select_tab(tab, cx);
        self.steps_both_ways("after a click on the tab", cx);
        self.type_key("escape", None, cx);
        assert!(!self.shows("find-bar", cx), "{tab}: Escape closes the bar");
        self.type_key("f3", None, cx);
        self.type_key("shift-f3", None, cx);
        assert!(!self.shows("find-bar", cx), "{tab}: no step opens a bar");
    }
}

// Breaks (bug): a dead key in the large view's field, with the focus on the tab or in a text; a step that opens a bar;
// the app takes a program's F3.
#[gpui_kit::test]
fn next_and_previous_step_through_the_matches_of_a_small_and_a_large_file(cx: &mut TestAppContext) {
    let text = three_needles();
    let (_guard, folder) = folder_with(&[("big.log", text.as_bytes()), ("a.txt", b"a needle\nneedle\nneedle\n")]);
    std::fs::write(folder.join("r"), "stty raw -echo\necho ready\nhead -c 3 | od -An -tx1 > got\nstty sane\n").unwrap();
    let _home = init_on_once(cx, WITH_TERMINAL, System::Linux);
    let app = window_only(cx, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| !a.tree_names(cx).is_empty());
    large_setup(cx, size_limit(100), BLOCK);
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();

    app.keep_open(&folder.join("a.txt"), "a needle\nneedle\nneedle\n", cx);
    app.steps_through_the_matches("a.txt", cx);

    app.open_kept(&folder.join("big.log"), cx);
    app.wait_for_rows(cx);
    app.wait_for_scan(cx);
    app.frame(cx);
    app.steps_through_the_matches("big.log", cx);

    app.click("new-terminal", cx);
    app.wait_for_shells(cx);
    app.run("sh r", cx);
    app.wait_for_text("ready", cx);
    app.keys("f3", cx);
    let got = folder.join("got");
    app.wait_until("the bytes", cx, |_, _| std::fs::read_to_string(&got).is_ok_and(|got| got == " 1b 4f 52\n"));
}

// Breaks (bug): a preview of a file that is not Markdown, or one turned on behind Compare; the focus lost by the switch;
// a terminal's paste lost to the app.
#[gpui_kit::test]
fn the_preview_key_switches_a_markdown_tab_and_nothing_else(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::write(folder.join("a.md"), "# Title\n").unwrap();
    std::fs::write(folder.join("b.txt"), "plain\n").unwrap();
    let _home = init_on_once(cx, WITH_TERMINAL, System::Linux);
    let app = window_only(cx, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| !a.tree_names(cx).is_empty());
    let preview = |app: &Fixture, cx: &mut TestAppContext| {
        app.type_key("ctrl-shift-v", None, cx);
        app.shows("markdown-preview", cx)
    };

    app.keep_open(&folder.join("b.txt"), "plain\n", cx);
    assert!(!preview(&app, cx), "not Markdown");
    assert_eq!(app.editor_text(cx).as_deref(), Some("plain\n"));

    app.keep_open(&folder.join("a.md"), "# Title\n", cx);
    assert!(preview(&app, cx), "the preview");
    assert!(!preview(&app, cx), "the source again");
    app.type_key("z", Some("z"), cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("z# Title\n"), "the keys stayed in the tab");

    std::fs::write(folder.join("a.md"), "# Other\n").unwrap();
    app.type_key("ctrl-s", None, cx);
    app.wait_until("the toast", cx, |app, cx| {
        app.shown_notices(cx).iter().any(|notice| notice.actions.iter().any(|action| action == "Compare"))
    });
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    let hold = cx.update(|cx| Hold::new(Step::Look, cx));
    app.press_compare(cx);
    app.wait_until("the read", cx, |_, _| hold.arrived() > 0);
    assert!(preview(&app, cx), "the text and its button are still there");
    assert!(!preview(&app, cx), "the source again");
    drop(hold);
    app.wait_until("the disk's version", cx, |app, cx| app.compared(cx).is_some());
    assert!(!preview(&app, cx), "in Compare");
    app.click("compare-back", cx);
    app.wait_to_leave_compare(cx);
    assert!(!app.shows("markdown-preview", cx), "the key in Compare changed nothing");

    app.click("new-terminal", cx);
    app.wait_for_shells(cx);
    cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string("pasted".into())));
    app.keys("ctrl-shift-v", cx);
    app.wait_for_text("pasted", cx);
    app.select_tab("a.md", cx);
    assert!(!app.shows("markdown-preview", cx), "the terminal's key is the terminal's");
}
