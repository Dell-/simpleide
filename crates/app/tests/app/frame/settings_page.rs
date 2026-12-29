//! The Settings window's page of keyboard shortcuts: what its rows say and how they are searched and walked.

use ::frame::test_support::{Origin, key_caps, key_words, open_settings, set_shortcut_levels, settings_lines};
use component_set::Choices;
use contract::points::Shortcuts;
use contract::shortcuts::{self, Act, Keys, PerSystem, Place, Row, Section, ShortcutSet, Shown, TABS, WindowAct};
use contract::{Component, Start};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{AppContext as _, Bounds, ElementId, Pixels, ScrollDelta, TestAppContext, VisualTestContext, point, px};
use workbench::shortcuts::{Levels, System};

use super::process_init::{init_on_once, init_on_once_with, window_only, window_with};
use super::projects_support::setup;
use super::shortcuts::changes::given;
use super::shortcuts::part;
use super::support::Fixture;

const ACTS: &[Act] = &[Act::Window(WindowAct::FocusSideView)];

const fn row(id: &'static str, section: &'static str, name: &'static str, keys: &'static [&'static str]) -> Row {
    let keys = Keys::Changeable { defaults: PerSystem::same(keys), acts: ACTS };
    Row { id, section, place: shortcuts::WINDOW, name, note: PerSystem::same(""), keys }
}

fn keeps_f7(key: &str) -> Option<&'static str> {
    matches!(key, "f7" | "f9").then_some("{key} goes to the program.")
}

const ON_A_MAC: PerSystem<&[Shown]> = PerSystem::mac_or_pc(&[Shown::Keys(&["f5"])], &[]);

const PROBE_ROWS: ShortcutSet = ShortcutSet {
    sections: &[
        Section { id: "command-line", name: "Command line", line: "At the prompt.", order: 70 },
        Section { id: "terminal", name: "Terminal", line: "In a terminal.", order: 60 },
        Section { id: "empty", name: "Empty", line: "No row.", order: 65 },
    ],
    places: &[Place { id: "probe-terminal", context: "Terminal", keeps: Some(keeps_f7), bare_delete: false }],
    rows: &[
        row("kept", "terminal", "Kept", &["f7", "f8", "f9"]),
        row("free", "terminal", "Free", &["f6"]),
        Row {
            note: PerSystem { macos: "On a Mac.", windows: "", linux: "" },
            ..row("noted", "command-line", "Noted", &[])
        },
        Row {
            keys: Keys::Fixed { shown: PerSystem::same(&[Shown::Words("A click")]), by: shortcuts::By::Program },
            ..row("told", "command-line", "Told", &[])
        },
        row("added", TABS, "Added", &[]),
        Row {
            keys: Keys::Fixed { shown: ON_A_MAC, by: shortcuts::By::Program },
            ..row("mac-only", "empty", "Mac only", &[])
        },
    ],
    ..ShortcutSet::NONE
};

fn probe(start: &mut Start) {
    start.contribute::<Shortcuts>(PROBE_ROWS);
}

static PARTS: &[Component] = &[part("probe", probe)];

/// A window with Settings open, as `system` shows it.
pub(super) fn opened(
    cx: &mut TestAppContext,
    parts: &'static [Component],
    system: System,
    choices: &Choices,
) -> (tempfile::TempDir, Fixture) {
    let home = init_on_once_with(cx, parts, choices, system);
    let app = window_only(cx, None);
    cx.update_window(app.window.into(), |_, window, cx| open_settings(window, cx)).unwrap();
    app.frame(cx);
    (home, app)
}

/// The page's lines as `system` shows them.
fn page(cx: &mut TestAppContext, system: System, choices: &Choices) -> Vec<String> {
    let (_home, app) = opened(cx, PARTS, system, choices);
    cx.update_window(app.window.into(), |_, window, cx| settings_lines(window, cx)).unwrap().expect("Settings is open")
}

