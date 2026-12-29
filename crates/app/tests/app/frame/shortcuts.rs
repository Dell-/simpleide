//! The keys as rows: what the frame and the parts give, merged.

use std::cell::RefCell;
use std::sync::Arc;

use ::frame::registry::{ExecutableLaunchFacts, Launch};
use ::frame::test_support::{set_keyboard_layout, shortcut_keys, shortcut_sections, shortcuts_left_out};
use component_set::Choices;
use contract::points::Shortcuts;
use contract::shortcuts::{self, Act, Keys, More, PerSystem, Place, Row, Section, ShortcutSet, WindowAct};
use contract::{Component, Contributes, Point as _, Start, VERSION};
use gpui_kit::component::IconName;
use gpui_kit::component::input::{Copy, Cut, Delete, Paste, Redo, SelectAll, Undo};
use gpui_kit::{Action as _, App, Keystroke, OperatingSystem, TestAppContext, actions};
use simple_ide::COMPONENTS;
use workbench::shortcuts::{Key, System};

use super::process_init::{init_on_once, init_on_once_with, window_only};
use super::*;

pub(super) mod changes;

const ACTS: &[Act] = &[Act::Window(WindowAct::FocusSideView)];

const fn row(id: &'static str, section: &'static str) -> Row {
    Row {
        id,
        section,
        place: shortcuts::WINDOW,
        name: "A row",
        note: PerSystem::same(""),
        keys: Keys::Changeable { defaults: PerSystem::same(&[]), acts: ACTS },
    }
}

const fn section(id: &'static str) -> Section {
    Section { id, name: "A section", line: "", order: 30 }
}

fn alpha(start: &mut Start) {
    start.contribute::<Shortcuts>(ShortcutSet {
        sections: const { &[section("alpha")] },
        rows: const { &[row("alpha-row", "alpha"), row("alpha-tab", shortcuts::TABS), row("alpha-lost", "tabz")] },
        more: const { &[More::Acts { row: "nowhere", acts: ACTS }] },
        ..ShortcutSet::NONE
    });
}

fn zulu(start: &mut Start) {
    start.contribute::<Shortcuts>(ShortcutSet {
        sections: const { &[section("zulu")] },
        rows: const { &[row("zulu-row", "zulu"), row("zulu-tab", shortcuts::TABS)] },
        ..ShortcutSet::NONE
    });
}

pub(super) const fn part(id: &'static str, start: fn(&mut Start)) -> Component {
    Component {
        id,
        name: "A part",
        icon: IconName::FolderOpen,
        written_for: VERSION,
        can_run: None,
        keeps: None,
        requires: &[],
        replaces: None,
        contributes: &[Contributes { point: Shortcuts::ID, what: "Settings: rows" }],
        start,
    }
}

fn two_parts() -> Launch {
    let parts = [part("zulu", zulu), part("alpha", alpha)];
    Launch::prepare(&parts, &Choices::all_on(), Arc::new(ExecutableLaunchFacts::new(None))).expect("the parts pass")
}

// Break (bug): the page's order follows the order the parts are listed in, or a part's row or section goes before the
// frame's own, so the list moves between builds; a section with no row is drawn empty.
#[test]
fn sections_come_in_their_order_with_the_frames_rows_first() {
    let text = [
        "undo",
        "redo",
        "cut",
        "copy",
        "paste",
        "select-all",
        "move-cursor",
        "move-page",
        "move-word",
        "move-line-ends",
        "move-text-ends",
        "select-moving",
        "delete-character",
        "delete-word",
        "delete-line-ends",
        "indent",
        "add-cursor",
        "emoji",
    ];
    assert_eq!(
        shortcut_sections(&two_parts()),
        [
            ("general", vec!["open-project", "open-folder"]),
            ("tabs", vec!["close-tab", "next-tab", "previous-tab", "split-right", "tab-menu", "alpha-tab", "zulu-tab"]),
            ("alpha", vec!["alpha-row"]),
            ("zulu", vec!["zulu-row"]),
            ("text", text.to_vec()),
            ("lists", vec!["next-control", "press-button", "list-move", "cancel"]),
            ("window", vec!["quit", "minimize", "hide", "hide-others", "full-screen"]),
        ]
    );
}

