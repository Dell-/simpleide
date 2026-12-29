//! Terminal's keys as rows: the frame shows and binds them.

use contract::shortcuts::{
    Act, Bind, By, GENERAL, Keys, PerSystem, Place, Row, Section, ShortcutSet, Shown, WINDOW, WindowAct,
};

use terminal::{Key, Modifiers, encode_key};

use crate::service::KIND;
use crate::view::{CopyOrInterrupt, CopySelection, PasteClipboard, SendBackTab, SendTab};

const TERMINAL: &str = "terminal";
const COMMAND_LINE: &str = "command-line";
const CONTEXT: &str = "Terminal";

pub(crate) const SET: ShortcutSet = ShortcutSet { sections: SECTIONS, places: PLACES, rows: ROWS, ..ShortcutSet::NONE };

const SECTIONS: &[Section] = &[
    Section {
        id: TERMINAL,
        name: "Terminal",
        line: "In a terminal. Simple IDE's own keys; the other keys go to the program.",
        order: 60,
    },
    Section {
        id: COMMAND_LINE,
        name: "Command line",
        line: "In a terminal, at the prompt. The shell's keys, not Simple IDE's: only its own settings change them.",
        order: 70,
    },
];

const PLACES: &[Place] = &[Place { id: TERMINAL, context: CONTEXT, keeps: Some(keeps), bare_delete: false }];

const TOGGLE: &[Act] = &[Act::Window(WindowAct::ClickKind(KIND))];
const NEW: &[Act] = &[Act::Window(WindowAct::NewItem(KIND))];
// Windows has one key for a copy and an interrupt. It asks the key, not the system compiled for.
const COPY: &[Act] = &[Act::Action {
    context: Some(CONTEXT),
    make: |key| if key == "ctrl-c" { Box::new(CopyOrInterrupt) } else { Box::new(CopySelection) },
}];
const PASTE: &[Act] = &[Act::Action { context: Some(CONTEXT), make: |_| Box::new(PasteClipboard) }];
// Bound only to take the two keys from the kit's focus navigation.
const SEND_TAB: &[Bind] = &[
    Bind { keys: PerSystem::same(&["tab"]), act: Act::Action { context: Some(CONTEXT), make: |_| Box::new(SendTab) } },
    Bind {
        keys: PerSystem::same(&["shift-tab"]),
        act: Act::Action { context: Some(CONTEXT), make: |_| Box::new(SendBackTab) },
    },
];