/// The first field of each line: the page's own name, a group's name or grey line, a row's name.
pub(super) fn names(lines: &[String]) -> Vec<&str> {
    lines.iter().map(|line| line.split(" | ").next().unwrap_or_default()).collect()
}

const ABOVE_THE_PARTS: &[&str] = &[
    "Action",
    "General",
    "Anywhere in the window. Simple IDE's own keys.",
    "Open Project…",
    "Open Folder…",
    "Tabs and panels",
    "Anywhere in the window. Simple IDE's own keys.",
    "Close the tab",
    "Next tab",
    "Previous tab",
    "Split right",
    "Menu of the tab",
];

const TEXT_GROUP: &[&str] = &[
    "Text",
    "In the editor and in every text field. The usual text keys of the system.",
    "Undo",
    "Redo",
    "Cut",
    "Copy",
    "Paste",
    "Select all",
    "Left / right, up / down",
    "Page up / down",
    "Word left / right",
    "Start / end of the line",
    "Start / end of the text",
    "Select while moving",
    "Delete the character left / right",
    "Delete the word left / right",
    "Indent / outdent",
    "Add a cursor above / below",
];

const LAST_GROUPS: &[&str] = &[
    "Buttons and lists",
    "On buttons, lists, menus and dialogs. Fixed: the usual keys of the system.",
    "Next / previous control",
    "Press the button",
    "Move in a list or a menu",
    "Close or cancel",
    "Window",
    "Anywhere. Fixed: the system's own keys for a window.",
    "Quit",
];

// Break (bug): the page leaves out a row or a group, or draws them in another order than the build's list.
#[gpui_kit::test]
fn the_page_has_every_group_and_row_in_their_order(cx: &mut TestAppContext) {
    // The part's own row in the frame's group ends that group; its groups stand by their order, after Text.
    let of_the_part = ["Terminal", "In a terminal.", "Kept", "Free", "Command line", "At the prompt.", "Noted", "Told"];
    let lines = page(cx, System::Linux, &Choices::all_on());
    assert_eq!(names(&lines), [ABOVE_THE_PARTS, &["Added"], TEXT_GROUP, &of_the_part, LAST_GROUPS].concat());
}

// Break (bug): a part that is off leaves its rows, or a group without a row.
#[gpui_kit::test]
fn a_part_that_is_off_has_no_row_and_no_group(cx: &mut TestAppContext) {
    let lines = page(cx, System::Linux, &Choices::off(&["probe"]));
    assert_eq!(names(&lines), [ABOVE_THE_PARTS, TEXT_GROUP, LAST_GROUPS].concat());
}

fn of_rows<'a>(lines: &'a [String], wanted: &[&str]) -> Vec<&'a str> {
    wanted
        .iter()
        .map(|name| {
            let found = lines.iter().find(|line| line.split(" | ").next() == Some(*name));
            found.unwrap_or_else(|| panic!("no row `{name}`")).as_str()
        })
        .collect()
}

const COMPARED: [&str; 6] =
    ["Action", "Close the tab", "Redo", "Left / right, up / down", "Select while moving", "Told"];

// Break (bug): a cell shows another system's keys, or a pair and two groups alike.
#[gpui_kit::test]
fn on_linux_the_page_shows_the_keys_of_linux_alone(cx: &mut TestAppContext) {
    let lines = page(cx, System::Linux, &Choices::all_on());
    assert_eq!(
        of_rows(&lines, &COMPARED),
        [
            "Action | Keys",
            "Close the tab | Ctrl+W, Ctrl+F4",
            "Redo | Ctrl+Y, Ctrl+Shift+Z",
            "Left / right, up / down | Left / Right, Up / Down",
            "Select while moving | Shift + move | Shift with a moving key above; with Page Up and Page Down only in a \
             very large file.",
            "Told | A click",
        ]
    );
}

