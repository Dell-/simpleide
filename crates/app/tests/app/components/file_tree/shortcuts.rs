//! The tree's keys: Rename, Delete, Copy and Paste act on the selected row as the menu does, and nowhere else; Go to
//! the file tree; the rows the File tree gives.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use ::frame::registry::Launch;
use ::frame::test_support::{Origin, shortcut_keys, shortcut_sections};
use component_set::Choices;
use contract::Component;
use gpui_kit::{KeyDownEvent, KeyUpEvent, Keystroke, VisualTestContext};
use workbench::shortcuts::System;

use super::super::editor::TREE_AND_EDITOR;
use super::file_ops::{clipboard_text, copy_lines, opened, write};
use super::*;
use crate::frame::process_init::{init_on_once, init_on_once_with, window_only};
use crate::scratch_env::scratch;

/// Rename, Delete, Copy and Paste as each system presses them.
const KEYS: [(System, [&str; 4]); 3] = [
    (System::Linux, ["f2", "delete", "ctrl-c", "ctrl-v"]),
    (System::Windows, ["f2", "delete", "ctrl-c", "ctrl-v"]),
    (System::Macos, ["f2", "cmd-backspace", "cmd-c", "cmd-v"]),
];

static WITH_TERMINAL: &[Component] =
    &[file_tree_component::COMPONENT, editor_component::COMPONENT, terminal_component::COMPONENT];

impl Fixture {
    pub(super) fn select_row(&self, name: &str, cx: &mut TestAppContext) {
        let index = self.menu_row_of(name, cx);
        self.tree_row(index, cx);
        cx.run_until_parked();
        self.frame(cx);
    }

    fn act(&self, keystrokes: &str, cx: &mut TestAppContext) {
        self.keys(keystrokes, cx);
        cx.run_until_parked();
        self.frame(cx);
    }

    fn repeat_key(&self, key: &'static str, cx: &mut TestAppContext) {
        let keystroke = Keystroke::parse(key).unwrap();
        let mut window = VisualTestContext::from_window(self.window.into(), cx);
        window.simulate_event(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: true,
            prefer_character_input: false,
        });
        window.simulate_event(KeyUpEvent { keystroke });
        window.run_until_parked();
    }
}

fn gone(path: &Path) -> bool {
    !path.exists() && scratch().trashed(path).is_some()
}

// Breaks (bug): a default never matches, `delete` or `cmd-backspace` is refused as a bare key, or a key does another
// act than the menu's entry of that name.
#[gpui_kit::test]
fn each_system_renames_copies_pastes_and_deletes_the_selected_row_by_key(cx: &mut TestAppContext) {
    for (system, [rename, delete, copy, paste]) in KEYS {
        let (_guard, root) = dir();
        write(root.join("a.txt"), "A");
        std::fs::create_dir(root.join("dest")).unwrap();
        scratch();
        let _home = init_on_once(cx, TREE_AND_EDITOR, system);
        let app = window_only(cx, Some(&root));
        app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 2);

        app.select_row("a.txt", cx);
        app.act(copy, cx);
        assert_eq!(clipboard_text(cx), Some(root.join("a.txt").display().to_string()), "{system:?}");
        app.select_row("dest", cx);
        app.act(paste, cx);
        app.wait_disk("the file copied into the selected folder", cx, || root.join("dest/a.txt").exists());

        app.wait_for_files("dest listed", cx, |a, cx| a.lines(cx).len() == 3);
        app.select_row("a.txt", cx);
        app.act(rename, cx);
        app.name_bar("b.txt", cx);
        app.wait_disk("renamed", cx, || root.join("dest/b.txt").exists() && !root.join("dest/a.txt").exists());

        app.wait_for_files("the new name listed", cx, |a, cx| a.lines(cx).contains(&"b.txt".to_string()));
        app.select_row("b.txt", cx);
        app.act(delete, cx);
        app.wait_disk("in the trash", cx, || gone(&root.join("dest/b.txt")));
    }
}

