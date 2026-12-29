//! Terminal's keys as rows: what each system binds, and which keys stay the program's.

use std::cell::Cell;
use std::sync::Arc;

use ::frame::registry::Launch;
use ::frame::test_support::{set_keyboard_layout, shortcut_sections};
use contract::points::Shortcuts;
use contract::shortcuts::{self, Act, Keys, PerSystem, Row, Section, ShortcutSet};
use contract::{Component, Contributes, Point as _, Start, VERSION};
use gpui_kit::component::IconName;
use gpui_kit::{OperatingSystem, actions};
use simple_ide::COMPONENTS;
use terminal_component::test_support::keeps;
use workbench::shortcuts::System;

use super::*;
use crate::frame::process_init::{init_on_once, init_on_once_with, window_only};

const TERMINAL: &[Component] = &[terminal_component::COMPONENT];

/// (key, action, context) of every binding of a `terminal::` action.
fn terminal_bindings(cx: &mut TestAppContext) -> Vec<(String, String, String)> {
    cx.update(|cx| {
        let keymap = cx.key_bindings();
        let mut found: Vec<_> = keymap
            .borrow()
            .bindings()
            .filter_map(|binding| {
                let action = binding.action().name().strip_prefix("terminal::")?.to_string();
                let keys: Vec<String> =
                    binding.keystrokes().iter().map(|key| key.unparse(OperatingSystem::Mac)).collect();
                let context = binding.predicate().map_or_else(String::new, |predicate| predicate.to_string());
                Some((keys.join(" "), action, context))
            })
            .collect();
        found.sort();
        found
    })
}

fn binds_its_own_keys(cx: &mut TestAppContext, system: System, own: &[(&str, &str)]) {
    let (_guard, folder) = dir();
    let _home = init_on_once(cx, TERMINAL, system);
    let _first = window_only(cx, Some(&folder));
    let _second = window_only(cx, Some(&folder));
    let mut expected: Vec<(String, String, String)> = own
        .iter()
        .chain(&[("shift-tab", "SendBackTab"), ("tab", "SendTab")])
        .map(|&(key, action)| (key.to_string(), action.to_string(), "Terminal".to_string()))
        .collect();
    expected.sort();
    assert_eq!(terminal_bindings(cx), expected);
}

// Break (bug), the four below: a key is lost or bound twice, a Cmd key stays bound on Linux, or the Windows list is
// wrong.
#[gpui_kit::test]
fn macos_binds_its_own_terminal_keys_and_no_other(cx: &mut TestAppContext) {
    binds_its_own_keys(cx, System::Macos, &[("cmd-c", "CopySelection"), ("cmd-v", "PasteClipboard")]);
}

#[gpui_kit::test]
fn windows_binds_its_own_terminal_keys_and_no_other(cx: &mut TestAppContext) {
    let own = [
        ("ctrl-c", "CopyOrInterrupt"),
        ("ctrl-insert", "CopySelection"),
        ("ctrl-shift-c", "CopySelection"),
        ("ctrl-shift-v", "PasteClipboard"),
        ("ctrl-v", "PasteClipboard"),
        ("shift-insert", "PasteClipboard"),
    ];
    binds_its_own_keys(cx, System::Windows, &own);
}

#[gpui_kit::test]
fn linux_binds_its_own_terminal_keys_and_no_other(cx: &mut TestAppContext) {
    let own = [
        ("ctrl-insert", "CopySelection"),
        ("ctrl-shift-c", "CopySelection"),
        ("ctrl-shift-v", "PasteClipboard"),
        ("shift-insert", "PasteClipboard"),
    ];
    binds_its_own_keys(cx, System::Linux, &own);
}

#[gpui_kit::test]
fn terminal_off_binds_no_terminal_key(cx: &mut TestAppContext) {
    let _home = init_on_once_with(cx, TERMINAL, &Choices::off(&["terminal"]), System::Linux);
    assert_eq!(terminal_bindings(cx), []);
}

// Break (bug): with Windows' keys Ctrl+C no longer stops a program, or does not copy a selection, or Ctrl+V does not
// paste.
#[gpui_kit::test]
fn windows_ctrl_c_copies_or_interrupts_and_ctrl_v_pastes(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    // With the file tree beside it the terminal is where the drag below goes.
    let _home = init_on_once(cx, COMPONENTS, System::Windows);
    let app = window_only(cx, Some(&folder));
    app.run("sleep 100", cx);
    app.wait_for_text("sleep 100", cx);
    let mut window = VisualTestContext::from_window(app.window.into(), cx);
    window.simulate_mouse_down(point(px(290.), px(70.)), MouseButton::Left, Modifiers::default());
    window.simulate_mouse_move(point(px(1270.), px(765.)), MouseButton::Left, Modifiers::default());
    window.simulate_mouse_up(point(px(1270.), px(765.)), MouseButton::Left, Modifiers::default());
    app.keys("ctrl-c", cx);
    let copied = cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
    assert!(copied.contains("sleep 100"), "the selection is on the clipboard: {copied:?}");
    assert!(!app.terminal_text(cx).contains("^C"), "the copy interrupted");
    app.keys("ctrl-c", cx);
    app.run("echo back", cx);
    app.wait_for_line("back", cx);
    cx.write_to_clipboard(ClipboardItem::new_string("echo pasted".into()));
    app.keys("ctrl-v", cx);
    app.wait_for_text("echo pasted", cx);
}

