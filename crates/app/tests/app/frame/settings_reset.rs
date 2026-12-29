//! Going back on the page of keyboard shortcuts: Show Changed, Reset All and Undo.

use ::frame::test_support::{bottom_line, reset_question, settings_controls, settings_focus, watch_shortcuts};
use gpui_kit::test::TestQueryExt as _;
use gpui_kit::{AppContext as _, TestAppContext, VisualTestContext, point, px};
use workbench::shortcuts::Level;

use super::settings_change::{Kept, Page, enter};
use super::shortcuts::TEXTS;

const PROJECT: &str = "settings-row-open-project";
const FOLDER: &str = "settings-row-open-folder";
const GENERAL: [&str; 2] = ["General", "Anywhere in the window. Simple IDE's own keys."];

impl Page {
    pub(super) fn controls(&self, cx: &mut TestAppContext) -> Vec<String> {
        cx.update_window(self.app.window.into(), |_, window, cx| settings_controls(window, cx)).unwrap()
    }

    fn show_changed(&self, cx: &mut TestAppContext) -> String {
        self.controls(cx).into_iter().find(|control| control.starts_with("Show Changed")).expect("Show Changed")
    }

    /// The first field of each line under the column heads.
    fn listed(&self, cx: &mut TestAppContext) -> Vec<String> {
        let lines = cx
            .update_window(self.app.window.into(), |_, window, cx| ::frame::test_support::settings_lines(window, cx))
            .unwrap()
            .expect("Settings is open");
        lines.iter().skip(1).map(|line| line.split(" | ").next().unwrap_or_default().to_owned()).collect()
    }

    pub(super) fn question(&self, cx: &mut TestAppContext) -> Vec<String> {
        let lines = cx.update_window(self.app.window.into(), |_, window, cx| reset_question(window, cx)).unwrap();
        lines.unwrap_or_default()
    }

    fn focus(&self, cx: &mut TestAppContext) -> String {
        let focus = cx.update_window(self.app.window.into(), |_, window, cx| settings_focus(window, cx)).unwrap();
        focus.unwrap_or_default()
    }

    pub(super) fn said(&self, cx: &mut TestAppContext) -> Vec<String> {
        cx.update_window(self.app.window.into(), |_, window, cx| bottom_line(window, cx)).unwrap()
    }

    pub(super) fn reset_all(&self, cx: &mut TestAppContext) {
        self.app.clicked("settings-reset-all", cx);
    }

    fn dimmed(&self, cx: &mut TestAppContext) -> bool {
        self.app.placed(&["settings-dim".into()], cx).is_some()
    }

    fn toggle_changed(&self, cx: &mut TestAppContext) {
        self.app.clicked("settings-show-changed", cx);
    }
}

fn general(rows: &[&str]) -> Vec<String> {
    GENERAL.iter().chain(rows).map(|line| (*line).to_owned()).collect()
}

// Break (bug): Show Changed counts or keeps a row that is not changed, ignores the search, or stays on over an empty
// page.
#[gpui_kit::test]
fn show_changed_keeps_the_changed_rows_until_the_last_one_goes(cx: &mut TestAppContext) {
    let kept = Kept::open(cx, TEXTS, "linux.open-project = f9\nlinux.open-folder = \nmacos.close-tab = f9\n");
    let page = &kept.page;
    let all = page.listed(cx);
    assert_eq!(page.show_changed(cx), "Show Changed (2)", "this computer's rows only");

    page.toggle_changed(cx);
    assert_eq!(page.show_changed(cx), "Show Changed (2) | on");
    assert_eq!(page.listed(cx), general(&["Open Project…", "Open Folder…"]));

    page.app.typed("folder", cx);
    assert_eq!(page.listed(cx), general(&["Open Folder…"]), "with the search");
    page.press("escape", cx);
    assert_eq!(page.listed(cx), general(&["Open Project…", "Open Folder…"]), "Escape clears the search alone");

    page.click_in(PROJECT, "settings-reset", cx);
    assert_eq!(page.show_changed(cx), "Show Changed (1) | on");
    assert_eq!(page.listed(cx), general(&["Open Folder…"]));
    page.click_in(FOLDER, "settings-reset", cx);
    assert_eq!(page.show_changed(cx), "Show Changed (0) | Show Changed: nothing is changed");
    assert_eq!(page.listed(cx), all, "the last one gone switches it off");
}