#[gpui_kit::test]
fn on_macos_the_page_has_the_rows_and_keys_of_macos(cx: &mut TestAppContext) {
    let lines = page(cx, System::Macos, &Choices::all_on());
    assert_eq!(
        of_rows(&lines, &["Close the tab", "Delete to the start / end of the line", "Noted", "Empty", "Mac only"]),
        [
            "Close the tab | ⌘W",
            "Delete to the start / end of the line | ⌘⌫ / ⌘⌦",
            "Noted | No key | On a Mac.",
            "Empty",
            "Mac only | F5",
        ]
    );
}

#[gpui_kit::test]
fn on_windows_the_page_shows_the_keys_of_windows(cx: &mut TestAppContext) {
    let lines = page(cx, System::Windows, &Choices::all_on());
    assert_eq!(
        of_rows(&lines, &["Action", "Close the tab", "Noted"]),
        ["Action | Keys", "Close the tab | Ctrl+W, Ctrl+F4", "Noted | No key"]
    );
}

/// The rows of the whole application with a key that can be changed, and those without.
fn counted(app: &Fixture, cx: &mut TestAppContext) -> (usize, usize) {
    cx.update_window(app.window.into(), |_, window, _| {
        (window.find_all("settings-open").len(), window.find_all("settings-fixed").len())
    })
    .unwrap()
}

// Break (bug): a fixed row with no key on this system is listed, one that has a key is left out, or the page names a
// system it does not show.
#[gpui_kit::test]
fn on_linux_a_fixed_row_without_a_key_is_left_out(cx: &mut TestAppContext) {
    let (_home, app) = whole_page(cx, System::Linux);
    assert_eq!(counted(&app, cx), (27, 37));
    let lines = cx.update_window(app.window.into(), |_, window, cx| settings_lines(window, cx)).unwrap().unwrap();
    let named: Vec<&String> =
        lines.iter().filter(|line| ["macOS", "Windows", "—"].iter().any(|word| line.contains(word))).collect();
    assert_eq!(named, Vec::<&String>::new());
}

#[gpui_kit::test]
fn on_macos_every_fixed_row_has_a_key(cx: &mut TestAppContext) {
    let (_home, app) = whole_page(cx, System::Macos);
    assert_eq!(counted(&app, cx), (27, 43));
}

// Break (bug): a key that a terminal keeps is not told of, a key that does act there is not named, or a row with no
// kept key gets the line.
#[gpui_kit::test]
fn a_window_row_tells_which_of_its_keys_a_place_keeps(cx: &mut TestAppContext) {
    let lines = page(cx, System::Linux, &Choices::all_on());
    assert_eq!(
        of_rows(&lines, &["Kept", "Free"]),
        ["Kept | F7, F8, F9 | F7 goes to the program. F9 goes to the program. F8 works there.", "Free | F6"]
    );
}