// Break (bug): a mistyped section or row id drops the row with nothing to tell it.
#[test]
fn a_row_or_an_addition_that_has_no_home_is_told() {
    assert_eq!(shortcuts_left_out(&two_parts()), ["alpha-lost", "nowhere"]);
}

// Break (bug): a key the table accepts is spelled another way by gpui, so a bound key is not found as taken.
#[test]
fn a_key_is_spelled_as_gpui_spells_it() {
    let named = [
        "enter", "tab", "space", "escape", "backspace", "delete", "insert", "home", "end", "pageup", "pagedown", "up",
        "down", "left", "right", "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12",
    ];
    let signs = (b'!'..=b'~').map(|byte| char::from(byte).to_string());
    let keys: Vec<String> = named.iter().map(|key| key.to_string()).chain(signs).collect();
    let mut spelled = 0;
    for modifiers in 0..16 {
        let prefix: String = ["ctrl-", "alt-", "cmd-", "shift-"]
            .iter()
            .enumerate()
            .filter(|(bit, _)| modifiers & (1 << bit) != 0)
            .map(|(_, modifier)| *modifier)
            .collect();
        for key in &keys {
            let text = format!("{prefix}{key}");
            let Some(parsed) = Key::parse(&text) else { continue };
            let gpui = Keystroke::parse_with_os(&text, OperatingSystem::Mac).expect("gpui reads it").unparse(OperatingSystem::Mac);
            assert_eq!(parsed.as_str(), gpui, "{text}");
            spelled += 1;
        }
    }
    assert!(spelled > 500, "only {spelled} keys were compared");
}

thread_local! {
    static DONE: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn done() -> Vec<&'static str> {
    DONE.with(|done| done.take())
}

actions!(probe, [InWindow, InTree]);

/// What the acts of the probe rows and the sign rows run; every process init of the window tests registers it.
pub(super) fn handle_probe_acts(cx: &mut App) {
    cx.on_action(|_: &InWindow, _| DONE.with(|done| done.borrow_mut().push("window")));
    cx.on_action(|_: &InTree, _| DONE.with(|done| done.borrow_mut().push("tree")));
    cx.on_action(|_: &Tick, _| DONE.with(|done| done.borrow_mut().push("tick")));
    cx.on_action(|_: &Tilde, _| DONE.with(|done| done.borrow_mut().push("tilde")));
    cx.on_action(|_: &Brace, _| DONE.with(|done| done.borrow_mut().push("brace")));
    cx.on_action(|_: &Slash, _| DONE.with(|done| done.borrow_mut().push("slash")));
    cx.on_action(|_: &Dot, _| DONE.with(|done| done.borrow_mut().push("dot")));
}

fn probe(start: &mut Start) {
    start.contribute::<Shortcuts>(PROBE_ROWS);
}

fn keeps_f7(key: &str) -> Option<&'static str> {
    (key == "f7").then_some("{key} goes to the program.")
}

const IN_WINDOW: &[Act] = &[Act::Action { context: Some("Window"), make: |_| Box::new(InWindow) }];
const IN_TREE: &[Act] = &[Act::Action { context: Some("Tree"), make: |_| Box::new(InTree) }];

const fn probe_row(id: &'static str, place: &'static str, keys: &'static [&'static str], acts: &'static [Act]) -> Row {
    let keys = Keys::Changeable { defaults: PerSystem::same(keys), acts };
    Row { id, section: "probe", place, name: "A row", note: PerSystem::same(""), keys }
}