// Break (bug): a row of an off part stays, or a row of section 5 is missing or out of its section.
#[test]
fn the_rows_come_and_go_with_the_terminal() {
    let sections = |choices: &Choices| {
        let facts = Arc::new(crate::frame::test_facts(&[]));
        let launch = Launch::prepare(TERMINAL, choices, facts).expect("the parts pass");
        let mut sections = shortcut_sections(&launch);
        sections.retain(|(id, _)| ["general", "terminal", "command-line"].contains(id));
        sections
    };
    assert_eq!(
        sections(&Choices::all_on()),
        [
            ("general", vec!["open-project", "open-folder", "toggle-terminal", "new-terminal"]),
            ("terminal", vec!["terminal-copy", "terminal-paste", "terminal-scroll", "agent-new-line", "terminal-tab"]),
            (
                "command-line",
                vec![
                    "shell-stop",
                    "shell-search",
                    "shell-line-ends",
                    "shell-word",
                    "shell-delete-word-before",
                    "shell-delete-word-after",
                    "shell-delete-to-start",
                    "shell-delete-to-end",
                ]
            ),
        ]
    );
    assert_eq!(sections(&Choices::off(&["terminal"])), [("general", vec!["open-project", "open-folder"])]);
}

// Break (bug): the app takes a key that the program in the terminal would receive, or the terminal keeps a key that
// sends the program nothing, so that the app's own key is dead there.
#[test]
fn a_terminal_keeps_the_keys_its_program_receives() {
    const TO_THE_PROGRAM: &str = "In a terminal {key} goes to the program.";
    let kept = [
        "ctrl-a",
        "ctrl-z",
        "ctrl-space",
        "ctrl-@",
        "ctrl-2",
        "ctrl-[",
        "ctrl-]",
        "ctrl-^",
        "ctrl-6",
        "ctrl-_",
        "ctrl-/",
        "alt-d",
        "alt-shift-d",
        "alt-`",
        "alt-space",
    ];
    for key in kept {
        assert_eq!(keeps(key), Some(TO_THE_PROGRAM), "{key}");
    }
    assert_eq!(keeps("ctrl-r"), Some("In a terminal {key} searches the commands typed before."));
    assert_eq!(keeps("ctrl-w"), Some("In a terminal {key} deletes a word."));
    assert_eq!(keeps("ctrl-\\"), Some("In a terminal {key} goes to the program and stops it."));

    let left = [
        "ctrl-`",
        "ctrl-~",
        "ctrl-=",
        "ctrl-,",
        "ctrl-.",
        "ctrl-1",
        "ctrl-shift-e",
        "ctrl-alt-a",
        "cmd-a",
        "cmd-shift-e",
        "f1",
        "ctrl-f4",
        "alt-f4",
        "ctrl-left",
        "alt-left",
        "alt-backspace",
        "ctrl-pageup",
        "ctrl-pagedown",
        "ctrl-home",
        "ctrl-insert",
        "ctrl-delete",
        "ctrl-enter",
        "ctrl-tab",
        "escape",
        "shift-enter",
    ];
    for key in left {
        assert_eq!(keeps(key), None, "{key}");
    }
}

thread_local! {
    static ACTS_RUN: Cell<usize> = const { Cell::new(0) };
}

actions!(kept_probe, [InWindow]);

fn probe(start: &mut Start) {
    start.contribute::<Shortcuts>(PROBE_ROWS);
}

const PROBE_ROWS: ShortcutSet = ShortcutSet {
    // Before the frame's sections: its rows have some of these keys too, and the first row keeps a key.
    sections: &[Section { id: "probe", name: "A section", line: "", order: 5 }],
    rows: &[Row {
        id: "probe-window",
        section: "probe",
        place: shortcuts::WINDOW,
        name: "A row",
        note: PerSystem::same(""),
        keys: Keys::Changeable {
            defaults: PerSystem::same(&["ctrl-w", "ctrl-r", "ctrl-\\", "alt-d", "ctrl-f4", "ctrl-pagedown"]),
            acts: &[Act::Action { context: Some("Window"), make: |_| Box::new(InWindow) }],
        },
    }],
    ..ShortcutSet::NONE
};

const PROBE: Component = Component {
    id: "probe",
    name: "A part",
    icon: IconName::FolderOpen,
    written_for: VERSION,
    can_run: None,
    keeps: None,
    requires: &[],
    replaces: None,
    contributes: &[Contributes { point: Shortcuts::ID, what: "Settings: rows" }],
    start: probe,
};

static WITH_PROBE: &[Component] = &[terminal_component::COMPONENT, PROBE];