// Break (bug): a cap names a key nobody can press: another system's words or signs, the sign that Shift makes instead
// of the key of the keyboard, or one of the two deleting keys for the other.
#[test]
fn a_key_is_written_as_its_system_writes_it() {
    use System::{Linux, Macos, Windows};
    let table = [
        ("ctrl-r", Linux, "Ctrl+R", "Ctrl R"),
        ("ctrl-r", Macos, "⌃R", "Control R"),
        ("ctrl-alt-shift-down", Windows, "Ctrl+Alt+Shift+Down", "Ctrl Alt Shift Down"),
        ("cmd-shift-e", Macos, "⇧⌘E", "Command Shift E"),
        ("ctrl-alt-cmd-shift-up", Macos, "⌃⌥⇧⌘↑", "Command Option Control Shift Up"),
        ("cmd-s", Linux, "Super+S", "Super S"),
        ("cmd-s", Windows, "Win+S", "Win S"),
        ("ctrl-cmd-shift-s", Windows, "Ctrl+Shift+Win+S", "Ctrl Shift Win S"),
        ("ctrl-~", Linux, "Ctrl+Shift+`", "Ctrl Shift `"),
        ("cmd-}", Macos, "⇧⌘]", "Command Shift ]"),
        ("ctrl-!", Linux, "Ctrl+Shift+1", "Ctrl Shift 1"),
        ("ctrl-\\", Linux, "Ctrl+\\", "Ctrl \\"),
        ("cmd--", Macos, "⌘-", "Command -"),
        ("delete", Macos, "⌦", "Forward Delete"),
        ("backspace", Macos, "⌫", "Delete"),
        ("delete", Linux, "Delete", "Delete"),
        ("backspace", Windows, "Backspace", "Backspace"),
        ("enter", Macos, "⏎", "Return"),
        ("enter", Linux, "Enter", "Enter"),
        ("cmd-left", Macos, "⌘←", "Command Left"),
        ("right", Macos, "→", "Right"),
        ("down", Macos, "↓", "Down"),
        ("escape", Macos, "Esc", "Esc"),
        ("shift-tab", Macos, "⇧Tab", "Shift Tab"),
        ("ctrl-pagedown", Windows, "Ctrl+Page Down", "Ctrl Page Down"),
        ("pageup", Macos, "Page Up", "Page Up"),
        ("ctrl-cmd-space", Macos, "⌃⌘Space", "Command Control Space"),
        ("shift-f3", Linux, "Shift+F3", "Shift F3"),
        ("home", Linux, "Home", "Home"),
    ];
    for (key, system, caps, words) in table {
        assert_eq!(key_caps(key, system), caps, "{key} on {system:?}");
        assert_eq!(key_words(key, system), words, "{key} on {system:?}");
    }
}

const LONG: &[&str] =
    &["ctrl-alt-shift-pagedown", "ctrl-alt-shift-pageup", "ctrl-alt-shift-backspace", "ctrl-alt-shift-delete"];

const LONG_ROWS: ShortcutSet = ShortcutSet {
    sections: &[Section { id: "long", name: "Long", line: "Long keys.", order: 5 }],
    rows: &[row("many", "long", "Many", LONG)],
    ..ShortcutSet::NONE
};

fn long(start: &mut Start) {
    start.contribute::<Shortcuts>(LONG_ROWS);
}

pub(super) static DRAWN: &[Component] = &[part("probe", probe), part("long", long)];

const MINUS_ROWS: ShortcutSet = ShortcutSet { rows: &[row("minus", TABS, "Minus", &["cmd--"])], ..ShortcutSet::NONE };

fn minus(start: &mut Start) {
    start.contribute::<Shortcuts>(MINUS_ROWS);
}

pub(super) static SIGNED: &[Component] = &[part("probe", probe), part("minus", minus)];

impl Fixture {
    /// The bounds of the element at the end of `path`, an id inside the one before it.
    pub(super) fn placed(&self, path: &[ElementId], cx: &mut TestAppContext) -> Option<Bounds<Pixels>> {
        let (last, scopes) = path.split_last().expect("a path");
        cx.update_window(self.window.into(), |_, window, _| {
            let found = match scopes {
                [] => window.try_find(last.clone()),
                [row] => window.within(row.clone()).try_find(last.clone()),
                _ => unreachable!("one scope is enough"),
            };
            found.map(|element| element.bounds())
        })
        .unwrap()
    }

    fn cell(&self, row: &'static str, cx: &mut TestAppContext) -> Option<Bounds<Pixels>> {
        self.placed(&[row.into(), "settings-cell".into()], cx)
    }

    /// The accessible names of the elements `id` in the keys of `row`, in drawn order.
    fn said(&self, row: &'static str, id: &'static str, cx: &mut TestAppContext) -> Vec<String> {
        cx.update_window(self.window.into(), |_, window, _| {
            let found = window.within(row).within("settings-cell").find_all(id);
            found.iter().map(|element| element.label().unwrap_or_default().to_owned()).collect()
        })
        .unwrap()
    }