// Break (bug): a button with nothing to show can be switched on.
#[gpui_kit::test]
fn show_changed_is_off_with_its_reason_when_nothing_is_changed(cx: &mut TestAppContext) {
    let kept = Kept::open(cx, TEXTS, "");
    let page = &kept.page;
    let all = page.listed(cx);
    let off = "Show Changed (0) | Show Changed: nothing is changed";
    assert_eq!(page.show_changed(cx), off);
    page.toggle_changed(cx);
    assert_eq!(page.show_changed(cx), off);
    assert_eq!(page.listed(cx), all);
}

const THREE_CHANGED: &str = "linux.open-project = f9\nlinux.open-folder = \nlinux.close-tab = ctrl-f4\n";

// Break (bug): the destructive button has the focus or the corner, a way of saying no changes something or closes
// Settings with the question, or the focus is lost.
#[gpui_kit::test]
fn reset_all_asks_first_and_every_no_leaves_all_as_it_was(cx: &mut TestAppContext) {
    let kept = Kept::open(cx, TEXTS, THREE_CHANGED);
    let page = &kept.page;
    let before = kept.file_lines(cx);
    let asked = [
        "Reset all global shortcuts to the defaults?",
        "Open Project… | F9 → Ctrl+R",
        "Open Folder… | no key → Ctrl+O",
        "Close the tab | Ctrl+F4 → Ctrl+W, Ctrl+F4",
        "Reset 3 Shortcuts",
        "Cancel",
    ];
    assert!(!page.dimmed(cx));

    for no in ["escape", "enter", "cancel", "beside"] {
        page.reset_all(cx);
        assert_eq!(page.question(cx), asked, "{no}");
        assert_eq!(page.focus(cx), "Cancel", "{no}");
        assert!(page.dimmed(cx), "{no}");
        match no {
            "cancel" => page.app.clicked("settings-reset-cancel", cx),
            "beside" => {
                let mut window = VisualTestContext::from_window(page.app.window.into(), cx);
                window.simulate_click(point(px(200.), px(600.)), Default::default());
                page.app.frame(cx);
            }
            "enter" => {
                page.app.press_enter(cx);
                page.app.frame(cx);
            }
            keys => page.press(keys, cx),
        }
        assert_eq!(page.question(cx), Vec::<String>::new(), "{no}");
        assert!(page.is_open(cx), "{no}");
        assert!(!page.dimmed(cx), "{no}");
        assert_eq!(page.focus(cx), "Reset All", "{no}");
        assert_eq!(kept.file_lines(cx), before, "{no}");
    }

    page.reset_all(cx);
    let [cancel, yes] = cx
        .update_window(page.app.window.into(), |_, window, _| {
            ["Cancel", "Reset 3 Shortcuts"].map(|label| window.find_by_label(label).bounds())
        })
        .unwrap();
    assert!(cancel.left() > yes.right(), "Cancel is in the corner: {cancel:?} {yes:?}");
}

