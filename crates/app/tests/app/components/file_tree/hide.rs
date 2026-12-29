//! Hide and Always Show in the menu of a row: the project's list, the line with Undo and what of it other windows see.

use gpui_kit::Modifiers;
use workbench::signed::Answer;

use super::kept::{close, window};
use super::*;

const LINE: &str = "tree-hidden-line";

fn project() -> (tempfile::TempDir, PathBuf) {
    let (guard, folder) = dir();
    std::fs::create_dir_all(folder.join("docs/old")).unwrap();
    // Else its row comes with the first write and, with the hidden ones shown, moves the others under the pointer.
    std::fs::create_dir(folder.join(".side")).unwrap();
    for name in ["docs/old/x.txt", "docs/new.txt", "a.txt", "b.txt", "c.txt"] {
        std::fs::write(folder.join(name), "").unwrap();
    }
    (guard, folder)
}

fn lines(file: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    text.lines().filter(|line| !line.starts_with('#') && !line.starts_with("format")).map(str::to_string).collect()
}

struct Hiding {
    app: Fixture,
    home: tempfile::TempDir,
    folder: PathBuf,
    _guard: tempfile::TempDir,
}

impl Hiding {
    fn open(cx: &mut TestAppContext) -> Self {
        let (_guard, folder) = project();
        let home = tempfile::tempdir().unwrap();
        let app = window(cx, home.path(), &folder);
        app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 4);
        Self { app, home, folder, _guard }
    }

    fn file(&self) -> PathBuf {
        self.folder.join(".side/hidden")
    }

    fn wait_file(&self, expected: &[&str], cx: &mut TestAppContext) {
        self.app.wait_for_files("the project's list", cx, |_, _| self.file().exists() && lines(&self.file()) == expected);
    }

    /// Without `.side`.
    fn names(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.app.tree_names(cx).into_iter().filter(|name| name != ".side").collect()
    }

    /// The line about the last act.
    fn said(&self, cx: &mut TestAppContext) -> Option<String> {
        cx.update(|cx| self.app.tree_view(cx)?.read(cx).hidden_line_text(cx))
    }

    fn eye(&self, cx: &mut TestAppContext) {
        self.app.click("toggle-hidden", cx);
        self.app.frame(cx);
    }

    fn global(&self) -> PathBuf {
        self.home.path().join(".simple-ide/hidden")
    }
}

// Breaks (bug): Hide takes every file of that name, needs a restart, loses the highlight or has no way back.
#[gpui_kit::test]
fn hide_takes_this_one_entry_and_undo_brings_it_back(cx: &mut TestAppContext) {
    let hiding = Hiding::open(cx);
    let app = &hiding.app;
    app.select_row("a.txt", cx);
    app.use_row_menu("a.txt", "Hide", cx);
    assert_eq!(hiding.names(cx), ["docs", "b.txt", "c.txt"]);
    assert_eq!(app.selected(cx).as_deref(), Some("b.txt"));
    assert!(app.tree_has_focus(cx));
    assert!(app.shows(LINE, cx));
    assert_eq!(hiding.said(cx).as_deref(), Some("“a.txt” is hidden in this project."));
    hiding.wait_file(&["hide = /a.txt"], cx);

    app.click("tree-hidden-undo", cx);
    app.frame(cx);
    assert_eq!(hiding.names(cx), ["docs", "a.txt", "b.txt", "c.txt"]);
    assert!(!app.shows(LINE, cx) && app.tree_has_focus(cx));
    hiding.wait_file(&[], cx);
}