// Breaks (bug): a paste key on a file row pastes into the open folder instead of the folder that holds the file.
#[gpui_kit::test]
fn the_paste_key_on_a_file_row_pastes_into_its_folder(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    write(root.join("src/m.rs"), "M");
    write(root.join("other.txt"), "O");
    let app = opened(cx, &root, 2);
    app.select_row("src", cx);
    app.wait_for_files("src listed", cx, |a, cx| a.lines(cx).contains(&"m.rs".to_string()));
    copy_lines(&[&root.join("other.txt")], cx);
    app.select_row("m.rs", cx);
    app.act("ctrl-v", cx);
    app.wait_disk("pasted next to m.rs", cx, || root.join("src/other.txt").exists());
}

// Breaks (bug): a key acts on another set of rows than the menu: only the selected row while it is one of the marked
// ones, or some rows while the marked and the selected rows look alike.
#[gpui_kit::test]
fn copy_and_delete_take_the_marked_rows_and_do_nothing_when_the_selected_row_is_outside_them(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    for name in ["a", "b", "c", "d"] {
        write(root.join(name), name);
    }
    let app = opened(cx, &root, 4);
    let control = Modifiers { control: true, ..Modifiers::default() };
    app.select_row("a", cx);
    app.click_row_with("c", control, cx);
    app.click_row_with("d", control, cx);

    app.act("down", cx);
    assert_eq!(app.selected(cx).as_deref(), Some("b"));
    copy_lines(&[Path::new("/kept")], cx);
    app.act("ctrl-c delete", cx);
    assert_eq!(clipboard_text(cx).as_deref(), Some("/kept"));
    for name in ["a", "b", "c", "d"] {
        assert!(root.join(name).exists(), "{name} stays");
    }

    app.act("down", cx);
    app.act("ctrl-c", cx);
    let all = ["a", "c", "d"].map(|name| root.join(name).display().to_string()).join("\n");
    assert_eq!(clipboard_text(cx), Some(all));
    app.act("delete", cx);
    app.wait_disk("the marked rows in the trash", cx, || ["a", "c", "d"].iter().all(|n| gone(&root.join(n))));
    assert!(root.join("b").exists());
}

// Breaks (bug): a mark inside a collapsed folder, which the user cannot see, leaves Delete and Copy dead.
#[gpui_kit::test]
fn a_mark_that_is_not_listed_does_not_block_copy_or_delete(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    write(root.join("src/m.rs"), "M");
    write(root.join("src/n.rs"), "N");
    write(root.join("other.txt"), "O");
    let app = opened(cx, &root, 2);
    app.select_row("src", cx);
    app.wait_for_files("src listed", cx, |a, cx| a.lines(cx).len() == 4);
    app.select_row("m.rs", cx);
    app.click_row_with("n.rs", Modifiers { control: true, ..Modifiers::default() }, cx);
    app.act("up left down", cx);
    assert_eq!(app.selected(cx).as_deref(), Some("other.txt"));

    app.act("ctrl-c", cx);
    assert_eq!(clipboard_text(cx), Some(root.join("other.txt").display().to_string()));
    app.act("delete", cx);
    app.wait_disk("in the trash", cx, || gone(&root.join("other.txt")));
    assert!(root.join("src/m.rs").exists() && root.join("src/n.rs").exists());
}

// Breaks (bug): Delete on a marked row also takes the marked rows of a folder collapsed since, which the user cannot see.
#[gpui_kit::test]
fn collapsing_a_folder_takes_its_rows_out_of_the_marked_ones(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    write(root.join("src/m.rs"), "M");
    write(root.join("src/n.rs"), "N");
    write(root.join("a.txt"), "A");
    write(root.join("b.txt"), "B");
    let app = opened(cx, &root, 3);
    let control = Modifiers { control: true, ..Modifiers::default() };
    app.select_row("src", cx);
    app.wait_for_files("src listed", cx, |a, cx| a.lines(cx).len() == 5);
    app.select_row("m.rs", cx);
    for name in ["n.rs", "a.txt", "b.txt"] {
        app.click_row_with(name, control, cx);
    }
    app.act("up left", cx);
    app.act("right", cx);
    app.act("down down down", cx);
    assert_eq!(app.selected(cx).as_deref(), Some("a.txt"));

    app.act("ctrl-c", cx);
    let seen = ["a.txt", "b.txt"].map(|name| root.join(name).display().to_string()).join("\n");
    assert_eq!(clipboard_text(cx), Some(seen), "the rows of the collapsed folder are no longer marked");
    app.act("delete", cx);
    app.wait_disk("in the trash", cx, || gone(&root.join("a.txt")) && gone(&root.join("b.txt")));
    assert!(root.join("src/m.rs").exists() && root.join("src/n.rs").exists());
}

