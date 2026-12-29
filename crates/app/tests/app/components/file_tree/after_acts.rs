//! Where the highlighted row, the marked rows and the focus are after the tree's own acts: the next key must act on the
//! row the user sees.

use std::path::Path;
use std::time::Duration;

use ::frame::test_support::set_shortcut_levels;
use gpui_kit::{KeyDownEvent, KeyUpEvent, Keystroke, VisualTestContext};
use workbench::shortcuts::{Edit, Key, Levels, System};

use super::super::editor::TREE_AND_EDITOR;
use super::file_ops::{clipboard_text, opened, write};
use super::*;
use crate::frame::process_init::{init_on_once, window_only};
use crate::scratch_env::scratch;

impl Fixture {
    /// Gives the tree the keyboard and moves to the row `downs` below the first, opening nothing.
    fn walk_to(&self, downs: usize, cx: &mut TestAppContext) {
        self.left_at(self.below_rows(cx), cx);
        for _ in 0..=downs {
            self.tap("down", cx);
        }
    }

    fn settled(&self, key: &'static str, cx: &mut TestAppContext) {
        self.tap(key, cx);
        cx.run_until_parked();
        self.frame(cx);
    }

    /// The highlighted row is `name`, no other row is marked and the tree has the keyboard.
    fn assert_only_row(&self, root: &Path, name: &str, cx: &mut TestAppContext) {
        assert!(self.tree_has_focus(cx), "{name}");
        assert_eq!(self.selected(cx).as_deref(), Some(name));
        self.settled("ctrl-c", cx);
        assert_eq!(clipboard_text(cx), Some(root.join(name).display().to_string()), "Copy takes that row alone");
    }

    fn wait_lines(&self, expected: &[&str], cx: &mut TestAppContext) {
        self.wait_for_files(&format!("rows {expected:?}"), cx, |a, cx| a.lines(cx) == expected);
        self.frame(cx);
    }
}

// Breaks (bug): after F2, a name and Enter no row is highlighted: the next arrow starts from the top, and Delete takes
// whatever file is there.
#[gpui_kit::test]
fn a_row_renamed_by_key_stays_the_highlighted_one(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    for name in ["a.txt", "m.txt", "z.txt"] {
        write(root.join(name), name);
    }
    let app = opened(cx, &root, 3);
    app.walk_to(1, cx);
    app.settled("f2", cx);
    app.name_bar("x.txt", cx);
    app.wait_lines(&["a.txt", "x.txt", "z.txt"], cx);
    app.assert_only_row(&root, "x.txt", cx);
    app.settled("down", cx);
    assert_eq!(app.selected(cx).as_deref(), Some("z.txt"));
    app.settled("up", cx);
    app.settled("delete", cx);
    app.wait_disk("in the trash", cx, || !root.join("x.txt").exists());
    assert!(root.join("a.txt").exists() && root.join("z.txt").exists());
}

// Breaks (bug): a rename from a row's menu that is cancelled or refused leaves the highlight or the marks on other
// rows, and the next Delete takes them instead of the row the bar was for.
#[gpui_kit::test]
fn a_rename_cancelled_or_refused_leaves_its_row_the_only_highlighted_one(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    for name in ["a.txt", "b.txt", "c.txt"] {
        write(root.join(name), name);
    }
    let app = opened(cx, &root, 3);
    let control = Modifiers { control: true, ..Modifiers::default() };
    app.walk_to(0, cx);
    app.click_row_with("b.txt", control, cx);
    app.use_row_menu("c.txt", "Rename...", cx);
    app.settled("escape", cx);
    assert!(!app.shows("tree-create", cx));
    app.assert_only_row(&root, "c.txt", cx);

    app.click_row_with("b.txt", control, cx);
    app.settled("f2", cx);
    app.name_bar("a.txt", cx);
    app.wait_until("the notice", cx, |app, cx| app.notices_with("Cannot rename", cx) == 1);
    app.assert_only_row(&root, "c.txt", cx);
}