// Breaks (bug): the row of a hidden entry says Hide again; Always Show leaves a needless row, or changes the user's own
// list for every project.
#[gpui_kit::test]
fn always_show_takes_the_projects_row_away_or_makes_an_exception(cx: &mut TestAppContext) {
    let hiding = Hiding::open(cx);
    let app = &hiding.app;
    std::fs::create_dir(hiding.folder.join(".git")).unwrap();
    app.use_row_menu("b.txt", "Hide", cx);
    hiding.wait_file(&["hide = /b.txt"], cx);
    app.click("tree-hidden-show", cx);
    app.wait_for_files("all", cx, |_, cx| hiding.names(cx) == [".git", "docs", "a.txt", "b.txt", "c.txt"]);
    assert_eq!(app.row_tooltip("b.txt", cx).as_deref(), Some("Hidden by /b.txt (this project)"));

    app.right_click_row("b.txt", cx);
    assert!(app.menu_labels(0, cx).contains(&"Always Show".to_string()));
    app.tap("escape", cx);
    app.use_row_menu("b.txt", "Always Show", cx);
    hiding.wait_file(&[], cx);
    app.use_row_menu(".git", "Always Show", cx);
    hiding.wait_file(&["show = /.git"], cx);
    assert!(!hiding.global().exists(), "the user's own list is left alone");
    hiding.eye(cx);
    assert_eq!(hiding.names(cx), [".git", "docs", "a.txt", "b.txt", "c.txt"]);
}

// Breaks (bug): of several marked rows one is hidden, or each needs an Undo of its own.
#[gpui_kit::test]
fn hide_covers_the_marked_rows_with_one_undo(cx: &mut TestAppContext) {
    let hiding = Hiding::open(cx);
    let app = &hiding.app;
    app.click_row_with("a.txt", Modifiers::default(), cx);
    app.click_row_with("c.txt", Modifiers { shift: true, ..Default::default() }, cx);
    app.use_row_menu("b.txt", "Hide", cx);
    assert_eq!(hiding.names(cx), ["docs"]);
    let text = hiding.said(cx);
    assert_eq!(text.as_deref(), Some("3 entries are hidden in this project."));
    hiding.wait_file(&["hide = /a.txt", "hide = /b.txt", "hide = /c.txt"], cx);
    app.click("tree-hidden-undo", cx);
    app.frame(cx);
    assert_eq!(hiding.names(cx), ["docs", "a.txt", "b.txt", "c.txt"]);
}

// Breaks (bug): Hide is offered where it can do nothing, with no word why.
#[gpui_kit::test]
fn hide_is_off_with_the_reason_on_the_open_folder_and_inside_a_hidden_one(cx: &mut TestAppContext) {
    let hiding = Hiding::open(cx);
    let app = &hiding.app;
    let reason = |app: &Fixture, label: &str, cx: &mut TestAppContext| {
        let row = app.menu_levels(cx)[0].iter().find(|row| row.label == label).expect("the row").clone();
        app.tap("escape", cx);
        (row.enabled, row.reason)
    };
    let at = app.below_rows(cx);
    app.right_at(at, cx);
    assert_eq!(reason(app, "Hide", cx), (false, Some("Not for the open folder itself.".into())));

    app.use_row_menu("docs", "Hide", cx);
    hiding.eye(cx);
    app.tree_row(app.menu_row_of("docs", cx), cx);
    app.wait_for_files("docs", cx, |a, cx| a.tree_names(cx).contains(&"new.txt".to_string()));
    app.right_click_row("new.txt", cx);
    assert_eq!(reason(app, "Hide", cx), (false, Some("Inside a hidden folder.".into())));
}

// Breaks (bug): Hide needs the mouse on a file.
#[gpui_kit::test]
fn a_file_is_hidden_by_the_keyboard_alone(cx: &mut TestAppContext) {
    let hiding = Hiding::open(cx);
    let app = &hiding.app;
    app.select_row("c.txt", cx);
    app.tap("shift-f10", cx);
    while app.menu_levels(cx)[0].iter().find(|row| row.highlighted).is_none_or(|row| row.label != "Hide") {
        app.tap("down", cx);
    }
    app.tap("enter", cx);
    assert_eq!(hiding.names(cx), ["docs", "a.txt", "b.txt"]);
    assert_eq!(app.selected(cx).as_deref(), Some("b.txt"));
}