// Break (bug): an app-wide key eats a program's key, or a key the app has there reaches the program too.
#[gpui_kit::test]
fn a_program_gets_its_keys_and_the_app_the_others(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::write(folder.join("raw"), "stty raw -echo\nprintf READY\ncat -v\n").unwrap();
    let _home = init_on_once(cx, WITH_PROBE, System::Linux);
    cx.update(|cx| {
        cx.on_action(|_: &InWindow, _| ACTS_RUN.set(ACTS_RUN.get() + 1));
    });
    let app = window_only(cx, Some(&folder));
    app.run("sh raw", cx);
    app.wait_for_text("READY", cx);
    ACTS_RUN.set(0);
    // The test platform gives no character with Alt, a system does: `->d` is that character.
    for key in ["ctrl-w", "ctrl-r", "ctrl-\\", "alt-d->d"] {
        app.keys(key, cx);
        assert_eq!(ACTS_RUN.get(), 0, "{key} ran the app's act");
    }
    for (ran, key) in [(1, "ctrl-f4"), (2, "ctrl-pagedown")] {
        app.keys(key, cx);
        assert_eq!(ACTS_RUN.get(), ran, "{key}");
    }
    app.keys("z", cx);
    // Nothing stands between the last kept key and the `z`: the two keys of the app sent the program nothing.
    app.wait_for_text("READY^W^R^\\^[dz", cx);
}

// Break (bug): the key goes to the program, showing the terminal again starts a new shell, or with two panels one is
// hidden without the list.
#[gpui_kit::test]
fn ctrl_backtick_hides_and_shows_the_terminal_and_lists_two_panels(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let _home = init_on_once(cx, TERMINAL, System::Linux);
    let app = window_only(cx, Some(&folder));
    let shell = |cx: &mut TestAppContext| cx.update(|cx| app.shell(cx).map(|view| view.entity_id()));
    assert!(app.terminal_focused(cx));
    let first_shell = shell(cx);
    app.keys("ctrl-`", cx);
    app.frame(cx);
    assert!(app.shown_panels(cx).is_empty());
    app.keys("ctrl-`", cx);
    app.frame(cx);
    assert!(app.terminal_focused(cx));
    assert_eq!(shell(cx), first_shell);

    app.split(app.panels(cx)[0].id, cx);
    app.keys("ctrl-`", cx);
    app.frame(cx);
    assert!(app.list(cx).is_some());
    app.keys("ctrl-`", cx);
    app.frame(cx);
    assert!(app.list(cx).is_none());
    assert_eq!(app.shown_panels(cx).len(), 2);
}

// Break (bug): the default never matches the key, or the key acts in a window without a folder.
#[gpui_kit::test]
fn ctrl_tilde_opens_a_terminal_from_a_terminal_and_from_the_tree(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    // A folder's row takes the tree's focus and opens no tab.
    std::fs::create_dir(folder.join("sub")).unwrap();
    let _home = init_on_once(cx, COMPONENTS, System::Linux);
    let app = window_only(cx, Some(&folder));
    assert!(app.terminal_focused(cx));
    app.keys("ctrl-~", cx);
    app.wait_for_shells(cx);
    assert_eq!(app.tabs(cx), ["sh 1", "sh 2"]);
    app.click(("row", 0_usize), cx);
    assert!(!app.terminal_focused(cx));
    app.keys("ctrl-~", cx);
    app.wait_for_shells(cx);
    assert_eq!(app.tabs(cx), ["sh 1", "sh 2", "sh 3"]);

    let empty = window_only(cx, None);
    empty.keys("ctrl-~", cx);
    assert!(empty.panels(cx).is_empty());
}

// Break (bug): a key of a part that is off still acts.
#[gpui_kit::test]
fn terminal_off_leaves_the_two_window_keys_dead(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::create_dir(folder.join("sub")).unwrap();
    let _home = init_on_once_with(cx, COMPONENTS, &Choices::off(&["terminal"]), System::Linux);
    let app = window_only(cx, Some(&folder));
    app.click(("row", 0_usize), cx);
    app.keys("ctrl-` ctrl-~", cx);
    app.frame(cx);
    assert!(app.panels(cx).is_empty() && app.list(cx).is_none());
}

// Break (bug): under a Ukrainian layout, where the two keys arrive as other signs, they are dead or the terminal
// takes them.
#[gpui_kit::test]
fn the_window_keys_act_under_a_ukrainian_layout(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::write(folder.join("raw"), "stty raw -echo\nprintf READY\ncat -v\n").unwrap();
    let _home = init_on_once(cx, TERMINAL, System::Linux);
    let app = window_only(cx, Some(&folder));
    app.run("sh raw", cx);
    app.wait_for_text("READY", cx);
    cx.update(|cx| set_keyboard_layout("Ukrainian", cx));
    app.keys("ctrl-'", cx);
    app.frame(cx);
    assert!(app.shown_panels(cx).is_empty());
    app.keys("ctrl-'", cx);
    app.frame(cx);
    assert!(app.terminal_focused(cx));
    app.keys("ctrl-^", cx);
    app.wait_for_shells(cx);
    assert_eq!(app.tabs(cx), ["sh 1", "sh 2"]);
    app.select_tab("sh 1", cx);
    app.keys("z", cx);
    // A `ctrl-^` sent to the program would stand between the two.
    app.wait_for_text("READYz", cx);
}