// Breaks (bug): a held or repeated Delete moves the same path again and says "Cannot move ... to the trash" about a file
// that is gone.
#[gpui_kit::test]
fn a_repeated_delete_moves_the_file_once_and_says_nothing(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    write(root.join("a.txt"), "A");
    write(root.join("b.txt"), "B");
    let app = opened(cx, &root, 2);
    app.select_row("a.txt", cx);
    cx.update_window(app.window.into(), |_, window, cx| {
        for _ in 0..2 {
            window.dispatch_keystroke(Keystroke::parse("delete").unwrap(), cx);
        }
    })
    .unwrap();
    cx.run_until_parked();
    app.repeat_key("delete", cx);
    app.wait_for_files("a.txt gone from the tree", cx, |a, cx| a.tree_names(cx) == ["b.txt"]);
    app.repeat_key("delete", cx);
    assert!(gone(&root.join("a.txt")));
    assert!(root.join("b.txt").exists(), "the held key does not go on to the next row");
    assert_eq!(app.notices(cx), Vec::<String>::new());
}

// Breaks (bug): after a change on disk Delete takes a marked file that no row shows, or says "Cannot move ... to the
// trash" about a marked file that is gone; or a listing that keeps the rows drops their marks.
#[gpui_kit::test]
fn a_change_on_disk_leaves_only_listed_rows_marked(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    write(root.join("src/m.rs"), "M");
    write(root.join("gone.txt"), "G");
    write(root.join("other.txt"), "O");
    let app = opened(cx, &root, 3);
    let control = Modifiers { control: true, ..Modifiers::default() };
    app.select_row("src", cx);
    app.wait_for_files("src listed", cx, |a, cx| a.lines(cx).len() == 4);
    app.select_row("other.txt", cx);
    app.click_row_with("m.rs", control, cx);
    app.click_row_with("gone.txt", control, cx);
    let copied =
        |names: &[&str]| Some(names.iter().map(|n| root.join(n).display().to_string()).collect::<Vec<_>>().join("\n"));

    write(root.join("src/n.rs"), "N");
    app.wait_for_files("src listed again", cx, |a, cx| a.lines(cx).len() == 5);
    app.act("ctrl-c", cx);
    assert_eq!(clipboard_text(cx), copied(&["other.txt", "src/m.rs", "gone.txt"]));

    let (_elsewhere_guard, elsewhere) = dir();
    std::fs::remove_file(root.join("gone.txt")).unwrap();
    std::fs::rename(root.join("src"), elsewhere.join("src")).unwrap();
    app.wait_for_files("src and gone.txt listed away", cx, |a, cx| a.lines(cx) == ["other.txt"]);
    std::fs::rename(elsewhere.join("src"), root.join("src")).unwrap();
    app.wait_for_files("src back", cx, |a, cx| a.lines(cx) == ["src", "other.txt"]);
    app.act("ctrl-c", cx);
    assert_eq!(clipboard_text(cx), copied(&["other.txt"]));
    app.act("delete", cx);
    app.wait_disk("in the trash", cx, || gone(&root.join("other.txt")));
    assert!(root.join("src/m.rs").exists());
    assert_eq!(app.notices(cx), Vec::<String>::new());
}