const PROBE_ROWS: ShortcutSet = ShortcutSet {
    sections: &[section("probe")],
    places: &[
        Place { id: "probe-tree", context: "Tree", keeps: None, bare_delete: false },
        Place { id: "probe-terminal", context: "Terminal", keeps: Some(keeps_f7), bare_delete: false },
    ],
    rows: &[
        probe_row("probe-window", shortcuts::WINDOW, &["f7", "f8"], IN_WINDOW),
        probe_row("probe-tree-row", "probe-tree", &["f8"], IN_TREE),
    ],
    ..ShortcutSet::NONE
};

const PROBE: Component = part("probe", probe);

pub(super) static WITH_PROBE: &[Component] = &[file_tree_component::COMPONENT, terminal_component::COMPONENT, PROBE];
pub(super) static TEXTS: &[Component] = &[file_tree_component::COMPONENT, editor_component::COMPONENT];

/// Every binding of the running keymap whose action has one of `names`: (action, key, context).
pub(super) fn bound(names: &[&str], cx: &mut TestAppContext) -> Vec<(String, String, String)> {
    bound_where(|name| names.contains(&name), cx)
}

fn bound_where(wanted: impl Fn(&str) -> bool, cx: &mut TestAppContext) -> Vec<(String, String, String)> {
    cx.update(|cx| {
        let keymap = cx.key_bindings();
        let mut found: Vec<_> = keymap
            .borrow()
            .bindings()
            .filter(|binding| wanted(binding.action().name()))
            .map(|binding| {
                let keys: Vec<String> =
                    binding.keystrokes().iter().map(|key| key.unparse(OperatingSystem::Mac)).collect();
                let context = binding.predicate().map_or_else(String::new, |predicate| predicate.to_string());
                (binding.action().name().to_string(), keys.join(" "), context)
            })
            .collect();
        found.sort();
        found
    })
}

fn text_actions() -> [&'static str; 6] {
    [Undo.name(), Redo.name(), Cut.name(), Copy.name(), Paste.name(), SelectAll.name()]
}

// Break (bug): each window binds the keys again, or a key of the kit that a row replaced is lost, so a text field no
// longer copies, pastes or undoes.
#[gpui_kit::test]
fn the_keys_are_bound_once_and_a_text_still_copies_pastes_and_undoes(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let file = folder.join("a.txt");
    std::fs::write(&file, "one").unwrap();
    let _home = init_on_once(cx, TEXTS, System::Linux);
    let app = window_only(cx, Some(&file));
    let _second = window_only(cx, None);

    let names = [&text_actions()[..], &[Delete.name()]].concat();
    let bindings = bound(&names, cx);
    let mut once = bindings.clone();
    once.dedup();
    assert_eq!(bindings, once, "a key is bound twice");

    app.wait_for_editor_text("one", cx);
    let copied = |cx: &mut TestAppContext| cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
    app.keys("ctrl-a ctrl-c", cx);
    assert_eq!(copied(cx), "one");
    app.keys("end ctrl-v", cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("oneone"));
    app.keys("ctrl-z", cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("one"));
    app.keys("ctrl-a ctrl-x", cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some(""));
}

// Break (bug): a default differs from what was bound, or a key of the kit that no row has stays bound.
#[gpui_kit::test]
fn each_system_binds_its_own_text_keys_and_no_other(cx: &mut TestAppContext) {
    const PC: [&[&str]; 6] = [
        &["ctrl-z"],
        &["ctrl-shift-z", "ctrl-y"],
        &["ctrl-x"],
        &["ctrl-c", "ctrl-insert"],
        &["ctrl-v", "shift-insert"],
        &["ctrl-a"],
    ];
    const MAC: [&[&str]; 6] = [&["cmd-z"], &["cmd-shift-z"], &["cmd-x"], &["cmd-c"], &["cmd-v"], &["cmd-a"]];
    for (system, expected) in [(System::Macos, MAC), (System::Windows, PC), (System::Linux, PC)] {
        let _home = init_on_once(cx, TEXTS, system);
        // The kit binds Copy and Select all outside a text field too.
        let contexts = [
            "Input",
            "Input",
            "Input",
            "Input || TextView || Root || Diff",
            "Input",
            "Input || TextView || Diff || Tree || List || DataTable",
        ];
        for ((action, keys), context) in text_actions().into_iter().zip(expected).zip(contexts) {
            let found = bound(&[action], cx);
            let bound_keys: Vec<&str> = found.iter().map(|(_, key, _)| key.as_str()).collect();
            assert_eq!(bound_keys, keys, "{system:?} {action}");
            assert!(found.iter().all(|(_, _, found)| found == context), "{system:?} {found:?}");
        }
    }
}

