//! The Editor's rows: its keys in a text, and what the large view adds to the keys of every text field.

use contract::shortcuts::{
    Act, Bind, By, COPY, Keys, MOVE_CURSOR, MOVE_PAGE, MOVE_TEXT_ENDS, More, PerSystem, Row, SELECT_ALL, SELECT_MOVING,
    Section, ShortcutSet, Shown, TEXT_PLACE,
};
use gpui_kit::Action;
use gpui_kit::component::input::{Escape, Replace, Search};

use crate::large_item::keys::{
    Copy, First, Last, LineDown, LineUp, PageDown, PageUp, SelectAll, SelectDown, SelectEnd, SelectFirst, SelectHome,
    SelectLast, SelectPageDown, SelectPageUp, SelectUp,
};
use crate::text_item::{NextMatch, PreviousMatch, Save, TogglePreview};

const EDITOR: &str = "editor";
const FIND_CLOSE: &str = "find-close";

pub(crate) const SHORTCUTS: ShortcutSet = ShortcutSet {
    sections: &[Section { id: EDITOR, name: "Editor", line: "In an open file. Simple IDE's own keys.", order: 40 }],
    rows: ROWS,
    more: MORE,
    ..ShortcutSet::NONE
};

const ROWS: &[Row] = &[
    changeable("save", "Save", PerSystem::mac_or_pc(&["cmd-s"], &["ctrl-s"]), SAVE),
    changeable("find", "Find", PerSystem::mac_or_pc(&["cmd-f"], &["ctrl-f"]), FIND),
    changeable("replace", "Replace", PerSystem::mac_or_pc(&["alt-cmd-f", "cmd-shift-f"], &["ctrl-h"]), REPLACE),
    noted(
        changeable("next-match", "Next match", PerSystem::mac_or_pc(&["cmd-g"], &["f3"]), NEXT),
        PerSystem::mac_or_pc("Return in the find field.", "Enter in the find field."),
    ),
    noted(
        changeable("previous-match", "Previous match", PerSystem::mac_or_pc(&["cmd-shift-g"], &["shift-f3"]), PREVIOUS),
        PerSystem::mac_or_pc("Shift+Return in the find field.", "Shift+Enter in the find field."),
    ),
    changeable(
        "markdown-preview",
        "Markdown: preview or source",
        PerSystem::mac_or_pc(&["cmd-shift-v"], &["ctrl-shift-v"]),
        PREVIEW,
    ),
    Row {
        id: FIND_CLOSE,
        section: EDITOR,
        place: TEXT_PLACE,
        name: "Close the find bar",
        note: PerSystem::same(""),
        keys: Keys::Fixed { shown: PerSystem::same(&[Shown::Keys(&["escape"])]), by: By::Kit },
    },
];

// A large file's tab has no `TextItem` on its path.
const SAVE: &[Act] = &[act("TextItem", |_| Box::new(Save))];
const PREVIEW: &[Act] = &[act("TextItem", |_| Box::new(TogglePreview))];
// The kit binds its Search and Replace in text fields only; the large view has a find and no replace.
const FIND: &[Act] = &[act("Input || LargeText", |_| Box::new(Search))];
const REPLACE: &[Act] = &[act("Input", |_| Box::new(Replace))];

// The large view's find field has only `Input` on its path.
const STEPS: &str = "TextItem || LargeText || Input";
const NEXT: &[Act] = &[act(STEPS, |_| Box::new(NextMatch))];
const PREVIOUS: &[Act] = &[act(STEPS, |_| Box::new(PreviousMatch))];

const MORE: &[More] = &[
    More::Acts { row: COPY, acts: &[large(|_| Box::new(Copy))] },
    More::Acts { row: SELECT_ALL, acts: &[large(|_| Box::new(SelectAll))] },
    More::Binds {
        row: MOVE_CURSOR,
        binds: &[same(&["up"], large(|_| Box::new(LineUp))), same(&["down"], large(|_| Box::new(LineDown)))],
    },
    More::Binds {
        row: MOVE_PAGE,
        binds: &[same(&["pageup"], large(|_| Box::new(PageUp))), same(&["pagedown"], large(|_| Box::new(PageDown)))],
    },
    More::Binds {
        row: MOVE_TEXT_ENDS,
        binds: &[
            mac_or_pc(&["cmd-up"], &["ctrl-home"], large(|_| Box::new(First))),
            mac_or_pc(&["cmd-down"], &["ctrl-end"], large(|_| Box::new(Last))),
        ],
    },
    More::Binds {
        row: SELECT_MOVING,
        binds: &[
            same(&["shift-up"], large(|_| Box::new(SelectUp))),
            same(&["shift-down"], large(|_| Box::new(SelectDown))),
            same(&["shift-pageup"], large(|_| Box::new(SelectPageUp))),
            same(&["shift-pagedown"], large(|_| Box::new(SelectPageDown))),
            same(&["shift-home"], large(|_| Box::new(SelectHome))),
            same(&["shift-end"], large(|_| Box::new(SelectEnd))),
            mac_or_pc(&["cmd-shift-up"], &["ctrl-shift-home"], large(|_| Box::new(SelectFirst))),
            mac_or_pc(&["cmd-shift-down"], &["ctrl-shift-end"], large(|_| Box::new(SelectLast))),
        ],
    },
    More::Binds { row: FIND_CLOSE, binds: &[same(&["escape"], large(|_| Box::new(Escape)))] },
];

const fn changeable(
    id: &'static str,
    name: &'static str,
    defaults: PerSystem<&'static [&'static str]>,
    acts: &'static [Act],
) -> Row {
    let keys = Keys::Changeable { defaults, acts };
    Row { id, section: EDITOR, place: TEXT_PLACE, name, note: PerSystem::same(""), keys }
}

const fn noted(row: Row, note: PerSystem<&'static str>) -> Row {
    Row { note, ..row }
}

const fn act(context: &'static str, make: fn(&str) -> Box<dyn Action>) -> Act {
    Act::Action { context: Some(context), make }
}

const fn large(make: fn(&str) -> Box<dyn Action>) -> Act {
    act("LargeText", make)
}

const fn same(keys: &'static [&'static str], act: Act) -> Bind {
    Bind { keys: PerSystem::same(keys), act }
}

const fn mac_or_pc(macos: &'static [&'static str], pc: &'static [&'static str], act: Act) -> Bind {
    Bind { keys: PerSystem::mac_or_pc(macos, pc), act }
}