// Breaks (bug): what was hidden is back after a restart; a list from a colleague hides files before the user accepts it,
// or an accepted one waits for the next opening.
#[gpui_kit::test]
fn the_list_lasts_and_a_foreign_one_waits_for_the_answer(cx: &mut TestAppContext) {
    let hiding = Hiding::open(cx);
    hiding.app.use_row_menu("a.txt", "Hide", cx);
    hiding.wait_file(&["hide = /a.txt"], cx);
    let Hiding { app, home, folder, _guard } = hiding;
    close(app, cx);

    let second = window(cx, home.path(), &folder);
    second.wait_for_files("the kept list", cx, |a, cx| a.tree_names(cx) == ["docs", "b.txt", "c.txt"]);
    close(second, cx);

    std::fs::write(folder.join(".side/hidden"), "# x\nformat = 1\nhide = *.txt\n").unwrap();
    let refused = home.path().join(".simple-ide");
    crate::frame::answer_side(&refused, &folder, Answer::Defaults);
    let third = window(cx, home.path(), &folder);
    third.wait_for_files("nothing of it acts", cx, |a, cx| a.tree_names(cx) == ["docs", "a.txt", "b.txt", "c.txt"]);
    third.use_row_menu("b.txt", "Hide", cx);
    third.wait_for_files("the refused file is replaced", cx, |_, _| lines(&folder.join(".side/hidden")) == ["hide = /b.txt"]);
}

// Breaks (bug): the user's own list, changed in another window, waits for a restart here; a damaged one hides nothing.
#[gpui_kit::test]
fn the_users_list_is_read_again_when_the_window_becomes_active(cx: &mut TestAppContext) {
    let hiding = Hiding::open(cx);
    let app = &hiding.app;
    let activate = |cx: &mut TestAppContext| {
        cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
        cx.run_until_parked();
        gpui_kit::VisualTestContext::from_window(app.window.into(), cx).deactivate_window();
        cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
        cx.run_until_parked();
    };
    std::fs::create_dir_all(hiding.global().parent().unwrap()).unwrap();
    std::fs::write(hiding.global(), "format = 1\nhide = docs\nsystem-rule = on\n").unwrap();
    activate(cx);
    app.wait_for_files("docs hidden", cx, |_, cx| hiding.names(cx) == ["a.txt", "b.txt", "c.txt"]);
    std::fs::write(hiding.global(), "nothing\n").unwrap();
    std::fs::create_dir(hiding.folder.join(".git")).unwrap();
    activate(cx);
    app.wait_for_files("the initial list", cx, |_, cx| hiding.names(cx) == ["docs", "a.txt", "b.txt", "c.txt"]);
}

fn activate(app: &Fixture, cx: &mut TestAppContext) {
    gpui_kit::VisualTestContext::from_window(app.window.into(), cx).deactivate_window();
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.settle_layout(cx);
}

const FOREIGN: &str = "# x\nformat = 1\nhide = b.txt\n";

// Breaks (bug): Restore Settings, which promises to write what this window has, loses the user's list, for the window
// dropped it when it read the file that a pull brought.
#[gpui_kit::test]
fn restore_settings_brings_the_users_list_back_over_a_pulled_one(cx: &mut TestAppContext) {
    let hiding = Hiding::open(cx);
    let app = &hiding.app;
    app.use_row_menu("a.txt", "Hide", cx);
    hiding.wait_file(&["hide = /a.txt"], cx);
    std::fs::write(hiding.file(), FOREIGN).unwrap();
    activate(app, cx);
    app.wait_until("the question", cx, |app, cx| app.shows("arrived-restore", cx));
    assert_eq!(hiding.names(cx), ["docs", "b.txt", "c.txt"], "what is in force stays until the answer");
    app.press_button("arrived-restore", cx);
    hiding.wait_file(&["hide = /a.txt"], cx);
    assert_eq!(hiding.names(cx), ["docs", "b.txt", "c.txt"]);
}