// Breaks (bug): a folder and its rows marked together are moved or copied each on its own: the folder comes back from
// the trash without a file, a false "Cannot move ... to the trash" is told, or Paste makes the file a second time.
#[gpui_kit::test]
fn a_folder_marked_with_its_rows_is_copied_and_deleted_once(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    write(root.join("src/m.rs"), "M");
    write(root.join("src/n.rs"), "N");
    write(root.join("b.txt"), "B");
    let app = opened(cx, &root, 2);
    app.select_row("src", cx);
    app.wait_for_files("src listed", cx, |a, cx| a.lines(cx).len() == 4);
    app.click_row_with("b.txt", Modifiers { shift: true, ..Modifiers::default() }, cx);

    app.act("ctrl-c", cx);
    let tops = ["src", "b.txt"].map(|name| root.join(name).display().to_string()).join("\n");
    assert_eq!(clipboard_text(cx), Some(tops));
    app.act("delete", cx);
    app.wait_disk("in the trash", cx, || gone(&root.join("src")) && gone(&root.join("b.txt")));
    let trashed = scratch().trashed(&root.join("src")).unwrap();
    assert!(trashed.join("m.rs").exists() && trashed.join("n.rs").exists(), "the folder is whole");
    assert_eq!(scratch().trashed(&root.join("src/m.rs")), None);
    assert_eq!(app.notices(cx), Vec::<String>::new());
}

// Breaks (bug): Delete on a row of a folder that is still being moved moves the row on its own.
#[gpui_kit::test]
fn delete_leaves_a_row_of_a_folder_that_is_being_moved(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    write(root.join("src/m.rs"), "M");
    let app = opened(cx, &root, 1);
    app.select_row("src", cx);
    app.wait_for_files("src listed", cx, |a, cx| a.lines(cx).len() == 2);
    cx.update_window(app.window.into(), |_, window, cx| {
        for key in ["delete", "down", "delete"] {
            window.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
        }
    })
    .unwrap();
    app.wait_disk("in the trash", cx, || gone(&root.join("src")));
    cx.run_until_parked();
    assert_eq!(scratch().trashed(&root.join("src/m.rs")), None);
    assert!(scratch().trashed(&root.join("src")).unwrap().join("m.rs").exists());
    assert_eq!(app.notices(cx), Vec::<String>::new());
}

// Breaks (bug): after a move that failed the path stays ignored and Delete is dead for that file.
#[gpui_kit::test]
fn delete_works_again_after_a_move_to_the_trash_failed(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    write(root.join("a.txt"), "A");
    write(root.join("a.txt.stuck"), "");
    let app = opened(cx, &root, 2);
    app.select_row("a.txt", cx);
    app.act("delete", cx);
    app.wait_for_files("the failure told", cx, |a, cx| a.notices_with("Cannot move", cx) == 1);
    assert!(root.join("a.txt").exists());
    std::fs::remove_file(root.join("a.txt.stuck")).unwrap();
    // `act` presses only: the release between the two presses of a hand is sent here.
    VisualTestContext::from_window(app.window.into(), cx)
        .simulate_event(KeyUpEvent { keystroke: Keystroke::parse("delete").unwrap() });
    cx.executor().advance_clock(Duration::from_millis(100));
    app.act("delete", cx);
    app.wait_disk("in the trash", cx, || gone(&root.join("a.txt")));
}

// Breaks (bug): a move that fails after its folder was left is told to nobody, and the file is still there.
#[gpui_kit::test]
fn a_failed_move_to_the_trash_is_told_after_the_window_took_another_folder(cx: &mut TestAppContext) {
    let ((_guard, root), (_other, other)) = (dir(), dir());
    write(root.join("a.txt"), "A");
    write(root.join("a.txt.stuck"), "");
    let app = opened(cx, &root, 2);
    app.select_row("a.txt", cx);
    // Not `keys`, which would run the move before the window leaves.
    cx.update_window(app.window.into(), |_, window, cx| {
        window.dispatch_keystroke(Keystroke::parse("delete").unwrap(), cx);
    })
    .unwrap();
    cx.update(|cx| app.app.update(cx, |window, cx| window.open_checked(other.clone(), Origin::ByUser, cx)));
    app.wait_for_files("the failure told", cx, |a, cx| a.notices_with("Cannot move", cx) == 1);
}