// Break (bug): a menu shows the last key bound for its action, so "Copy" has Ctrl+Insert beside it instead of Ctrl+C.
#[gpui_kit::test]
fn a_menu_shows_the_first_key_of_a_row(cx: &mut TestAppContext) {
    for (system, expected) in [(System::Linux, ["ctrl-c", "ctrl-v"]), (System::Windows, ["ctrl-c", "ctrl-v"])] {
        let _home = init_on_once(cx, TEXTS, system);
        cx.update(|cx| {
            let keymap = cx.key_bindings();
            let keymap = keymap.borrow();
            let shown = |action: &dyn gpui_kit::Action| {
                let last = keymap.bindings_for_action(action).last().expect("a key of the row");
                last.keystrokes()[0].unparse(OperatingSystem::Linux)
            };
            assert_eq!([shown(&Copy), shown(&Paste)], expected, "{system:?}");
        });
    }
}

// Break (test setup): a system set up after another one in the same app keeps keys of the first, so a test that goes
// through the systems passes with a default missing.
#[gpui_kit::test]
fn setting_up_a_system_again_leaves_nothing_of_the_one_before(cx: &mut TestAppContext) {
    let _linux = init_on_once(cx, TEXTS, System::Linux);
    let first = bound_where(|_| true, cx);
    let _macos = init_on_once(cx, TEXTS, System::Macos);
    assert!(!bound(&["window::Quit"], cx).is_empty());
    let _again = init_on_once(cx, TEXTS, System::Linux);
    assert_eq!(bound_where(|_| true, cx), first);
}

/// Kit widgets the app does not draw; the file tree is its own, with the kit's key context.
const NOT_DRAWN: [&str; 8] =
    ["Combobox", "Select", "TimeField", "DatePicker", "GridLayout", "Carousel", "DataTable", "List"];

/// A binding no row shows, with why it is bound: its context and the keys.
const WITHOUT_A_ROW: &[(&str, &str, &[&str])] = &[
    ("", "the inspector of debug builds", &["ctrl-shift-i"]),
    ("Input", "a new line, or the field's own act", &["shift-enter", "ctrl-enter"]),
    ("Input", "nothing answers it here", &["ctrl-."]),
    (
        "Input",
        "Shift with a moving key, which the row \"Select while moving\" tells in words",
        &[
            "shift-left", "shift-right", "shift-up", "shift-down", "shift-home", "shift-end", "ctrl-shift-home",
            "ctrl-shift-end", "ctrl-shift-left", "ctrl-shift-right", "alt-shift-left", "alt-shift-right",
        ],
    ),
    ("Tree", "the kit's tree is not drawn; the file tree's own handler has its keys", &["shift-up", "shift-down"]),
    ("LargeText", "Shift with a moving key in a very large file", &[
        "shift-up", "shift-down", "shift-pageup", "shift-pagedown", "shift-home", "shift-end", "ctrl-shift-home",
        "ctrl-shift-end",
    ]),
    ("Diff", "a change's diff moves as a text does", &[
        "pageup", "pagedown", "home", "end", "shift-up", "shift-down",
    ]),
];