// Break (bug): Reset All leaves a changed row, or takes a line that is not this system's line of a running row.
#[gpui_kit::test]
fn a_yes_gives_every_row_its_defaults_and_keeps_the_other_lines(cx: &mut TestAppContext) {
    let others = ["macos.open-project = f9", "linux.no-such-row = f9", "linux.probe-window = f9"];
    let lines = format!("linux.open-project = ctrl-o\nlinux.open-folder = \n{}\n", others.join("\n"));
    let kept = Kept::open(cx, TEXTS, &lines);
    let page = &kept.page;
    let seen = cx.update(watch_shortcuts);
    page.click_cell(PROJECT, cx);

    page.reset_all(cx);
    page.app.clicked("settings-reset-yes", cx);

    assert_eq!(page.question(cx), Vec::<String>::new());
    assert!(page.is_open(cx));
    assert_eq!(page.row(cx), Vec::<String>::new(), "the open row is closed");
    assert!(page.app.line("Open Project…", cx).starts_with("Open Project… | Ctrl+R"));
    assert!(page.app.line("Open Folder…", cx).starts_with("Open Folder… | Ctrl+O"));
    assert_eq!(page.said(cx), ["2 shortcuts are reset."]);
    assert_eq!(kept.file_lines(cx), others);
    let changed = seen.borrow();
    let [(level, edits)] = &changed.changed[..] else { panic!("one change: {:?}", changed.changed) };
    assert_eq!(*level, Level::Global);
    let mut rows: Vec<(&str, bool)> = edits.iter().map(|edit| (edit.row.as_str(), edit.keys.is_none())).collect();
    rows.sort();
    assert_eq!(rows, [("open-folder", true), ("open-project", true)]);
}

// Break (bug): a long list pushes the question out of the window.
#[gpui_kit::test]
fn the_question_names_as_many_changes_as_fit(cx: &mut TestAppContext) {
    let nine = "linux.open-project = f1\nlinux.open-folder = f2\nlinux.close-tab = f3\nlinux.next-tab = f4\n\
                linux.previous-tab = f5\nlinux.split-right = f6\nlinux.undo = f7\nlinux.redo = f8\nlinux.cut = f9\n";
    let kept = Kept::open(cx, TEXTS, nine);
    let page = &kept.page;
    for (width, height, named, more) in [(1280., 800., 8, "and 1 more"), (640., 400., 4, "and 5 more")] {
        page.app.resize(width, height, cx);
        page.reset_all(cx);
        let asked = page.question(cx);
        assert_eq!(asked.len(), 1 + named + 1 + 2, "{asked:?}");
        assert_eq!(asked[named + 1], more);
        assert_eq!(asked[named + 2], "Reset 9 Shortcuts");
        let surface = VisualTestContext::from_window(page.app.window.into(), cx).debug_bounds("dialog-1");
        let surface = surface.expect("the question");
        assert!(surface.left() >= px(16.) && surface.top() >= px(16.), "{surface:?}");
        assert!(surface.right() <= px(width - 16.) && surface.bottom() <= px(height - 16.), "{surface:?}");
        page.press("escape", cx);
    }
}

// Break (bug): a button asks about nothing.
#[gpui_kit::test]
fn with_nothing_changed_both_buttons_are_off_with_their_reasons(cx: &mut TestAppContext) {
    let kept = Kept::open(cx, TEXTS, "");
    let page = &kept.page;
    assert_eq!(
        page.controls(cx),
        [
            "Show Changed (0) | Show Changed: nothing is changed",
            "Reset All to Defaults… | Reset All to Defaults: nothing is changed",
        ]
    );
    page.reset_all(cx);
    assert_eq!(page.question(cx), Vec::<String>::new());
}

impl Page {
    fn undo_offered(&self, cx: &mut TestAppContext) -> bool {
        self.controls(cx).iter().any(|control| control == "Undo")
    }

    fn undo(&self, cx: &mut TestAppContext) {
        self.app.clicked("settings-undo", cx);
    }

    fn give(&self, row: &'static str, key: &str, button: &'static str, cx: &mut TestAppContext) {
        self.click_cell(row, cx);
        self.press(key, cx);
        self.click_in(row, button, cx);
    }

    fn tab_to(&self, name: &str, cx: &mut TestAppContext) {
        for _ in 0..12 {
            if self.focus(cx) == name {
                return;
            }
            self.press("tab", cx);
        }
        panic!("Tab does not reach {name}: {}", self.focus(cx));
    }
}

fn sorted(mut lines: Vec<String>) -> Vec<String> {
    lines.sort();
    lines
}

const UNDONE: [&str; 1] = ["The last change is undone."];