// Breaks (bug): after Use These Settings the list waits for the next opening; after Stay on Defaults something of either
// list goes on.
#[gpui_kit::test]
fn an_answer_about_a_pulled_list_acts_at_once(cx: &mut TestAppContext) {
    for (button, left) in [("arrived-use", ["docs", "a.txt", "c.txt"].as_slice()), ("arrived-stay", &["docs", "a.txt", "b.txt", "c.txt"])] {
        let hiding = Hiding::open(cx);
        let app = &hiding.app;
        app.use_row_menu("a.txt", "Hide", cx);
        hiding.wait_file(&["hide = /a.txt"], cx);
        std::fs::write(hiding.file(), FOREIGN).unwrap();
        activate(app, cx);
        app.wait_until("the question", cx, |app, cx| app.shows(button, cx));
        app.press_button(button, cx);
        app.wait_for_files(button, cx, |_, cx| hiding.names(cx) == left);
    }
}

// Breaks (bug): a list deleted under the open window takes the user's rows with it at the next Hide.
#[gpui_kit::test]
fn a_deleted_list_is_made_again_whole_by_the_next_hide(cx: &mut TestAppContext) {
    let hiding = Hiding::open(cx);
    let app = &hiding.app;
    app.use_row_menu("a.txt", "Hide", cx);
    hiding.wait_file(&["hide = /a.txt"], cx);
    std::fs::remove_file(hiding.file()).unwrap();
    activate(app, cx);
    app.use_row_menu("b.txt", "Hide", cx);
    hiding.wait_file(&["hide = /a.txt", "hide = /b.txt"], cx);
}

// Breaks (bug): one Hide in this version takes a newer version's settings out of the shared file.
#[gpui_kit::test]
fn lines_of_a_newer_version_stay_in_the_file(cx: &mut TestAppContext) {
    let (_guard, folder) = project();
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(folder.join(".side")).unwrap();
    let file = folder.join(".side/hidden");
    std::fs::write(&file, "# x\nformat = 1\nnested = on\n").unwrap();
    crate::frame::answer_side(&home.path().join(".simple-ide"), &folder, Answer::Accept);
    let app = window(cx, home.path(), &folder);
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 4);
    app.use_row_menu("a.txt", "Hide", cx);
    app.wait_for_files("both lines", cx, |_, _| {
        let lines = lines(&file);
        lines.len() == 2 && lines.contains(&"nested = on".to_string()) && lines.contains(&"hide = /a.txt".to_string())
    });
}

// Breaks (bug): a Hide made right before another project opens is lost without a word.
#[gpui_kit::test]
fn a_hide_is_saved_though_another_project_is_opened_at_once(cx: &mut TestAppContext) {
    let hiding = Hiding::open(cx);
    let (_other, other) = dir();
    hiding.app.use_row_menu("a.txt", "Hide", cx);
    hiding.app.use_row_menu("b.txt", "Hide", cx);
    hiding.app.take(&other, ::frame::test_support::Origin::ByUser, cx);
    hiding.wait_file(&["hide = /a.txt", "hide = /b.txt"], cx);
}

// Breaks (bug): a new file of a hidden name is made and nothing says why it is not among the others, or the way to show it
// changes the user's own list.
#[gpui_kit::test]
fn a_new_file_that_a_rule_hides_is_told_of_and_can_always_be_shown(cx: &mut TestAppContext) {
    let hiding = Hiding::open(cx);
    let app = &hiding.app;
    app.use_row_menu("a.txt", "New File...", cx);
    app.name_bar("Thumbs.db", cx);
    app.wait_until("the line", cx, |app, cx| app.shows(LINE, cx));
    assert_eq!(hiding.said(cx).as_deref(), Some("“Thumbs.db” is made, and hidden by the rule Thumbs.db."));
    app.click("tree-hidden-always", cx);
    hiding.wait_file(&["show = /Thumbs.db"], cx);
    assert_eq!(hiding.said(cx).as_deref(), Some("“Thumbs.db” is always shown in this project."));
    assert!(!hiding.global().exists());
}

