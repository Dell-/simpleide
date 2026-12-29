//! The frame's own sections, places and rows.

use contract::shortcuts::{
    ANYWHERE, Act, Bind, By, COPY, GENERAL, Keys, LISTS, MOVE_CURSOR, MOVE_LINE_ENDS, MOVE_PAGE, MOVE_TEXT_ENDS,
    MOVE_WORD, PerSystem, Place, Row, SELECT_ALL, SELECT_MOVING, Section, ShortcutSet, Shown, TABS, TEXT, TEXT_PLACE,
    WINDOW, WINDOW_KEYS,
};
use gpui_kit::component::input::{Copy, Cut, Delete, Paste, Redo, SelectAll, Undo};

use super::actions::{
    CloseTab, FullScreen, Hide, HideOthers, Minimize, NextTab, OpenFolder, OpenProject, PreviousTab, Quit, SplitRight,
};

pub(crate) const FRAME: ShortcutSet =
    ShortcutSet { sections: SECTIONS, places: PLACES, rows: ROWS, ..ShortcutSet::NONE };

const SECTIONS: &[Section] = &[
    section(GENERAL, "General", "Anywhere in the window. Simple IDE's own keys.", 10),
    section(TABS, "Tabs and panels", "Anywhere in the window. Simple IDE's own keys.", 20),
    section(TEXT, "Text", "In the editor and in every text field. The usual text keys of the system.", 50),
    section(
        LISTS,
        "Buttons and lists",
        "On buttons, lists, menus and dialogs. Fixed: the usual keys of the system.",
        80,
    ),
    section(WINDOW_KEYS, "Window", "Anywhere. Fixed: the system's own keys for a window.", 90),
];

const PLACES: &[Place] = &[Place { id: TEXT_PLACE, context: "Input", keeps: None, bare_delete: false }];

const OPEN_PROJECT: &[Act] = &[Act::Action { context: Some("Window"), make: |_| Box::new(OpenProject) }];
const OPEN_FOLDER: &[Act] = &[Act::Action { context: Some("Window"), make: |_| Box::new(OpenFolder) }];
const CLOSE: &[Act] = &[Act::Action { context: Some("Window"), make: |_| Box::new(CloseTab) }];
const NEXT: &[Act] = &[Act::Action { context: Some("Window"), make: |_| Box::new(NextTab) }];
const PREVIOUS: &[Act] = &[Act::Action { context: Some("Window"), make: |_| Box::new(PreviousTab) }];
const SPLIT_RIGHT: &[Act] = &[Act::Action { context: Some("Window"), make: |_| Box::new(SplitRight) }];
const UNDO: &[Act] = &[Act::Action { context: Some("Input"), make: |_| Box::new(Undo) }];
const REDO: &[Act] = &[Act::Action { context: Some("Input"), make: |_| Box::new(Redo) }];
const CUT: &[Act] = &[Act::Action { context: Some("Input"), make: |_| Box::new(Cut) }];
// The kit binds its Copy and Select all outside text fields too; a key left there would still act.
const COPIES: &[Act] = &[Act::Action { context: Some("Input || TextView || Root || Diff"), make: |_| Box::new(Copy) }];
const PASTE: &[Act] = &[Act::Action { context: Some("Input"), make: |_| Box::new(Paste) }];
const SELECT: &[Act] = &[Act::Action {
    context: Some("Input || TextView || Diff || Tree || List || DataTable"),
    make: |_| Box::new(SelectAll),
}];
// The kit makes Shift+Delete a Cut outside macOS; here it deletes forward and leaves the clipboard alone.
const DELETE_FORWARD: &[Bind] = &[Bind {
    keys: PerSystem::mac_or_pc(&[], &["shift-delete"]),
    act: Act::Action { context: Some("Input"), make: |_| Box::new(Delete) },
}];
const QUIT: &[Bind] = &[Bind {
    keys: PerSystem::mac_or_pc(&["cmd-q"], &[]),
    act: Act::Action { context: None, make: |_| Box::new(Quit) },
}];
const MINIMIZE: &[Bind] = &[Bind {
    keys: PerSystem::mac_or_pc(&["cmd-m"], &[]),
    act: Act::Action { context: None, make: |_| Box::new(Minimize) },
}];
const HIDE: &[Bind] = &[Bind {
    keys: PerSystem::mac_or_pc(&["cmd-h"], &[]),
    act: Act::Action { context: None, make: |_| Box::new(Hide) },
}];
const HIDE_OTHERS: &[Bind] = &[Bind {
    keys: PerSystem::mac_or_pc(&["alt-cmd-h"], &[]),
    act: Act::Action { context: None, make: |_| Box::new(HideOthers) },
}];
const FULL_SCREEN: &[Bind] = &[Bind {
    keys: PerSystem::mac_or_pc(&["ctrl-cmd-f"], &[]),
    act: Act::Action { context: None, make: |_| Box::new(FullScreen) },
}];

