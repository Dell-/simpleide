//! The File tree's rows for the keys: where its keys act and what they do.

use contract::shortcuts::{
    Act, By, GENERAL, Keys, PerSystem, Place, Row, Section, ShortcutSet, Shown, WINDOW, WindowAct,
};

use crate::tree_view::acts::{CopyFiles, Delete, PasteFiles, Rename};

const SECTION: &str = "file-tree";
const TREE: &str = "tree";

pub(crate) const SET: ShortcutSet = ShortcutSet {
    sections: &[Section {
        id: SECTION,
        name: "File tree",
        line: "With the focus in the file tree. Simple IDE's own keys and the usual keys of a list.",
        order: 30,
    }],
    places: &[Place { id: TREE, context: "Tree", keeps: None, bare_delete: true }],
    rows: ROWS,
    ..ShortcutSet::NONE
};

const RENAME: &[Act] = &[Act::Action { context: Some("Tree"), make: |_| Box::new(Rename) }];
const DELETE: &[Act] = &[Act::Action { context: Some("Tree"), make: |_| Box::new(Delete) }];
const COPY: &[Act] = &[Act::Action { context: Some("Tree"), make: |_| Box::new(CopyFiles) }];
const PASTE: &[Act] = &[Act::Action { context: Some("Tree"), make: |_| Box::new(PasteFiles) }];

const ROWS: &[Row] = &[
    Row {
        id: "focus-tree",
        section: GENERAL,
        place: WINDOW,
        name: "Go to the file tree",
        note: PerSystem::same(""),
        keys: Keys::Changeable {
            defaults: PerSystem::mac_or_pc(&["cmd-shift-e"], &["ctrl-shift-e"]),
            acts: &[Act::Window(WindowAct::FocusSideView)],
        },
    },
    changeable("tree-rename", "Rename", PerSystem::same(&["f2"]), RENAME),
    changeable("tree-delete", "Delete", PerSystem::mac_or_pc(&["cmd-backspace"], &["delete"]), DELETE),
    changeable("tree-copy", "Copy the file", PerSystem::mac_or_pc(&["cmd-c"], &["ctrl-c"]), COPY),
    changeable("tree-paste", "Paste the file", PerSystem::mac_or_pc(&["cmd-v"], &["ctrl-v"]), PASTE),
    handled("tree-open", "Open the file", &[Shown::Keys(&["enter"])]),
    handled("tree-preview", "Preview the file", &[Shown::Keys(&["space"])]),
    handled("tree-toggle", "Expand or collapse the folder", &[Shown::Keys(&["enter"]), Shown::Keys(&["space"])]),
    handled("tree-expand", "Expand, then go to the first row inside", &[Shown::Keys(&["right"])]),
    handled("tree-collapse", "Collapse, then go to the folder above", &[Shown::Keys(&["left"])]),
    handled("tree-up-down", "Row up / down", &[Shown::Keys(&["up", "down"])]),
    handled("tree-page", "Page up / down", &[Shown::Keys(&["pageup", "pagedown"])]),
    handled("tree-ends", "First / last row", &[Shown::Keys(&["home", "end"])]),
    handled("tree-menu", "Menu of the row", &[Shown::Keys(&["shift-f10"])]),
];

const fn changeable(
    id: &'static str,
    name: &'static str,
    defaults: PerSystem<&'static [&'static str]>,
    acts: &'static [Act],
) -> Row {
    let keys = Keys::Changeable { defaults, acts };
    Row { id, section: SECTION, place: TREE, name, note: PerSystem::same(""), keys }
}

const fn handled(id: &'static str, name: &'static str, shown: &'static [Shown]) -> Row {
    let keys = Keys::Fixed { shown: PerSystem::same(shown), by: By::Handler };
    Row { id, section: SECTION, place: TREE, name, note: PerSystem::same(""), keys }
}