// Break (bug): a key acts that the page does not list, or a new version of the kit adds one.
#[gpui_kit::test]
fn every_bound_key_is_shown_by_a_row_or_listed_with_its_reason(cx: &mut TestAppContext) {
    let _home = init_on_once(cx, COMPONENTS, System::Linux);
    let launch = crate::frame::process_init::prepared(COMPONENTS);
    let shown = shortcut_keys(&launch, System::Linux);
    let loose: Vec<String> = cx.update(|cx| {
        let keymap = cx.key_bindings();
        let keymap = keymap.borrow();
        keymap
            .bindings()
            .filter(|binding| !gpui_kit::is_no_action(binding.action()))
            .filter_map(|binding| {
                let keys: Vec<String> =
                    binding.keystrokes().iter().map(|key| key.unparse(OperatingSystem::Mac)).collect();
                let key = keys.join(" ");
                let context = binding.predicate().map_or_else(String::new, |predicate| predicate.to_string());
                let text = ["Input", "TextItem", "LargeText"].iter().any(|own| context.contains(own));
                let listed = shown.iter().any(|(place, shown)| *shown == key && (text || *place != "text"));
                let excused = NOT_DRAWN.contains(&context.as_str())
                    || WITHOUT_A_ROW.iter().any(|(place, _, keys)| *place == context && keys.contains(&key.as_str()));
                (!listed && !excused).then(|| format!("{key} {} [{context}]", binding.action().name()))
            })
            .collect()
    });
    assert!(loose.is_empty(), "{loose:#?}");
}

pub(super) fn press(app: &Fixture, keys: &str, cx: &mut TestAppContext) -> Vec<&'static str> {
    app.keys(keys, cx);
    done()
}

// Break (bug): an app-wide key beats the key of the place that has the focus.
#[gpui_kit::test]
fn an_inner_place_wins_over_a_key_of_the_window(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::write(folder.join("a.txt"), "one").unwrap();
    let _home = init_on_once(cx, WITH_PROBE, System::Linux);
    let app = window_only(cx, Some(&folder));
    done();

    app.click(("row", 0_usize), cx);
    assert_eq!(press(&app, "f7", cx), ["window"]);
    assert_eq!(press(&app, "f8", cx), ["tree"]);

    app.click("new-terminal", cx);
    app.wait_for_shells(cx);
    assert_eq!(press(&app, "f8", cx), ["window"]);
    assert!(press(&app, "f7", cx).is_empty(), "the place keeps F7");
}

fn press_with_the_parts(cx: &mut TestAppContext, choices: &Choices) -> (Vec<&'static str>, usize) {
    let (_guard, folder) = dir();
    let _home = init_on_once_with(cx, WITH_PROBE, choices, System::Linux);
    let app = window_only(cx, Some(&folder));
    app.click("new-terminal", cx);
    app.wait_for_shells(cx);
    done();
    (press(&app, "f8", cx), bound(&[InWindow.name()], cx).len())
}

#[gpui_kit::test]
fn a_parts_key_acts_while_the_part_is_on(cx: &mut TestAppContext) {
    assert_eq!(press_with_the_parts(cx, &Choices::all_on()), (vec!["window"], 2));
}

// Break (bug): the rows of a part that is off stay bound.
#[gpui_kit::test]
fn a_parts_key_is_not_bound_while_the_part_is_off(cx: &mut TestAppContext) {
    assert_eq!(press_with_the_parts(cx, &Choices::off(&["probe"])), (vec![], 0));
}

actions!(signs, [Tick, Tilde, Brace, Slash, Dot]);

fn signs(start: &mut Start) {
    start.contribute::<Shortcuts>(SIGN_ROWS);
}

fn keeps_two_signs(key: &str) -> Option<&'static str> {
    matches!(key, "ctrl-^" | "ctrl-]").then_some("{key} goes to the program.")
}

