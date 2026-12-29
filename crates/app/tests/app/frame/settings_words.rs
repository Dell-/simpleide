//! What an open row says about a press: why it is refused, what else the key does, and the question about a key
//! that is another row's.

use ::frame::test_support::set_keyboard_layout;
use gpui_kit::TestAppContext;
use workbench::shortcuts::System;

use super::settings_change::{Kept, Page, WAITING, enter, lines};
use super::shortcuts::{WITH_PROBE, press};

pub(super) static KEYED: &[contract::Component] =
    &[file_tree_component::COMPONENT, editor_component::COMPONENT, terminal_component::COMPONENT];

const OPEN_PROJECT: &str = "settings-row-open-project";

fn said(name: &str, boxes: &str, sentences: &[&str]) -> Vec<String> {
    let mut lines = lines(name, boxes);
    lines.extend(sentences.iter().map(|&sentence| sentence.to_owned()));
    lines
}

fn pressed(page: &Page, search: &str, row: &'static str, key: &str, cx: &mut TestAppContext) -> Vec<String> {
    page.app.typed(search, cx);
    page.click_cell(row, cx);
    page.press(key, cx);
    page.row(cx)
}

/// A write puts its lines in the order of its edits, which is not what these rows check.
fn sorted(mut lines: Vec<String>) -> Vec<String> {
    lines.sort();
    lines
}

fn put_back(page: &Page, cx: &mut TestAppContext) {
    page.press("escape escape", cx);
}

// Break (bug): a key that may not be a shortcut enters a box, a fixed one is moved, or nothing says why.
#[gpui_kit::test]
fn a_refused_press_is_told_and_the_row_goes_on_waiting(cx: &mut TestAppContext) {
    let page = Page::with(cx, KEYED, System::Linux);
    page.settings(cx);
    page.click_cell(OPEN_PROJECT, cx);
    for (key, sentence) in [
        ("a", "A alone cannot be a shortcut. Add Ctrl or Alt."),
        ("enter", "Enter alone cannot be a shortcut. Add Ctrl or Alt."),
        ("f13", "This key cannot be a shortcut. Press another one."),
        ("alt-f4", "Alt+F4 is “Quit” (Window) and cannot be moved."),
        ("ctrl-r", "Ctrl+R is already here."),
    ] {
        page.press(key, cx);
        assert_eq!(page.row(cx), said("Open Project…", WAITING, &[sentence]), "after {key}");
    }
    page.press("escape", cx);
    assert_eq!(page.row(cx), said("Open Project…", "Ctrl+R", &[]), "what was refused is gone with the waiting");
}

// Break (bug): macOS is told to add keys it does not have.
#[gpui_kit::test]
fn a_bare_key_on_macos_is_told_its_own_modifiers(cx: &mut TestAppContext) {
    let page = Page::with(cx, KEYED, System::Macos);
    page.settings(cx);
    page.click_cell(OPEN_PROJECT, cx);
    page.press("a", cx);
    assert_eq!(page.row(cx).last().unwrap(), "A alone cannot be a shortcut. Add ⌘, ⌃ or ⌥.");
}

// Break (bug): a key stays with both rows, is taken with no question, or Press Another Key and Cancel take it.
#[gpui_kit::test]
fn another_rows_key_is_moved_only_on_the_users_word(cx: &mut TestAppContext) {
    let kept = Kept::open(cx, KEYED, "");
    let page = &kept.page;
    let taken = "Ctrl+O is the key of “Open Folder…”, which works in the same place. If you move it here, \
                 “Open Folder…” has no key.";
    let in_terminal = "In a terminal Ctrl+O goes to the program.";
    let asked = said("Open Project…", "Ctrl+O", &[taken, in_terminal]);

    page.click_cell(OPEN_PROJECT, cx);
    page.press("ctrl-o", cx);
    assert_eq!(page.row(cx), asked, "the same place first");
    page.click_in(OPEN_PROJECT, ("settings-key", 0usize), cx);
    let waiting = said("Open Project…", WAITING, &[]);
    assert_eq!(page.row(cx), waiting, "nothing is said of the box that waits");
    let off = page.off(cx);
    assert!(off.contains(&"Save: press a key first".to_owned()), "{off:?}");
    page.click_in(OPEN_PROJECT, "settings-save", cx);
    assert_eq!(page.row(cx), waiting, "Save is off");
    assert_eq!(kept.file_lines(cx), Vec::<String>::new());
    page.press("escape", cx);
    assert_eq!(page.row(cx), asked);
    page.click_in(OPEN_PROJECT, "settings-again", cx);
    assert_eq!(page.row(cx), said("Open Project…", WAITING, &[]), "Press Another Key");
    page.press("escape", cx);
    assert_eq!(page.row(cx), said("Open Project…", "Ctrl+R", &[]), "the old key is back");

    page.click_in(OPEN_PROJECT, ("settings-key", 0usize), cx);
    page.press("ctrl-o", cx);
    page.click_in(OPEN_PROJECT, "settings-cancel", cx);
    assert_eq!(kept.file_lines(cx), Vec::<String>::new(), "Cancel changes nothing");

    page.click_cell(OPEN_PROJECT, cx);
    page.press("ctrl-o", cx);
    enter(page, cx);
    assert_eq!(page.row(cx), Vec::<String>::new(), "Enter is Move Key Here's");
    assert_eq!(sorted(kept.file_lines(cx)), ["linux.open-folder = ", "linux.open-project = ctrl-o"]);
    assert_eq!(page.app.line("Open Folder…", cx), "Open Folder… | No key | Default: Ctrl+O");

    let keeps = "Ctrl+F4 is the key of “Close the tab”, which works in the same place. If you move it here, \
                 “Close the tab” keeps Ctrl+W.";
    page.click_cell("settings-row-open-folder", cx);
    page.press("ctrl-f4", cx);
    assert_eq!(page.row(cx), said("Open Folder…", "Ctrl+F4", &[keeps]));
    page.click_in("settings-row-open-folder", "settings-move", cx);
    assert_eq!(
        sorted(kept.file_lines(cx)),
        ["linux.close-tab = ctrl-w", "linux.open-folder = ctrl-f4", "linux.open-project = ctrl-o"]
    );
}