    /// The boxes of `row`, in drawn order: each one's accessible name and bounds.
    fn boxes(&self, row: &'static str, cx: &mut TestAppContext) -> Vec<(String, Bounds<Pixels>)> {
        cx.update_window(self.window.into(), |_, window, _| {
            let scope = window.within(row);
            (0..)
                .map_while(|at: usize| scope.try_find(("settings-key", at)))
                .map(|element| (element.label().unwrap_or_default().to_owned(), element.bounds()))
                .collect()
        })
        .unwrap()
    }

    fn keys_boxed(&self, row: &'static str, cx: &mut TestAppContext) -> Vec<String> {
        self.boxes(row, cx).into_iter().map(|(words, _)| words).collect()
    }

    fn name_of(&self, row: &'static str, cx: &mut TestAppContext) -> Bounds<Pixels> {
        self.placed(&[row.into(), "settings-name".into()], cx).expect("the row's name")
    }
}

fn near(found: Pixels, wanted: f32) -> bool {
    (f32::from(found) - wanted).abs() <= 1.
}

// Break (bug): the columns are not where the heads are, do not share the width, or the heads scroll away, or a row is
// not as high as its lines.
#[gpui_kit::test]
fn the_two_columns_stand_under_their_heads_which_stay(cx: &mut TestAppContext) {
    let (_home, app) = opened(cx, DRAWN, System::Linux, &Choices::all_on());
    for (width, wanted) in [
        (640., [211., 405., 178., 204.]),
        (800., [257., 495., 222., 268.]),
        (991., [257., 613.5, 340.5, 340.5]),
        (992., [257., 614., 341., 341.]),
        (1280., [401., 758., 341., 341.]),
    ] {
        app.resize(width, 800., cx);
        app.frame(cx);
        for row in ["settings-head", "settings-row-free"] {
            let (name, keys) = (app.name_of(row, cx), app.cell(row, cx).expect("the keys"));
            let found = [name.origin.x, keys.origin.x, name.size.width, keys.size.width];
            assert!(found.iter().zip(wanted).all(|(&x, wanted)| near(x, wanted)), "{width} {row}: {found:?}");
        }
    }
    let head = app.placed(&["settings-head".into()], cx).expect("the heads");
    assert!(near(head.size.height, 36.), "{head:?}");
    let free = app.placed(&["settings-row-free".into()], cx).expect("a row");
    assert!(near(free.size.height, 30.), "{free:?}");
    let kept = app.placed(&["settings-row-kept".into()], cx).expect("a row");
    assert!(kept.size.height >= px(49.), "the grey line makes it higher: {kept:?}");

    let down = ScrollDelta::Pixels(point(px(0.), px(-200.)));
    cx.update_window(app.window.into(), |_, window, cx| window.scroll("settings-rows", down, cx)).unwrap();
    app.frame(cx);
    assert_eq!(app.placed(&["settings-head".into()], cx), Some(head));
    assert_ne!(app.placed(&["settings-row-free".into()], cx), Some(free));
}

// Break (bug): a fixed key looks changeable, a changeable one does not, or a key is named by its cap.
#[gpui_kit::test]
fn a_changeable_key_stands_in_a_box_and_a_fixed_one_does_not(cx: &mut TestAppContext) {
    let (_home, app) = opened(cx, DRAWN, System::Linux, &Choices::all_on());
    assert_eq!(app.keys_boxed("settings-row-kept", cx), ["F7", "F8", "F9"]);
    assert_eq!(app.keys_boxed("settings-row-many", cx)[0], "Ctrl Alt Shift Page Down");
    assert_eq!(app.keys_boxed("settings-row-noted", cx), Vec::<String>::new());
    assert_eq!(app.said("settings-row-noted", "settings-no-key", cx), ["No key"]);
    assert_eq!(app.keys_boxed("settings-row-told", cx), Vec::<String>::new());
    assert_eq!(app.said("settings-row-told", "settings-fixed", cx), ["A click"]);
}