// Break (bug): Undo takes back an older change, only half of a move or of Reset All, or is offered after it is gone.
#[gpui_kit::test]
fn undo_takes_back_the_last_change_and_only_that(cx: &mut TestAppContext) {
    let kept = Kept::open(cx, TEXTS, "");
    let page = &kept.page;
    assert!(!page.undo_offered(cx));

    page.give(PROJECT, "ctrl-o", "settings-move", cx);
    assert!(page.undo_offered(cx));
    page.undo(cx);
    assert_eq!(page.said(cx), UNDONE);
    assert!(!page.undo_offered(cx));
    assert_eq!(kept.file_lines(cx), Vec::<String>::new(), "both rows of the move");

    page.give(PROJECT, "f9", "settings-save", cx);
    page.give(FOLDER, "f8", "settings-save", cx);
    page.undo(cx);
    assert_eq!(kept.file_lines(cx), ["linux.open-project = f9"], "only the last change");

    page.give(FOLDER, "f8", "settings-save", cx);
    let two = kept.file_lines(cx);
    page.reset_all(cx);
    page.app.clicked("settings-reset-yes", cx);
    page.undo(cx);
    assert_eq!(sorted(kept.file_lines(cx)), sorted(two), "all of Reset All");

    page.give(FOLDER, "f7", "settings-save", cx);
    page.click_cell(PROJECT, cx);
    page.press("escape escape", cx);
    assert!(!page.undo_offered(cx), "a row opened");

    page.give(FOLDER, "f6", "settings-save", cx);
    page.app.clicked("settings-close", cx);
    page.settings(cx);
    assert!(!page.undo_offered(cx), "the window was closed");
}

// Break (bug): a reset that moved a key back is undone on one row only.
#[gpui_kit::test]
fn undo_of_a_reset_that_moved_a_key_back_gives_both_rows_back(cx: &mut TestAppContext) {
    let kept = Kept::open(cx, TEXTS, "");
    let page = &kept.page;
    page.give(PROJECT, "ctrl-o", "settings-move", cx);
    let moved = kept.file_lines(cx);
    let rows = [page.app.line("Open Project…", cx), page.app.line("Open Folder…", cx)];

    page.click_in(FOLDER, "settings-reset", cx);
    page.undo(cx);

    assert_eq!(sorted(kept.file_lines(cx)), sorted(moved));
    assert_eq!([page.app.line("Open Project…", cx), page.app.line("Open Folder…", cx)], rows);
}

// Break (bug): a change that was not written can be undone, and the undo takes lines out of the file.
#[gpui_kit::test]
fn a_failed_write_leaves_no_undo(cx: &mut TestAppContext) {
    let kept = Kept::open(cx, TEXTS, "");
    let page = &kept.page;
    // Nothing can be locked where a folder stands.
    std::fs::create_dir(kept.state.path().join("keys.lock")).unwrap();
    page.give(PROJECT, "f9", "settings-save", cx);
    cx.run_until_parked();
    page.app.frame(cx);
    assert!(page.said(cx)[0].starts_with("Cannot save"), "{:?}", page.said(cx));
    assert!(!page.undo_offered(cx));
}

// Break (bug): a control no key reaches or works, or the order is not the drawn one.
#[gpui_kit::test]
fn tab_goes_over_the_controls_and_each_acts_by_keyboard(cx: &mut TestAppContext) {
    let kept = Kept::open(cx, TEXTS, "linux.open-project = f9\nlinux.open-folder = f8\n");
    let page = &kept.page;
    page.click_in(PROJECT, "settings-reset", cx);
    let row = "Open Project…";
    assert_eq!(page.focus(cx), row);

    let x = "";
    let round = ["Undo", x, "Search", "Left list", "Global", "Project", "Show Changed", "Reset All", row];
    for stop in round.iter().chain(&round) {
        page.press("tab", cx);
        assert_eq!(page.focus(cx), *stop);
    }
    for stop in ["Reset All", "Show Changed", "Project", "Global", "Left list", "Search", x, "Undo"] {
        page.press("shift-tab", cx);
        assert_eq!(page.focus(cx), stop);
    }

    page.tab_to("Show Changed", cx);
    enter(page, cx);
    assert_eq!(page.show_changed(cx), "Show Changed (1) | on");
    page.tab_to("Reset All", cx);
    enter(page, cx);
    assert_eq!(page.focus(cx), "Cancel");
    page.press("escape", cx);
    page.tab_to("Undo", cx);
    enter(page, cx);
    assert_eq!(page.said(cx), UNDONE);
    page.tab_to(x, cx);
    enter(page, cx);
    assert!(!page.is_open(cx), "the x");
}