const ROWS: &[Row] = &[
    changeable("toggle-terminal", GENERAL, WINDOW, "Show or hide the terminal", PerSystem::same(&["ctrl-`"]), TOGGLE),
    changeable("new-terminal", GENERAL, WINDOW, "New terminal", PerSystem::same(&["ctrl-~"]), NEW),
    Row {
        note: PerSystem { macos: "", windows: "With nothing selected Ctrl+C stops the program.", linux: "" },
        ..changeable(
            "terminal-copy",
            TERMINAL,
            TERMINAL,
            "Copy the selection",
            PerSystem {
                macos: &["cmd-c"],
                windows: &["ctrl-c", "ctrl-shift-c", "ctrl-insert"],
                linux: &["ctrl-shift-c", "ctrl-insert"],
            },
            COPY,
        )
    },
    changeable(
        "terminal-paste",
        TERMINAL,
        TERMINAL,
        "Paste",
        PerSystem {
            macos: &["cmd-v"],
            windows: &["ctrl-v", "ctrl-shift-v", "shift-insert"],
            linux: &["ctrl-shift-v", "shift-insert"],
        },
        PASTE,
    ),
    fixed(
        "terminal-scroll",
        TERMINAL,
        "Scroll one page up / down",
        PerSystem::same(&[Shown::Keys(&["shift-pageup", "shift-pagedown"])]),
        By::Handler,
    ),
    fixed(
        "agent-new-line",
        TERMINAL,
        "New line in an agent's prompt",
        PerSystem::same(&[Shown::Keys(&["shift-enter"])]),
        By::Handler,
    ),
    Row {
        note: PerSystem::same("Tab does not leave a terminal."),
        ..fixed(
            "terminal-tab",
            TERMINAL,
            "Send Tab to the program",
            PerSystem::same(&[Shown::Keys(&["tab", "shift-tab"])]),
            By::Binds(SEND_TAB),
        )
    },
    shell("shell-stop", "Stop the program", PerSystem::same(&[Shown::Keys(&["ctrl-c"])])),
    shell("shell-search", "Search the commands typed before", PerSystem::same(&[Shown::Keys(&["ctrl-r"])])),
    shell(
        "shell-line-ends",
        "Start / end of the line",
        PerSystem {
            macos: &[Shown::Keys(&["cmd-left", "cmd-right"]), Shown::Keys(&["ctrl-a", "ctrl-e"])],
            windows: &[Shown::Keys(&["home", "end"])],
            linux: &[Shown::Keys(&["home", "end"]), Shown::Keys(&["ctrl-a", "ctrl-e"])],
        },
    ),
    shell(
        "shell-word",
        "Word left / right",
        PerSystem::mac_or_pc(&[Shown::Keys(&["alt-left", "alt-right"])], &[Shown::Keys(&["ctrl-left", "ctrl-right"])]),
    ),
    shell(
        "shell-delete-word-before",
        "Delete the word before the cursor",
        PerSystem::mac_or_pc(&[Shown::Keys(&["alt-backspace"]), Shown::Keys(&["ctrl-w"])], &[Shown::Keys(&["ctrl-w"])]),
    ),
    shell(
        "shell-delete-word-after",
        "Delete the word after the cursor",
        PerSystem::mac_or_pc(&[Shown::Keys(&["alt-delete"])], &[Shown::Keys(&["alt-d"])]),
    ),
    shell(
        "shell-delete-to-start",
        "Delete to the start of the line",
        PerSystem {
            macos: &[Shown::Keys(&["cmd-backspace"])],
            windows: &[Shown::Keys(&["ctrl-home"])],
            linux: &[Shown::Keys(&["ctrl-u"])],
        },
    ),
    shell(
        "shell-delete-to-end",
        "Delete to the end of the line",
        PerSystem {
            macos: &[Shown::Keys(&["cmd-delete"])],
            windows: &[Shown::Keys(&["ctrl-end"])],
            linux: &[Shown::Keys(&["ctrl-k"])],
        },
    ),
];

/// `key` is spelled as the key table spells it: `ctrl-`, `alt-`, `cmd-`, `shift-`, then the key.
pub(crate) fn keeps(key: &str) -> Option<&'static str> {
    let kept = if let Some(rest) = key.strip_prefix("alt-") {
        one_character(rest.strip_prefix("shift-").unwrap_or(rest)).is_some()
    } else {
        key.strip_prefix("ctrl-").and_then(one_character).is_some_and(sends_with_ctrl)
    };
    kept.then_some(match key {
        "ctrl-r" => "In a terminal {key} searches the commands typed before.",
        "ctrl-w" => "In a terminal {key} deletes a word.",
        "ctrl-\\" => "In a terminal {key} goes to the program and stops it.",
        _ => "In a terminal {key} goes to the program.",
    })
}

fn one_character(name: &str) -> Option<char> {
    if name == "space" {
        return Some(' ');
    }
    let mut characters = name.chars();
    characters.next().filter(|_| characters.next().is_none())
}

fn sends_with_ctrl(character: char) -> bool {
    let ctrl = Modifiers { ctrl: true, ..Modifiers::default() };
    encode_key(&Key::Char(character), ctrl, false).is_some()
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
    name: &'static str,
    shown: PerSystem<&'static [Shown]>,
    by: By,
) -> Row {
    Row { id, section, place: TERMINAL, name, note: PerSystem::same(""), keys: Keys::Fixed { shown, by } }
}

// `Program`, never `Handler` or `Binds`: such a row refuses no key, and `ctrl-c` is also Windows' Copy.
const fn shell(id: &'static str, name: &'static str, shown: PerSystem<&'static [Shown]>) -> Row {
    fixed(id, COMMAND_LINE, name, shown, By::Program)
}