// Break (bug): Reset All or the word "Keys" stands in the wrong place for the width, or keys drawn past their column.
#[gpui_kit::test]
fn the_heads_row_takes_reset_all_below_992(cx: &mut TestAppContext) {
    let (_home, app) = opened(cx, DRAWN, System::Linux, &Choices::all_on());
    for (width, in_heads, keys_word) in
        [(992., false, true), (991., true, true), (800., true, true), (640., true, false)]
    {
        app.resize(width, 800., cx);
        app.frame(cx);
        let head = app.placed(&["settings-head".into()], cx).expect("the heads");
        let keys = app.cell("settings-head", cx).expect("the keys' head");
        let reset_all = cx
            .update_window(app.window.into(), |_, window, _| window.find_by_label("Reset All to Defaults…").bounds())
            .unwrap();
        assert_eq!(head.contains(&reset_all.center()), in_heads, "{width}: {reset_all:?} in {head:?}");
        assert!(!in_heads || near(reset_all.right(), f32::from(keys.right())), "{width}: {reset_all:?} {keys:?}");
        let word = app.placed(&["settings-head".into(), "settings-keys-word".into()], cx);
        assert_eq!(word.is_some(), keys_word, "{width}");
    }
    app.resize(640., 400., cx);
    app.frame(cx);
    let cell = app.cell("settings-row-many", cx).expect("the keys");
    assert!(app.name_of("settings-row-many", cx).right() <= cell.left());
    let boxes = app.boxes("settings-row-many", cx);
    assert_eq!(boxes.len(), LONG.len());
    for (_, found) in &boxes {
        assert!(found.left() >= cell.left() && found.right() <= cell.right(), "{found:?} in {cell:?}");
        assert!(near(found.size.height, 19.), "{found:?}");
    }
}

impl Fixture {
    pub(super) fn typed(&self, text: &str, cx: &mut TestAppContext) {
        cx.update_window(self.window.into(), |_, window, cx| window.input(text, cx)).unwrap();
        self.frame(cx);
    }

    pub(super) fn pressed(&self, keystrokes: &str, cx: &mut TestAppContext) {
        self.keys(keystrokes, cx);
        self.frame(cx);
    }

    pub(super) fn clicked(&self, id: &'static str, cx: &mut TestAppContext) {
        self.click(id, cx);
        self.frame(cx);
    }
}

pub(super) fn whole_page(cx: &mut TestAppContext, system: System) -> (tempfile::TempDir, Fixture) {
    opened(cx, simple_ide::COMPONENTS, system, &Choices::all_on())
}

impl Fixture {
    pub(super) fn line(&self, name: &str, cx: &mut TestAppContext) -> String {
        let lines = cx.update_window(self.window.into(), |_, window, cx| settings_lines(window, cx)).unwrap().unwrap();
        lines.into_iter().find(|line| line.starts_with(&format!("{name} | "))).expect("the row")
    }
}

// Break (bug): a key the terminal keeps is not told under its row.
#[gpui_kit::test]
fn on_linux_close_the_tab_tells_what_the_terminal_does(cx: &mut TestAppContext) {
    let (_home, app) = whole_page(cx, System::Linux);
    let close = app.line("Close the tab", cx);
    assert!(close.ends_with(" | In a terminal Ctrl+W deletes a word. Ctrl+F4 works there."), "{close}");
    let copy = app.line("Copy the selection", cx);
    assert!(!copy.contains("stops the program"), "{copy}");
}

// Break (bug): another system's note is told on this one.
#[gpui_kit::test]
fn on_macos_close_the_tab_has_no_line(cx: &mut TestAppContext) {
    let (_home, app) = whole_page(cx, System::Macos);
    let close = app.line("Close the tab", cx);
    assert!(!close.contains("In a terminal"), "{close}");
}

// Break (bug): the Windows note of the terminal's copy is lost.
#[gpui_kit::test]
fn on_windows_copy_in_the_terminal_tells_of_ctrl_c(cx: &mut TestAppContext) {
    let (_home, app) = whole_page(cx, System::Windows);
    let copy = app.line("Copy the selection", cx);
    assert!(copy.ends_with(" | With nothing selected Ctrl+C stops the program."), "{copy}");
}