// Break (bug): the focus is lost with the Undo button, or one Escape closes the window over a searched page.
#[gpui_kit::test]
fn after_undo_the_focus_is_on_the_row_or_the_nearest_shown_or_the_field(cx: &mut TestAppContext) {
    for (lines, search, after) in [
        ("", "open", "Open Project…"),
        ("linux.close-tab = ctrl-alt-f9\n", "f9", "Close the tab"),
        ("", "f9", "Search"),
    ] {
        let kept = Kept::open(cx, TEXTS, lines);
        let page = &kept.page;
        let all = page.listed(cx);
        page.give(PROJECT, "f9", "settings-save", cx);
        page.tab_to("Search", cx);
        page.app.typed(search, cx);
        page.tab_to("Undo", cx);
        enter(page, cx);
        assert_eq!(page.focus(cx), after, "{search}");
        page.press("escape", cx);
        assert!(page.is_open(cx), "{after}");
        assert_eq!(page.listed(cx), all, "Escape cleared the search: {after}");
    }
}

// Break (bug): a click beside the controls puts the focus where the page's Escape is not heard.
#[gpui_kit::test]
fn escape_clears_the_search_after_a_click_on_an_empty_place(cx: &mut TestAppContext) {
    let kept = Kept::open(cx, TEXTS, "");
    let page = &kept.page;
    let all = page.listed(cx);
    page.app.typed("open", cx);
    page.app.clicked("settings-header", cx);
    page.press("escape", cx);
    assert!(page.is_open(cx));
    assert_eq!(page.listed(cx), all);
}

// Break (bug): the focus is lost with the row that Show Changed no longer keeps.
#[gpui_kit::test]
fn a_row_that_leaves_show_changed_hands_its_focus_on(cx: &mut TestAppContext) {
    let kept = Kept::open(cx, TEXTS, "linux.open-project = f9\nlinux.open-folder = f8\nlinux.close-tab = f7\n");
    let page = &kept.page;
    let all = page.listed(cx);
    page.app.typed("o", cx);
    page.toggle_changed(cx);

    page.click_in(PROJECT, "settings-reset", cx);
    assert_eq!(page.focus(cx), "Open Folder…", "the next one");
    page.click_cell("settings-row-close-tab", cx);
    page.press("escape", cx);
    page.click_in("settings-row-close-tab", "settings-reset-link", cx);
    assert_eq!(page.focus(cx), "Open Folder…", "none after it: the one before");
    page.click_in(FOLDER, "settings-reset", cx);
    assert_eq!(page.focus(cx), "Open Folder…", "the last change gone: the row itself");
    assert_eq!(page.show_changed(cx), "Show Changed (0) | Show Changed: nothing is changed");
    page.press("escape", cx);
    assert!(page.is_open(cx), "Escape clears the search first");
    assert_eq!(page.listed(cx), all);
}

// Break (bug): after Reset All the focus stays on the button that has just gone off.
#[gpui_kit::test]
fn after_reset_all_the_focus_is_on_undo(cx: &mut TestAppContext) {
    let kept = Kept::open(cx, TEXTS, THREE_CHANGED);
    let page = &kept.page;
    let all = page.listed(cx);
    page.app.typed("open", cx);
    page.tab_to("Reset All", cx);
    enter(page, cx);
    page.tab_to("Reset 3 Shortcuts", cx);
    enter(page, cx);
    assert_eq!(page.focus(cx), "Undo");
    page.press("escape", cx);
    assert!(page.is_open(cx));
    assert_eq!(page.listed(cx), all);
}