// Break (bug): Move Key Here works while a key is awaited, or Press Another Key refills a box the sentences do not
// speak of.
#[gpui_kit::test]
fn while_a_box_waits_the_question_is_about_the_other_boxes(cx: &mut TestAppContext) {
    let kept = Kept::open(cx, KEYED, "");
    let page = &kept.page;
    let about_close = "Ctrl+F4 is the key of “Close the tab”, which works in the same place. If you move it here, \
                       “Close the tab” keeps Ctrl+W.";
    page.click_cell(OPEN_PROJECT, cx);
    page.press("ctrl-o", cx);
    page.click_in(OPEN_PROJECT, "settings-add", cx);
    page.press("ctrl-f4", cx);
    page.click_in(OPEN_PROJECT, ("settings-key", 0usize), cx);
    let waiting = said("Open Project…", &format!("{WAITING} | Ctrl+F4"), &[about_close]);
    assert_eq!(page.row(cx), waiting);
    page.click_in(OPEN_PROJECT, "settings-move", cx);
    assert_eq!(page.row(cx), waiting, "Move Key Here is off");
    assert_eq!(kept.file_lines(cx), Vec::<String>::new());

    page.click_in(OPEN_PROJECT, "settings-again", cx);
    assert_eq!(page.row(cx)[1], format!("Ctrl+O | {WAITING}"));
}

// Break (bug): a key that also does something else is saved with nothing said, or only one of the sentences shows.
#[gpui_kit::test]
fn what_else_a_key_does_is_said_and_it_can_still_be_saved(cx: &mut TestAppContext) {
    let kept = Kept::open(cx, KEYED, "");
    let page = &kept.page;

    let inner = "Ctrl+S is also “Save” (Editor). There it stays “Save”.";
    let typed = "In a terminal Ctrl+S goes to the program.";
    let shown = pressed(page, "open project", OPEN_PROJECT, "ctrl-s", cx);
    assert_eq!(shown, said("Open Project…", "Ctrl+S", &[inner, typed]), "InnerWins and Kept");
    put_back(page, cx);

    let over = "Ctrl+R is also “Open Project…” (General). Where this row works, it no longer does that.";
    let shown = pressed(page, "save", "settings-row-save", "ctrl-r", cx);
    assert_eq!(shown, said("Save", "Ctrl+R", &[over]), "WinsOver");
    put_back(page, cx);

    let program = "Programs in the terminal no longer get Ctrl+C. At the prompt it is “Stop the program”.";
    let shown = pressed(page, "paste", "settings-row-terminal-paste", "ctrl-c", cx);
    assert_eq!(shown[..2], ["Paste".to_owned(), "Ctrl+C | Shift+Insert".to_owned()]);
    assert!(shown.contains(&program.to_owned()), "FromProgram: {shown:?}");
    enter(page, cx);
    assert_eq!(kept.file_lines(cx), ["linux.terminal-paste = ctrl-c, shift-insert"], "Save stays");
}

// Break (bug): under the Ukrainian layout a key that was not pressed is stored, or a letter is refused with a sign.
#[gpui_kit::test]
fn under_a_ukrainian_layout_a_sign_is_not_taken_and_other_keys_are(cx: &mut TestAppContext) {
    const ROW: &str = "settings-row-probe-window";
    let kept = Kept::open(cx, WITH_PROBE, "");
    let page = &kept.page;
    cx.update(|cx| set_keyboard_layout("Ukrainian", cx));
    let sign = "A key with a sign cannot be told apart in the Ukrainian layout. Switch to a Latin layout and press \
                it again.";

    page.app.typed("a row", cx);
    page.click_cell(ROW, cx);
    page.press("ctrl-'", cx);
    assert_eq!(page.row(cx), said("A row", &format!("{WAITING} | F8"), &[sign]));
    assert_eq!(kept.file_lines(cx), Vec::<String>::new());
    page.press("ctrl-alt-k", cx);
    assert_eq!(page.row(cx)[1], "Ctrl+Alt+K | F8", "a letter");
    page.click_in(ROW, ("settings-key", 1usize), cx);
    page.press("f4", cx);
    assert_eq!(page.row(cx)[1], "Ctrl+Alt+K | F4", "F4");
    enter(page, cx);
    assert_eq!(kept.file_lines(cx), ["linux.probe-window = ctrl-alt-k, f4"]);

    page.press("escape escape", cx);
    assert!(!page.is_open(cx));
    cx.update(|cx| set_keyboard_layout("English (US)", cx));
    assert_eq!(press(&page.app, "ctrl-alt-k", cx), ["window"]);
    assert_eq!(press(&page.app, "f4", cx), ["window"]);
}