// Breaks (bug): a file goes to the trash, or is renamed or pasted, with no row to say which.
#[gpui_kit::test]
fn the_keys_do_nothing_with_no_row_selected_and_on_a_message_row(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    std::fs::create_dir(root.join("locked")).unwrap();
    write(root.join("x.txt"), "X");
    std::fs::set_permissions(root.join("locked"), std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read_dir(root.join("locked")).is_ok() {
        eprintln!("SKIPPED: the user ignores file modes (root)");
        return;
    }
    let app = opened(cx, &root, 2);
    let nothing = |app: &Fixture, cx: &mut TestAppContext| {
        copy_lines(&[&root.join("x.txt")], cx);
        for key in ["f2", "ctrl-v", "delete", "ctrl-c"] {
            app.act(key, cx);
            assert!(!app.shows("tree-create", cx) && !app.shows("tree-paste-conflict", cx), "{key}");
        }
        assert_eq!(clipboard_text(cx), Some(root.join("x.txt").display().to_string()));
        assert!(root.join("x.txt").exists() && root.join("locked").exists());
        assert_eq!(app.notices(cx), Vec::<String>::new());
    };

    app.left_at(app.below_rows(cx), cx);
    assert!(app.tree_has_focus(cx));
    assert_eq!(app.selected(cx), None);
    nothing(&app, cx);

    app.select_row("locked", cx);
    app.wait_for_files("the message", cx, |a, cx| a.lines(cx).len() == 3);
    app.tree_row(1, cx);
    nothing(&app, cx);
    std::fs::set_permissions(root.join("locked"), std::fs::Permissions::from_mode(0o755)).unwrap();
}

// Breaks (bug): a key the name field or the menu does not take reaches the tree and acts behind it: a file goes to the
// trash while a name is typed.
#[gpui_kit::test]
fn the_keys_do_nothing_while_the_name_bar_or_the_menu_is_open(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    write(root.join("a.txt"), "A");
    write(root.join("b.txt"), "B");
    let app = opened(cx, &root, 2);
    app.select_row("a.txt", cx);

    app.use_row_menu("b.txt", "Rename...", cx);
    assert!(app.shows("tree-create", cx));
    app.act("ctrl-c", cx);
    assert_eq!(clipboard_text(cx).as_deref(), Some("b.txt"), "the field's own copy of the name");
    app.act("f2", cx);
    app.act("delete", cx);
    app.act("enter", cx);
    assert!(root.join("a.txt").exists() && root.join("b.txt").exists(), "Delete edited the text only");

    app.select_row("a.txt", cx);
    app.right_click_row("b.txt", cx);
    copy_lines(&[Path::new("/kept")], cx);
    for key in ["f2", "delete", "ctrl-c", "ctrl-v"] {
        app.act(key, cx);
    }
    assert!(app.shows("folder-menu", cx), "the menu stays");
    assert!(!app.shows("tree-create", cx));
    assert_eq!(clipboard_text(cx).as_deref(), Some("/kept"));
    assert!(root.join("a.txt").exists() && root.join("b.txt").exists());
}

// Breaks (bug): a key of the tree acts while the focus is in the editor or a terminal, or takes Delete from them.
#[gpui_kit::test]
fn the_keys_do_nothing_outside_the_tree(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    write(root.join("a.txt"), "one");
    scratch();
    let app = open_list(cx, WITH_TERMINAL, Some(&root));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx) == ["a.txt"]);
    // The double click selects the row in the tree and moves the focus to the text.
    app.double_click_file("a.txt", cx);
    app.wait_for_editor_text("one", cx);
    app.act("f2", cx);
    app.act("delete", cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("ne"));
    assert!(!app.shows("tree-create", cx));

    app.click("new-terminal", cx);
    app.wait_for_shells(cx);
    app.act("f2", cx);
    app.act("delete", cx);
    assert!(!app.shows("tree-create", cx));
    assert!(root.join("a.txt").exists());
}