// Break (bug): the page shows the defaults and not the keys in force.
#[gpui_kit::test]
fn this_computers_cell_shows_a_key_that_the_users_file_changed(cx: &mut TestAppContext) {
    let state = tempfile::tempdir().unwrap();
    std::fs::write(state.path().join("keys"), "# simple-ide: keyboard shortcuts\nformat = 1\nlinux.save = f9\n")
        .unwrap();
    let _home = init_on_once(cx, simple_ide::COMPONENTS, System::Linux);
    let app = window_with(cx, None, setup(state.path(), Origin::ByUser));
    cx.run_until_parked();
    cx.update_window(app.window.into(), |_, window, cx| open_settings(window, cx)).unwrap();
    app.frame(cx);
    let save = app.line("Save", cx);
    assert_eq!(save, "Save | F9 | Default: Ctrl+S");
}

fn levels_with(row: &str, key: &str) -> Levels {
    let mut levels = Levels::default();
    levels.global.apply(&given(row, key));
    levels
}

// Break (bug): the page shows the keys of the build where the user's file has others, or keeps what it read at its
// opening; a change loses the search, the focused row or the place on the page.
#[gpui_kit::test]
fn the_page_shows_the_keys_in_force_and_follows_a_change(cx: &mut TestAppContext) {
    let _home = init_on_once_with(cx, DRAWN, &Choices::all_on(), System::Linux);
    let app = window_only(cx, None);
    cx.update(|cx| set_shortcut_levels(cx, levels_with("free", "f9")));
    cx.update_window(app.window.into(), |_, window, cx| open_settings(window, cx)).unwrap();
    app.frame(cx);
    assert_eq!(app.line("Free", cx), "Free | F9 | F9 goes to the program. | Default: F6");

    cx.update(|cx| set_shortcut_levels(cx, levels_with("free", "f8")));
    app.frame(cx);
    assert_eq!(app.line("Free", cx), "Free | F8 | Default: F6");

    app.typed("f8", cx);
    assert!(app.found(cx).iter().any(|name| name == "Free"));
    cx.update(|cx| set_shortcut_levels(cx, Levels::default()));
    app.frame(cx);
    assert_eq!(app.found(cx), ["Action", "Terminal", "In a terminal.", "Kept"], "the search stays");
    app.pressed("escape", cx);

    app.pressed("tab", cx);
    app.pressed("tab", cx);
    app.pressed("tab", cx);
    app.pressed("end", cx);
    let last = app.placed(&["settings-row-quit".into()], cx);
    cx.update(|cx| set_shortcut_levels(cx, levels_with("free", "f9")));
    app.frame(cx);
    assert!(app.row_has_focus("settings-row-quit", cx), "the focused row stays");
    assert_eq!(app.placed(&["settings-row-quit".into()], cx), last, "the page stays where it was");
}

// Break (bug): a key that cannot be changed says nothing about it.
#[gpui_kit::test]
fn a_fixed_key_tells_that_it_cannot_be_changed(cx: &mut TestAppContext) {
    let (_home, app) = opened(cx, DRAWN, System::Linux, &Choices::all_on());
    app.typed("a click", cx);
    let mut visual = VisualTestContext::from_window(app.window.into(), cx);
    let cell = app.placed(&["settings-row-told".into(), "settings-fixed".into()], cx).expect("a fixed cell");
    visual.simulate_mouse_move(cell.center(), None, Default::default());
    cx.executor().advance_clock(std::time::Duration::from_millis(700));
    app.frame(cx);
    let tooltip = cx
        .update_window(app.window.into(), |_, window, _| {
            window.try_find("settings-fixed-tooltip").map(|tip| tip.label().unwrap_or_default().to_owned())
        })
        .unwrap();
    assert_eq!(tooltip.as_deref(), Some("This key cannot be changed."));
}