// Breaks (bug): a renamed folder comes back closed, with what was open inside it closed too, or loses the highlight.
#[gpui_kit::test]
fn an_expanded_folder_stays_expanded_and_highlighted_when_renamed(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    write(root.join("src/deep/d.rs"), "d");
    write(root.join("z.txt"), "z");
    let app = opened(cx, &root, 2);
    app.walk_to(0, cx);
    app.settled("right", cx);
    app.wait_lines(&["src", "deep", "z.txt"], cx);
    app.settled("down", cx);
    app.settled("right", cx);
    app.wait_lines(&["src", "deep", "d.rs", "z.txt"], cx);
    app.settled("up", cx);
    app.settled("f2", cx);
    app.name_bar("lib", cx);
    app.wait_lines(&["lib", "deep", "d.rs", "z.txt"], cx);
    app.assert_only_row(&root, "lib", cx);
    // The folders are watched under their new paths.
    write(root.join("lib/deep/e.rs"), "e");
    app.wait_lines(&["lib", "deep", "d.rs", "e.rs", "z.txt"], cx);
}

// Breaks (bug): what New File or New Folder made is not highlighted: the next Delete takes the row used before.
#[gpui_kit::test]
fn what_new_file_and_new_folder_make_is_the_highlighted_row(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    write(root.join("a.txt"), "a");
    write(root.join("b.txt"), "b");
    let app = opened(cx, &root, 2);
    let control = Modifiers { control: true, ..Modifiers::default() };
    app.walk_to(0, cx);
    app.click_row_with("b.txt", control, cx);
    app.use_root_menu("New Folder...", cx);
    app.name_bar("p/q", cx);
    app.wait_lines(&["p", "q", "a.txt", "b.txt"], cx);
    assert_eq!(app.selected(cx).as_deref(), Some("q"));
    assert!(app.tree_has_focus(cx));
    app.settled("ctrl-c", cx);
    assert_eq!(clipboard_text(cx), Some(root.join("p/q").display().to_string()));

    app.use_root_menu("New File...", cx);
    app.name_bar("n.txt", cx);
    app.wait_lines(&["p", "q", "a.txt", "b.txt", "n.txt"], cx);
    app.wait_until("the new file open in a tab", cx, |app, cx| app.tabs(cx) == ["n.txt"]);
    assert_eq!(app.selected(cx).as_deref(), Some("n.txt"));
}

// Breaks (bug): after Delete no row is highlighted, so the next arrow starts from the top; or the highlight lands on a
// row far from the deleted one.
#[gpui_kit::test]
fn a_deleted_row_hands_the_highlight_to_the_next_one_or_the_one_before_at_the_end(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    write(root.join("src/m.rs"), "m");
    for name in ["a.txt", "b.txt", "c.txt", "d.txt"] {
        write(root.join(name), name);
    }
    let app = opened(cx, &root, 5);
    app.walk_to(0, cx);
    app.settled("right", cx);
    app.wait_lines(&["src", "m.rs", "a.txt", "b.txt", "c.txt", "d.txt"], cx);

    app.settled("down", cx);
    app.settled("down", cx);
    app.settled("down", cx);
    app.settled("delete", cx);
    app.wait_lines(&["src", "m.rs", "a.txt", "c.txt", "d.txt"], cx);
    app.assert_only_row(&root, "c.txt", cx);

    app.settled("end", cx);
    app.settled("delete", cx);
    app.wait_lines(&["src", "m.rs", "a.txt", "c.txt"], cx);
    app.assert_only_row(&root, "c.txt", cx);

    app.settled("home", cx);
    app.settled("delete", cx);
    app.wait_lines(&["a.txt", "c.txt"], cx);
    app.assert_only_row(&root, "a.txt", cx);

    // A row that went for a reason the tree cannot know (it may have been renamed) is handed to no other.
    std::fs::remove_file(root.join("a.txt")).unwrap();
    app.wait_lines(&["c.txt"], cx);
    app.settled("delete", cx);
    assert!(root.join("c.txt").exists());
}