const ROWS: &[Row] = &[
    changeable(
        "open-project",
        GENERAL,
        WINDOW,
        "Open Project…",
        PerSystem::mac_or_pc(&["ctrl-r"], &["ctrl-r"]),
        OPEN_PROJECT,
    ),
    changeable(
        "open-folder",
        GENERAL,
        WINDOW,
        "Open Folder…",
        PerSystem::mac_or_pc(&["cmd-o"], &["ctrl-o"]),
        OPEN_FOLDER,
    ),
    changeable(
        "close-tab",
        TABS,
        WINDOW,
        "Close the tab",
        PerSystem::mac_or_pc(&["cmd-w"], &["ctrl-w", "ctrl-f4"]),
        CLOSE,
    ),
    changeable("next-tab", TABS, WINDOW, "Next tab", PerSystem::mac_or_pc(&["cmd-}"], &["ctrl-pagedown"]), NEXT),
    changeable(
        "previous-tab",
        TABS,
        WINDOW,
        "Previous tab",
        PerSystem::mac_or_pc(&["cmd-{"], &["ctrl-pageup"]),
        PREVIOUS,
    ),
    changeable(
        "split-right",
        TABS,
        WINDOW,
        "Split right",
        PerSystem::mac_or_pc(&["cmd-\\"], &["ctrl-\\"]),
        SPLIT_RIGHT,
    ),
    changeable("undo", TEXT, TEXT_PLACE, "Undo", PerSystem::mac_or_pc(&["cmd-z"], &["ctrl-z"]), UNDO),
    changeable(
        "redo",
        TEXT,
        TEXT_PLACE,
        "Redo",
        PerSystem::mac_or_pc(&["cmd-shift-z"], &["ctrl-y", "ctrl-shift-z"]),
        REDO,
    ),
    changeable("cut", TEXT, TEXT_PLACE, "Cut", PerSystem::mac_or_pc(&["cmd-x"], &["ctrl-x"]), CUT),
    changeable(COPY, TEXT, TEXT_PLACE, "Copy", PerSystem::mac_or_pc(&["cmd-c"], &["ctrl-c", "ctrl-insert"]), COPIES),
    changeable(
        "paste",
        TEXT,
        TEXT_PLACE,
        "Paste",
        PerSystem::mac_or_pc(&["cmd-v"], &["ctrl-v", "shift-insert"]),
        PASTE,
    ),
    changeable(SELECT_ALL, TEXT, TEXT_PLACE, "Select all", PerSystem::mac_or_pc(&["cmd-a"], &["ctrl-a"]), SELECT),
    noted(
        fixed("tab-menu", TABS, WINDOW, "Menu of the tab", PerSystem::same(&[Shown::Keys(&["shift-f10"])]), By::Kit),
        "With the focus on a tab.",
    ),
    fixed(
        MOVE_CURSOR,
        TEXT,
        TEXT_PLACE,
        "Left / right, up / down",
        PerSystem::mac_or_pc(
            &[Shown::Keys(&["left", "right"]), Shown::Keys(&["up", "down"]), Shown::Keys(&["ctrl-b", "ctrl-f"])],
            &[Shown::Keys(&["left", "right"]), Shown::Keys(&["up", "down"])],
        ),
        By::Kit,
    ),
    fixed(
        MOVE_PAGE,
        TEXT,
        TEXT_PLACE,
        "Page up / down",
        PerSystem::same(&[Shown::Keys(&["pageup", "pagedown"])]),
        By::Kit,
    ),
    fixed(
        MOVE_WORD,
        TEXT,
        TEXT_PLACE,
        "Word left / right",
        PerSystem::mac_or_pc(&[Shown::Keys(&["alt-left", "alt-right"])], &[Shown::Keys(&["ctrl-left", "ctrl-right"])]),
        By::Kit,
    ),
    fixed(
        MOVE_LINE_ENDS,
        TEXT,
        TEXT_PLACE,
        "Start / end of the line",
        PerSystem::mac_or_pc(
            &[
                Shown::Keys(&["cmd-left", "cmd-right"]),
                Shown::Keys(&["ctrl-a", "ctrl-e"]),
                Shown::Keys(&["home", "end"]),
            ],
            &[Shown::Keys(&["home", "end"])],
        ),
        By::Kit,
    ),
    fixed(
        MOVE_TEXT_ENDS,
        TEXT,
        TEXT_PLACE,
        "Start / end of the text",
        PerSystem::mac_or_pc(&[Shown::Keys(&["cmd-up", "cmd-down"])], &[Shown::Keys(&["ctrl-home", "ctrl-end"])]),
        By::Kit,
    ),
    noted(
        fixed(
            SELECT_MOVING,
            TEXT,
            TEXT_PLACE,
            "Select while moving",
            PerSystem::mac_or_pc(&[Shown::Words("⇧ + move")], &[Shown::Words("Shift + move")]),
            By::Kit,
        ),
        "Shift with a moving key above; with Page Up and Page Down only in a very large file.",
    ),
    fixed(
        "delete-character",
        TEXT,
        TEXT_PLACE,
        "Delete the character left / right",
        PerSystem::same(&[Shown::Keys(&["backspace", "delete"]), Shown::Keys(&["shift-backspace", "shift-delete"])]),
        By::Binds(DELETE_FORWARD),
    ),
    fixed(
        "delete-word",
        TEXT,
        TEXT_PLACE,
        "Delete the word left / right",
        PerSystem::mac_or_pc(
            &[Shown::Keys(&["alt-backspace", "alt-delete"])],
            &[Shown::Keys(&["ctrl-backspace", "ctrl-delete"])],
        ),
        By::Kit,
    ),
    fixed(
        "delete-line-ends",
        TEXT,
        TEXT_PLACE,
        "Delete to the start / end of the line",
        PerSystem::mac_or_pc(&[Shown::Keys(&["cmd-backspace", "cmd-delete"])], &[]),
        By::Kit,
    ),
    fixed(
        "indent",
        TEXT,
        TEXT_PLACE,
        "Indent / outdent",
        PerSystem::mac_or_pc(
            &[Shown::Keys(&["cmd-]", "cmd-["]), Shown::Keys(&["tab", "shift-tab"])],
            &[Shown::Keys(&["ctrl-]", "ctrl-["]), Shown::Keys(&["tab", "shift-tab"])],
        ),
        By::Kit,
    ),
    fixed(
        "add-cursor",
        TEXT,
        TEXT_PLACE,
        "Add a cursor above / below",
        PerSystem {
            macos: &[Shown::Keys(&["alt-cmd-up", "alt-cmd-down"])],
            windows: &[Shown::Keys(&["ctrl-alt-up", "ctrl-alt-down"])],
            linux: &[Shown::Keys(&["alt-shift-up", "alt-shift-down"])],
        },
        By::Kit,
    ),
    fixed(
        "emoji",
        TEXT,
        TEXT_PLACE,
        "Emoji and symbols",
        PerSystem::mac_or_pc(&[Shown::Keys(&["ctrl-cmd-space"])], &[]),
        By::Kit,
    ),
    fixed(
        "next-control",
        LISTS,
        ANYWHERE,
        "Next / previous control",
        PerSystem::same(&[Shown::Keys(&["tab", "shift-tab"])]),
        By::Kit,
    ),
    fixed(
        "press-button",
        LISTS,
        ANYWHERE,
        "Press the button",
        PerSystem::same(&[Shown::Keys(&["enter"]), Shown::Keys(&["space"])]),
        By::Kit,
    ),
    noted(
        fixed(
            "list-move",
            LISTS,
            ANYWHERE,
            "Move in a list or a menu",
            PerSystem::same(&[Shown::Keys(&["up", "down"]), Shown::Keys(&["left", "right"])]),
            By::Handler,
        ),
        "Left and Right in the icon strip and between the levels of a menu.",
    ),
    fixed("cancel", LISTS, ANYWHERE, "Close or cancel", PerSystem::same(&[Shown::Keys(&["escape"])]), By::Kit),
    fixed(
        "quit",
        WINDOW_KEYS,
        ANYWHERE,
        "Quit",
        PerSystem::mac_or_pc(&[Shown::Keys(&["cmd-q"])], &[Shown::Keys(&["alt-f4"])]),
        By::Binds(QUIT),
    ),
    fixed(
        "minimize",
        WINDOW_KEYS,
        ANYWHERE,
        "Minimize",
        PerSystem::mac_or_pc(&[Shown::Keys(&["cmd-m"])], &[]),
        By::Binds(MINIMIZE),
    ),
    fixed(
        "hide",
        WINDOW_KEYS,
        ANYWHERE,
        "Hide Simple IDE",
        PerSystem::mac_or_pc(&[Shown::Keys(&["cmd-h"])], &[]),
        By::Binds(HIDE),
    ),
    fixed(
        "hide-others",
        WINDOW_KEYS,
        ANYWHERE,
        "Hide the other apps",
        PerSystem::mac_or_pc(&[Shown::Keys(&["alt-cmd-h"])], &[]),
        By::Binds(HIDE_OTHERS),
    ),
    fixed(
        "full-screen",
        WINDOW_KEYS,
        ANYWHERE,
        "Full screen",
        PerSystem::mac_or_pc(&[Shown::Keys(&["ctrl-cmd-f"])], &[]),
        By::Binds(FULL_SCREEN),
    ),
];

const fn section(id: &'static str, name: &'static str, line: &'static str, order: u16) -> Section {
    Section { id, name, line, order }
}

const fn changeable(
    id: &'static str,
    section: &'static str,
    place: &'static str,
    name: &'static str,
    defaults: PerSystem<&'static [&'static str]>,
    acts: &'static [Act],
) -> Row {
    Row { id, section, place, name, note: PerSystem::same(""), keys: Keys::Changeable { defaults, acts } }
}

const fn fixed(
    id: &'static str,
    section: &'static str,
    place: &'static str,
    name: &'static str,
    shown: PerSystem<&'static [Shown]>,
    by: By,
) -> Row {
    Row { id, section, place, name, note: PerSystem::same(""), keys: Keys::Fixed { shown, by } }
}

const fn noted(row: Row, note: &'static str) -> Row {
    Row { note: PerSystem::same(note), ..row }
}