// Breaks (bug): a default of Go to the file tree never matches, or the key stays with the place that has the focus.
#[gpui_kit::test]
fn each_system_goes_to_the_file_tree_from_the_editor_a_text_field_and_a_terminal(cx: &mut TestAppContext) {
    for (system, go) in
        [(System::Linux, "ctrl-shift-e"), (System::Windows, "ctrl-shift-e"), (System::Macos, "cmd-shift-e")]
    {
        let (_guard, root) = dir();
        write(root.join("a.txt"), "one");
        scratch();
        let _home = init_on_once(cx, WITH_TERMINAL, system);
        let app = window_only(cx, Some(&root));
        app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx) == ["a.txt"]);
        let went = |from: &str, cx: &mut TestAppContext| {
            assert!(!app.tree_has_focus(cx), "{system:?} {from}");
            app.act(go, cx);
            assert!(app.tree_has_focus(cx), "{system:?} {from}");
            assert_eq!(app.selected(cx).as_deref(), Some("a.txt"), "{system:?} {from}");
        };

        app.double_click_file("a.txt", cx);
        app.wait_for_editor_text("one", cx);
        went("the editor", cx);
        app.double_click_file("a.txt", cx);
        app.act(if system == System::Macos { "cmd-f" } else { "ctrl-f" }, cx);
        went("the find field", cx);
        app.click("new-terminal", cx);
        app.wait_for_shells(cx);
        went("a terminal", cx);
    }
}

// Breaks (bug): the key panics or acts where the window has no tree.
#[gpui_kit::test]
fn go_to_the_file_tree_does_nothing_without_a_folder_or_with_the_file_tree_off(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    for (choices, folder) in [(Choices::all_on(), None), (Choices::off(&["file-tree"]), Some(root.as_path()))] {
        let _home = init_on_once_with(cx, WITH_TERMINAL, &choices, System::Linux);
        let app = window_only(cx, folder);
        let focused =
            |cx: &mut TestAppContext| cx.update_window(app.window.into(), |_, window, cx| window.focused(cx)).unwrap();
        let before = focused(cx);
        app.act("ctrl-shift-e", cx);
        assert!(focused(cx) == before, "the focus stays");
    }
}

fn rows_and_tree_keys(choices: &Choices) -> (Vec<(&'static str, Vec<&'static str>)>, Vec<String>) {
    let facts = Arc::new(crate::frame::test_facts(&[]));
    let launch = Launch::prepare(WITH_TERMINAL, choices, facts).expect("the parts pass");
    let keys = shortcut_keys(&launch, System::Linux).into_iter().filter(|(place, _)| *place == "tree");
    (shortcut_sections(&launch), keys.map(|(_, key)| key).collect())
}

// Breaks (bug): a key of the list is missing from the page or shown wrong, or rows of a part that is off stay.
#[test]
fn the_file_tree_gives_its_rows_and_none_of_them_while_it_is_off() {
    let (sections, keys) = rows_and_tree_keys(&Choices::all_on());
    let of = |id: &str| sections.iter().find(|(section, _)| *section == id).map(|(_, rows)| rows.as_slice());
    assert_eq!(
        of("file-tree"),
        Some(
            &[
                "tree-rename",
                "tree-delete",
                "tree-copy",
                "tree-paste",
                "tree-open",
                "tree-preview",
                "tree-toggle",
                "tree-expand",
                "tree-collapse",
                "tree-up-down",
                "tree-page",
                "tree-ends",
                "tree-menu",
            ][..]
        )
    );
    assert!(of("general").is_some_and(|rows| rows.contains(&"focus-tree")));
    assert_eq!(
        keys,
        [
            "f2",
            "delete",
            "ctrl-c",
            "ctrl-v",
            "enter",
            "space",
            "enter",
            "space",
            "right",
            "left",
            "up",
            "down",
            "pageup",
            "pagedown",
            "home",
            "end",
            "shift-f10",
        ]
    );

    let (sections, keys) = rows_and_tree_keys(&Choices::off(&["file-tree"]));
    assert!(sections.iter().all(|(id, rows)| *id != "file-tree" && !rows.contains(&"focus-tree")));
    assert_eq!(keys, Vec::<String>::new());
}