impl Fixture {
    /// A press alone, or a release alone, with no time passing: what a key held down sends on X11, where no press says
    /// that it is a repeat.
    fn down(&self, key: &'static str, cx: &mut TestAppContext) {
        let keystroke = Keystroke::parse(key).unwrap();
        VisualTestContext::from_window(self.window.into(), cx).simulate_event(KeyDownEvent {
            keystroke,
            is_held: false,
            prefer_character_input: false,
        });
        cx.run_until_parked();
        self.frame(cx);
    }

    fn modifiers(&self, modifiers: Modifiers, cx: &mut TestAppContext) {
        VisualTestContext::from_window(self.window.into(), cx).simulate_modifiers_change(modifiers);
        cx.run_until_parked();
        self.frame(cx);
    }

    fn up(&self, key: &'static str, cx: &mut TestAppContext) {
        let keystroke = Keystroke::parse(key).unwrap();
        VisualTestContext::from_window(self.window.into(), cx).simulate_event(KeyUpEvent { keystroke });
        cx.run_until_parked();
        self.frame(cx);
    }
}

fn three_files(root: &Path) {
    for name in ["a.txt", "b.txt", "c.txt"] {
        write(root.join(name), name);
    }
}

// Breaks (bug): a held Delete key takes one file after another, the highlight moving on under it.
#[gpui_kit::test]
fn a_held_delete_takes_one_file_though_no_press_says_it_is_held(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    three_files(&root);
    let app = opened(cx, &root, 3);
    app.walk_to(0, cx);
    app.down("delete", cx);
    app.wait_lines(&["b.txt", "c.txt"], cx);
    // Repeats as bare presses, then as a release with its press right after it.
    app.down("delete", cx);
    app.down("delete", cx);
    app.up("delete", cx);
    app.down("delete", cx);
    app.up("delete", cx);
    cx.executor().advance_clock(Duration::from_millis(5));
    app.down("delete", cx);
    // A bare press after a pair: the release of that pair was the system's, however long ago it is now.
    cx.executor().advance_clock(Duration::from_millis(40));
    app.down("delete", cx);
    assert!(root.join("b.txt").exists() && root.join("c.txt").exists());
}

// Breaks (bug): a second real press is taken for a repeat and does nothing.
#[gpui_kit::test]
fn two_presses_of_delete_take_two_files(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    three_files(&root);
    let app = opened(cx, &root, 3);
    app.walk_to(0, cx);
    app.down("delete", cx);
    app.up("delete", cx);
    app.wait_lines(&["b.txt", "c.txt"], cx);
    cx.executor().advance_clock(Duration::from_millis(100));
    app.down("delete", cx);
    app.wait_lines(&["c.txt"], cx);
}

// Breaks (bug): a release that went elsewhere, or was never sent, swallows the next real press of Delete.
#[gpui_kit::test]
fn delete_works_after_its_release_was_not_heard(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    three_files(&root);
    let app = opened(cx, &root, 3);
    app.walk_to(0, cx);
    app.down("delete", cx);
    app.wait_lines(&["b.txt", "c.txt"], cx);
    cx.update_window(app.window.into(), |_, window, cx| window.blur(cx)).unwrap();
    app.frame(cx);
    app.left_at(app.below_rows(cx), cx);
    app.frame(cx);
    app.down("delete", cx);
    app.wait_lines(&["c.txt"], cx);

    write(root.join("d.txt"), "d");
    app.wait_lines(&["c.txt", "d.txt"], cx);
    app.down("ctrl-c", cx);
    app.down("delete", cx);
    app.wait_lines(&["d.txt"], cx);
}