// Breaks (bug): what is pasted vanishes without a word, or of several entries the last one alone is told of.
#[gpui_kit::test]
fn pasted_entries_that_a_rule_hides_are_told_of_together(cx: &mut TestAppContext) {
    let hiding = Hiding::open(cx);
    let app = &hiding.app;
    let (_other, other) = dir();
    for name in ["Thumbs.db", ".DS_Store", "seen.txt"] {
        std::fs::write(other.join(name), "").unwrap();
    }
    let paths = [other.join("Thumbs.db"), other.join(".DS_Store"), other.join("seen.txt")];
    let text: Vec<_> = paths.iter().map(|path| path.display().to_string()).collect();
    cx.write_to_clipboard(ClipboardItem::new_string(text.join("\n")));
    app.use_row_menu("a.txt", "Paste", cx);
    app.wait_for_files("both", cx, |_, cx| {
        hiding.said(cx).as_deref() == Some("2 entries are made, and hidden.")
            && hiding.names(cx) == ["docs", "a.txt", "b.txt", "c.txt", "seen.txt"]
    });
    app.click("tree-hidden-always", cx);
    hiding.wait_file(&["show = /.DS_Store", "show = /Thumbs.db"], cx);
}

// Breaks (bug): a renamed file is gone without a word, and the highlight with it.
#[gpui_kit::test]
fn a_new_name_that_a_rule_hides_is_told_of_and_the_highlight_goes_on(cx: &mut TestAppContext) {
    let hiding = Hiding::open(cx);
    let app = &hiding.app;
    app.click_row_with("a.txt", Modifiers::default(), cx);
    app.use_row_menu("a.txt", "Rename...", cx);
    app.name_bar("Thumbs.db", cx);
    app.wait_until("the line", cx, |app, cx| app.shows(LINE, cx));
    assert_eq!(hiding.said(cx).as_deref(), Some("“Thumbs.db” is renamed, and hidden by the rule Thumbs.db."));
    assert_eq!(hiding.names(cx), ["docs", "b.txt", "c.txt"]);
    assert_eq!(app.selected(cx).as_deref(), Some("b.txt"));
}

// Breaks (bug): a hidden entry comes back when it, or a folder above it, gets another name; its row stays behind.
#[gpui_kit::test]
fn the_projects_row_goes_along_with_a_rename(cx: &mut TestAppContext) {
    let hiding = Hiding::open(cx);
    let app = &hiding.app;
    app.use_row_menu("b.txt", "Hide", cx);
    hiding.wait_file(&["hide = /b.txt"], cx);
    hiding.eye(cx);
    app.use_row_menu("b.txt", "Rename...", cx);
    app.name_bar("z.txt", cx);
    hiding.wait_file(&["hide = /z.txt"], cx);
    assert!(!app.shows(LINE, cx), "it was hidden before: nothing new, and the old Undo is about the old path");
    hiding.eye(cx);
    app.wait_for_files("still hidden", cx, |_, cx| hiding.names(cx) == ["docs", "a.txt", "c.txt"]);
}

// Breaks (bug): a file that is always shown is said to be hidden under its new name, and the highlight leaves it.
#[gpui_kit::test]
fn an_always_shown_file_stays_shown_and_selected_under_its_new_name(cx: &mut TestAppContext) {
    let (_guard, folder) = project();
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(home.path().join(".simple-ide")).unwrap();
    std::fs::write(home.path().join(".simple-ide/hidden"), "format = 1\nhide = *.txt\n").unwrap();
    let file = folder.join(".side/hidden");
    std::fs::write(&file, "# x\nformat = 1\nshow = /a.txt\n").unwrap();
    crate::frame::answer_side(&home.path().join(".simple-ide"), &folder, Answer::Accept);
    let app = window(cx, home.path(), &folder);
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx) == [".side", "docs", "a.txt"]);
    app.click_row_with("a.txt", Modifiers::default(), cx);
    app.use_row_menu("a.txt", "Rename...", cx);
    app.name_bar("z.txt", cx);
    app.wait_for_files("the row", cx, |_, _| lines(&file) == ["show = /z.txt"]);
    assert_eq!(app.tree_names(cx), [".side", "docs", "z.txt"]);
    assert!(!app.shows(LINE, cx));
    assert_eq!(app.selected(cx).as_deref(), Some("z.txt"));
}