const fn sign_row(id: &'static str, keys: &'static [&'static str], acts: &'static [Act]) -> Row {
    probe_row(id, shortcuts::WINDOW, keys, acts)
}

const SIGN_ROWS: ShortcutSet = ShortcutSet {
    // Before the General section: the terminal's own rows have Ctrl+` and Ctrl+Shift+` too, and the first row keeps a key.
    sections: &[Section { order: 1, ..section("probe") }],
    places: &[Place { id: "signs-terminal", context: "Terminal", keeps: Some(keeps_two_signs), bare_delete: false }],
    rows: &[
        sign_row("tick", &["ctrl-`"], &[Act::Action { context: Some("Window"), make: |_| Box::new(Tick) }]),
        sign_row("tilde", &["ctrl-~"], &[Act::Action { context: Some("Window"), make: |_| Box::new(Tilde) }]),
        sign_row("brace", &["ctrl-}"], &[Act::Action { context: Some("Window"), make: |_| Box::new(Brace) }]),
        sign_row("slash", &["ctrl-/"], &[Act::Action { context: Some("Window"), make: |_| Box::new(Slash) }]),
        sign_row("dot", &["ctrl-."], &[Act::Action { context: Some("Window"), make: |_| Box::new(Dot) }]),
    ],
    ..ShortcutSet::NONE
};

const SIGNS: Component = part("signs", signs);
static WITH_SIGNS: &[Component] = &[file_tree_component::COMPONENT, terminal_component::COMPONENT, SIGNS];

// Break (bug): a shortcut with a sign is dead under a Ukrainian layout, takes a key that a program or another row has,
// or stays bound on a US keyboard.
#[gpui_kit::test]
fn a_sign_acts_by_the_key_that_a_ukrainian_layout_reports_for_it(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::write(folder.join("a.txt"), "one").unwrap();
    let _home = init_on_once(cx, WITH_SIGNS, System::Linux);
    let app = window_only(cx, Some(&folder));
    app.click(("row", 0_usize), cx);
    done();
    assert!(press(&app, "ctrl-'", cx).is_empty());

    cx.update(|cx| set_keyboard_layout("Ukrainian", cx));
    assert_eq!(press(&app, "ctrl-'", cx), ["tick"]);
    assert_eq!(press(&app, "ctrl-`", cx), ["tick"], "the written key stays");
    assert_eq!(press(&app, "ctrl-.", cx), ["dot"], "a row that has the key itself wins");

    app.click("new-terminal", cx);
    app.wait_for_shells(cx);
    assert_eq!(press(&app, "ctrl-^", cx), ["tilde"]);
    assert!(press(&app, "ctrl-]", cx).is_empty(), "the place keeps Ctrl+]");

    cx.update(|cx| set_keyboard_layout("English (US)", cx));
    assert!(press(&app, "ctrl-'", cx).is_empty());
    assert!(press(&app, "ctrl-^", cx).is_empty());
}

// Break (bug): a key of the window is dead with nothing focused, or acts behind a dialog.
#[cfg(target_os = "linux")]
#[gpui_kit::test]
fn cmd_w_acts_with_nothing_focused_and_never_behind_a_dialog(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::write(folder.join("go"), FOREVER).unwrap();
    let _home = init_on_once(cx, WITH_PROBE, System::Macos);
    let app = window_only(cx, Some(&folder));
    app.click("new-terminal", cx);
    app.click("new-terminal", cx);
    app.wait_for_shells(cx);
    assert_eq!(app.tabs(cx).len(), 3);

    app.click("title-app", cx);
    app.keys("cmd-w", cx);
    app.wait_until("Cmd+W after a click on the title bar", cx, |this, cx| this.tabs(cx).len() == 2);

    app.blur(cx);
    app.keys("cmd-w", cx);
    app.wait_until("Cmd+W with the focus blurred", cx, |this, cx| this.tabs(cx).len() == 1);

    app.click("new-terminal", cx);
    app.wait_for_shells(cx);
    start_program(&app, &folder, "a", cx);
    app.keys("cmd-q", cx);
    app.wait_until("Cmd+Q to ask", cx, |this, cx| this.window_lines(cx).is_some());
    app.keys("cmd-w", cx);
    app.blur(cx);
    app.keys("cmd-w", cx);
    assert!(app.window_lines(cx).is_some() && app.tab_lines(cx).is_none(), "a tab was asked about behind the dialog");
    assert_eq!(app.tabs(cx).len(), 2, "a tab closed behind the dialog");
}

const fn acts_on_f(id: &'static str, keys: &'static [&'static str], acts: &'static [Act]) -> Row {
    probe_row(id, shortcuts::WINDOW, keys, acts)
}

const WINDOW_ACT_ROWS: ShortcutSet = ShortcutSet {
    sections: &[section("probe")],
    rows: &[
        acts_on_f("act-new", &["f9"], &[Act::Window(WindowAct::NewItem("terminal"))]),
        acts_on_f("act-click", &["f10"], &[Act::Window(WindowAct::ClickKind("terminal"))]),
        acts_on_f("act-side", &["f11"], &[Act::Window(WindowAct::FocusSideView)]),
        acts_on_f(
            "act-unknown",
            &["f6"],
            &[Act::Window(WindowAct::NewItem("nothing")), Act::Window(WindowAct::ClickKind("nothing"))],
        ),
    ],
    ..ShortcutSet::NONE
};

fn window_acts(start: &mut Start) {
    start.contribute::<Shortcuts>(WINDOW_ACT_ROWS);
}

static WITH_WINDOW_ACTS: &[Component] =
    &[file_tree_component::COMPONENT, terminal_component::COMPONENT, part("acts", window_acts)];

// Break (bug): a key does another thing than the button it stands for, or panics where there is no button.
#[gpui_kit::test]
fn a_window_act_does_what_its_button_does(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let _home = init_on_once(cx, WITH_WINDOW_ACTS, System::Linux);
    let app = window_only(cx, Some(&folder));
    app.wait_for_shells(cx);

    app.keys("f6", cx);
    assert_eq!(app.tabs(cx).len(), 1, "an unknown kind");

    app.close_tab("sh 1", cx);
    app.wait_until("the tab to close", cx, |this, cx| this.panels(cx).is_empty());
    app.keys("f9", cx);
    app.wait_until("an item without a panel", cx, |this, cx| this.tabs(cx).len() == 1);
    app.wait_for_shells(cx);

    app.keys("f10", cx);
    assert!(app.shown_panels(cx).is_empty(), "a click on the focused kind hides it");
    app.keys("f10", cx);
    assert_eq!(app.shown_panels(cx).len(), 1);

    app.keys("f11", cx);
    assert!(app.tree_has_focus(cx));

    app.keys("f10", cx);
    let first = app.panels(cx)[0].id;
    let second = app.split(first, cx);
    app.wait_for_shells(cx);
    app.keys("f9", cx);
    app.wait_until("a tab in the panel in use", cx, |this, cx| {
        this.panels(cx).iter().map(|panel| (panel.id, panel.tabs.len())).eq([(first, 1), (second, 2)])
    });
    app.wait_for_shells(cx);

    app.keys("f10", cx);
    assert!(app.list(cx).is_some(), "two panels: their list");
    app.keys("f10", cx);
    assert!(app.list(cx).is_none(), "the second press closes the list");
}

// Break (bug): a key acts on a window that has nothing for it to act on.
#[gpui_kit::test]
fn a_window_act_without_a_folder_does_nothing(cx: &mut TestAppContext) {
    let _home = init_on_once(cx, WITH_WINDOW_ACTS, System::Linux);
    let app = window_only(cx, None);
    app.keys("f9 f10 f11 f6", cx);
    assert!(app.panels(cx).is_empty());
    assert!(app.list(cx).is_none());
}