// Breaks (bug): Delete set to a key of a window row: the window's act runs instead, and the next key the tree hears
// deletes the row then highlighted or the one the press was for.
#[gpui_kit::test]
fn delete_on_the_key_of_a_window_row_takes_the_row_and_nothing_later(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    three_files(&root);
    let app = opened(cx, &root, 3);
    let key = Key::parse("ctrl-w").expect("a key");
    let mut levels = Levels::default();
    levels.global.apply(&[Edit { row: "tree-delete".to_string(), keys: Some(vec![key]), moved: Vec::new() }]);
    cx.update(|cx| set_shortcut_levels(cx, levels));
    app.click_row_with("b.txt", Modifiers::default(), cx);
    app.wait_until("b.txt open in a tab", cx, |app, cx| app.tabs(cx) == ["b.txt"]);
    app.settled("up", cx);
    app.down("ctrl-w", cx);
    app.up("ctrl-w", cx);
    app.wait_lines(&["b.txt", "c.txt"], cx);
    assert_eq!(app.tabs(cx), ["b.txt"]);
    app.settled("down", cx);
    cx.run_until_parked();
    assert!(root.join("b.txt").exists() && root.join("c.txt").exists());
}

/// The window as macOS has it, where `platform` is Cmd; the second value is the process's home.
fn opened_on_macos(cx: &mut TestAppContext, root: &Path) -> (Fixture, tempfile::TempDir) {
    scratch();
    let home = init_on_once(cx, TREE_AND_EDITOR, System::Macos);
    let app = window_only(cx, Some(root));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 3);
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.frame(cx);
    (app, home)
}

// Breaks (bug): with Delete on a Cmd / Super key, held down it takes one file after another; or after Cmd is let go,
// whose release of the other key macOS never sends, the next press does nothing.
#[gpui_kit::test]
fn a_held_delete_with_cmd_takes_one_file_until_cmd_is_let_go(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    three_files(&root);
    let (app, _home) = opened_on_macos(cx, &root);
    app.walk_to(0, cx);
    let command = Modifiers { platform: true, ..Modifiers::default() };
    app.modifiers(command, cx);
    app.down("cmd-backspace", cx);
    app.wait_lines(&["b.txt", "c.txt"], cx);
    app.down("cmd-backspace", cx);
    app.down("cmd-backspace", cx);
    assert!(root.join("b.txt").exists() && root.join("c.txt").exists());

    app.modifiers(Modifiers::default(), cx);
    app.modifiers(command, cx);
    app.down("cmd-backspace", cx);
    app.wait_lines(&["c.txt"], cx);
}

// Breaks (bug): Cmd pressed before the tree had the keyboard: after Cmd is let go the next Cmd+Backspace does nothing.
#[gpui_kit::test]
fn cmd_let_go_counts_though_cmd_went_down_outside_the_tree(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    three_files(&root);
    let (app, _home) = opened_on_macos(cx, &root);
    app.walk_to(0, cx);
    cx.update_window(app.window.into(), |_, window, cx| window.blur(cx)).unwrap();
    app.frame(cx);
    let command = Modifiers { platform: true, ..Modifiers::default() };
    app.modifiers(command, cx);
    app.click_row_with("b.txt", command, cx);
    app.down("cmd-backspace", cx);
    app.wait_lines(&["c.txt"], cx);

    app.modifiers(Modifiers::default(), cx);
    app.modifiers(command, cx);
    app.down("cmd-backspace", cx);
    app.wait_disk("in the trash", cx, || !root.join("c.txt").exists());
}

// Breaks (bug): a key pressed before Delete and let go after it makes the held Delete take a second file.
#[gpui_kit::test]
fn a_late_release_of_an_earlier_key_leaves_a_held_delete_at_one_file(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    three_files(&root);
    let app = opened(cx, &root, 3);
    app.walk_to(0, cx);
    app.down("down", cx);
    app.down("delete", cx);
    app.wait_lines(&["a.txt", "c.txt"], cx);
    app.up("down", cx);
    cx.executor().advance_clock(Duration::from_millis(500));
    app.down("delete", cx);
    cx.run_until_parked();
    assert!(root.join("a.txt").exists() && root.join("c.txt").exists());
}
