//! The tree's file operations: Copy and Paste with
//! the taken-name question, New File / New Folder, Rename (an open Editor tab follows), Delete to the trash, Ctrl / Shift
//! rows, pasting what a file manager or a screenshot tool puts on the clipboard. The tree and the Editor are the real
//! ones; the trash is the stand-in `gio` of `scratch_env` (the real one would take the test's files to the user's trash).

use std::path::Path;

use contract::Opening;
use gpui_kit::{ClipboardItem, Image, ImageFormat, Keystroke};

use super::super::editor::TREE_AND_EDITOR;
use super::folder_menu::OWN;
use super::*;
use crate::scratch_env::scratch;

// --- the fixture ---

/// The window over `folder` with `rows` rows listed; the stand-in trash is installed first.
pub(super) fn opened(cx: &mut TestAppContext, folder: &Path, rows: usize) -> Fixture {
    scratch();
    let app = open_list(cx, TREE_AND_EDITOR, Some(folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == rows);
    // A window that is not the active one gets no modifier changes: Ctrl / Shift clicks would be plain clicks.
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.frame(cx);
    app
}

pub(super) fn write(path: impl AsRef<Path>, text: &str) {
    let path = path.as_ref();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

pub(super) fn clipboard_text(cx: &mut TestAppContext) -> Option<String> {
    cx.read_from_clipboard().and_then(|item| item.text())
}

pub(super) fn copy_lines(paths: &[&Path], cx: &mut TestAppContext) {
    let text: Vec<String> = paths.iter().map(|path| path.display().to_string()).collect();
    cx.write_to_clipboard(ClipboardItem::new_string(text.join("\n")));
}

fn own_index(label: &str) -> usize {
    // One of the two is there, in one place.
    let label = if label == "Always Show" { "Hide" } else { label };
    OWN.iter().position(|own| *own == label).unwrap_or_else(|| panic!("no own row {label}"))
}

impl Fixture {
    /// Opens the menu of the named row and uses the tree's own row `label` with the keyboard: a click on a menu row also
    /// reaches the tree row under it (see `choosing_a_menu_row_does_not_click_the_row_beneath_it`), which would
    /// clear the marks and select that row before the act runs.
    pub(crate) fn use_row_menu(&self, name: &str, label: &str, cx: &mut TestAppContext) {
        self.right_click_row(name, cx);
        for _ in 0..=own_index(label) {
            self.tap("down", cx);
        }
        self.tap("enter", cx);
        cx.run_until_parked();
        self.frame(cx);
    }

    /// A point in the empty area below the rows: a secondary click there is the open folder's own menu.
    pub(super) fn below_rows(&self, cx: &mut TestAppContext) -> (f32, f32) {
        self.frame(cx);
        let tree = self.bounds_of("tree", cx);
        let last = self.bounds_of(("row", self.lines(cx).len() - 1), cx);
        (f32::from(tree.left()) + 100., f32::from(last.bottom()) + 30.)
    }

    /// Opens the open folder's menu (below the rows) and uses the tree's own row `label`.
    pub(super) fn use_root_menu(&self, label: &str, cx: &mut TestAppContext) {
        let at = self.below_rows(cx);
        self.right_at(at, cx);
        self.click_own_row(at, own_index(label), cx);
        cx.run_until_parked();
        self.frame(cx);
    }

    /// Types `text` into the focused bar, a key at a time.
    pub(super) fn type_into_bar(&self, text: &str, cx: &mut TestAppContext) {
        for c in text.chars() {
            let key = Keystroke {
                modifiers: Modifiers::default(),
                key: c.to_string(),
                key_char: Some(c.to_string()),
            };
            cx.update_window(self.window.into(), |_, window, cx| window.dispatch_keystroke(key, cx)).unwrap();
        }
        cx.run_until_parked();
        self.frame(cx);
    }

    /// Types `name` into the open name bar and presses Enter.
    pub(crate) fn name_bar(&self, name: &str, cx: &mut TestAppContext) {
        assert!(self.shows("tree-create", cx), "the name bar is open");
        self.type_into_bar(name, cx);
        self.press_key("enter", cx);
        cx.run_until_parked();
        self.frame(cx);
    }

    /// Presses Enter in the name bar with the name it already holds.
    pub(super) fn accept_name_bar(&self, cx: &mut TestAppContext) {
        assert!(self.shows("tree-create", cx), "the name bar is open");
        self.press_key("enter", cx);
        cx.run_until_parked();
        self.frame(cx);
    }

    pub(super) fn click_row_with(&self, name: &str, modifiers: Modifiers, cx: &mut TestAppContext) {
        self.frame(cx);
        let index = self.menu_row_of(name, cx);
        cx.update_window(self.window.into(), |_, window, cx| window.click_with_modifiers(("row", index), modifiers, cx))
            .unwrap();
        cx.run_until_parked();
        self.frame(cx);
    }

    /// Waits for the background copies and the tree's reaction.
    pub(super) fn wait_disk(&self, what: &str, cx: &mut TestAppContext, mut done: impl FnMut() -> bool) {
        self.wait_for_files(what, cx, |_, _| done());
    }
}

fn names_in(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> =
        std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

// --- Copy and Paste ---

// Breaks (bug): Paste moves instead of copying (the source goes), copies a folder without its content, pastes into the
// wrong folder (the open folder, the row's parent), or Copy puts something else than the full path on the clipboard.
#[gpui_kit::test]
fn copy_puts_the_full_path_on_the_clipboard_and_paste_copies_a_file_and_a_folder_with_its_content(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    write(root.join("a.txt"), "A");
    write(root.join("docs/n.txt"), "N");
    std::fs::create_dir(root.join("dest")).unwrap();
    let app = opened(cx, &root, 3);
    app.use_row_menu("a.txt", "Copy", cx);
    assert_eq!(clipboard_text(cx), Some(root.join("a.txt").display().to_string()));
    app.use_row_menu("dest", "Paste", cx);
    app.wait_disk("the file copied", cx, || root.join("dest/a.txt").exists());
    assert_eq!(std::fs::read_to_string(root.join("dest/a.txt")).unwrap(), "A");
    assert!(root.join("a.txt").exists(), "a copy leaves the source");
    app.use_row_menu("docs", "Copy", cx);
    app.use_row_menu("dest", "Paste", cx);
    app.wait_disk("the folder copied", cx, || root.join("dest/docs/n.txt").exists());
    assert_eq!(std::fs::read_to_string(root.join("dest/docs/n.txt")).unwrap(), "N");
    assert!(root.join("docs/n.txt").exists());
}

// Breaks (bug): a paste on a file row goes nowhere, or into the file's own path; it belongs in the file's folder.
#[gpui_kit::test]
fn paste_on_a_file_row_goes_into_the_folder_that_holds_it(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    write(root.join("src/m.rs"), "M");
    write(root.join("other.txt"), "O");
    let app = opened(cx, &root, 2);
    app.tree_row(app.menu_row_of("src", cx), cx);
    app.wait_for_files("src listed", cx, |a, cx| a.lines(cx).contains(&"m.rs".to_string()));
    copy_lines(&[&root.join("other.txt")], cx);
    app.use_row_menu("m.rs", "Paste", cx);
    app.wait_disk("pasted next to m.rs", cx, || root.join("src/other.txt").exists());
    assert_eq!(std::fs::read_to_string(root.join("src/other.txt")).unwrap(), "O");
}

// Breaks (bug): a taken name is overwritten without a question (data loss), or the question is not offered; Keep Both
// proposes a name that is taken too (it must go on to the first free `name(n)`), or does not copy.
#[gpui_kit::test]
fn a_taken_name_asks_and_keep_both_offers_the_next_free_name_in_a_bar(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    write(root.join("a.txt"), "NEW");
    write(root.join("sub/a.txt"), "old");
    write(root.join("sub/a(1).txt"), "old1");
    let app = opened(cx, &root, 2);
    copy_lines(&[&root.join("a.txt")], cx);
    app.use_row_menu("sub", "Paste", cx);
    assert!(app.shows("tree-paste-conflict", cx), "the question is asked");
    assert_eq!(std::fs::read_to_string(root.join("sub/a.txt")).unwrap(), "old", "nothing is overwritten while it is open");
    assert!(!app.shows("paste-replace-all", cx), "one item: no All buttons");
    app.click("paste-both", cx);
    assert!(!app.shows("tree-paste-conflict", cx));
    app.accept_name_bar(cx);
    app.wait_disk("the copy named a(2).txt", cx, || root.join("sub/a(2).txt").exists());
    assert_eq!(std::fs::read_to_string(root.join("sub/a(2).txt")).unwrap(), "NEW");
    assert_eq!(names_in(&root.join("sub")), ["a(1).txt", "a(2).txt", "a.txt"]);
    assert_eq!(std::fs::read_to_string(root.join("sub/a.txt")).unwrap(), "old");
}

// Breaks (bug): the next free name splits at the wrong dot: a name with no extension gets none, a dotfile becomes
// `(1).env`, a folder is not numbered. Several taken names are kept one by one without a bar.
#[gpui_kit::test]
fn keep_both_numbers_a_name_without_an_extension_a_dotfile_and_a_folder(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    for place in ["from", "to"] {
        write(root.join(place).join("Makefile"), place);
        write(root.join(place).join(".env"), place);
        write(root.join(place).join("docs/inner.txt"), place);
    }
    let app = opened(cx, &root, 2);
    copy_lines(&[&root.join("from/Makefile"), &root.join("from/.env"), &root.join("from/docs")], cx);
    app.use_row_menu("to", "Paste", cx);
    for _ in 0..3 {
        assert!(app.shows("tree-paste-conflict", cx));
        app.click("paste-both", cx);
    }
    app.wait_disk("three copies", cx, || {
        root.join("to/docs(1)/inner.txt").exists() && root.join("to/.env(1)").exists() && root.join("to/Makefile(1)").exists()
    });
    assert_eq!(names_in(&root.join("to")), [".env", ".env(1)", "Makefile", "Makefile(1)", "docs", "docs(1)"]);
    assert_eq!(std::fs::read_to_string(root.join("to/Makefile(1)")).unwrap(), "from");
    assert_eq!(std::fs::read_to_string(root.join("to/Makefile")).unwrap(), "to");
}

// Breaks (bug): Replace overwrites without moving the old one to the trash first (it cannot be got back), does not
// copy the new one, or leaves the question open.
#[gpui_kit::test]
fn replace_moves_the_old_item_to_the_trash_and_puts_the_copy_in_its_place(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    write(root.join("a.txt"), "NEW");
    write(root.join("sub/a.txt"), "OLD");
    let app = opened(cx, &root, 2);
    copy_lines(&[&root.join("a.txt")], cx);
    app.use_row_menu("sub", "Paste", cx);
    app.click("paste-replace", cx);
    app.wait_disk("the new text in place", cx, || std::fs::read_to_string(root.join("sub/a.txt")).is_ok_and(|t| t == "NEW"));
    assert!(!app.shows("tree-paste-conflict", cx));
    let kept = scratch().trashed(&root.join("sub/a.txt")).expect("the old file went to the trash");
    assert_eq!(std::fs::read_to_string(kept).unwrap(), "OLD");
}

// Breaks (bug): Skip copies anyway or replaces; a free name among taken ones waits for the questions (it is copied at
// once); after Skip the next taken name is not asked; the All buttons show for the last question.
#[gpui_kit::test]
fn skip_leaves_the_taken_name_alone_and_the_next_one_is_asked_without_all_buttons(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    for name in ["a.txt", "b.txt", "c.txt"] {
        write(root.join(name), "new");
    }
    write(root.join("sub/a.txt"), "old");
    write(root.join("sub/b.txt"), "old");
    let app = opened(cx, &root, 4);
    copy_lines(&[&root.join("a.txt"), &root.join("b.txt"), &root.join("c.txt")], cx);
    app.use_row_menu("sub", "Paste", cx);
    app.wait_disk("the free name copied at once", cx, || root.join("sub/c.txt").exists());
    assert!(app.shows("paste-replace-all", cx) && app.shows("paste-skip-all", cx), "two questions wait");
    app.click("paste-skip", cx);
    assert!(app.shows("tree-paste-conflict", cx), "the second taken name is asked");
    assert!(!app.shows("paste-skip-all", cx), "the last question has no All buttons");
    app.click("paste-skip", cx);
    assert!(!app.shows("tree-paste-conflict", cx));
    cx.run_until_parked();
    assert_eq!(names_in(&root.join("sub")), ["a.txt", "b.txt", "c.txt"], "Skip made no copy");
    assert_eq!(std::fs::read_to_string(root.join("sub/a.txt")).unwrap(), "old");
    assert_eq!(std::fs::read_to_string(root.join("sub/b.txt")).unwrap(), "old");
}

// Breaks (bug): Replace All answers only the first question, or Skip All only the first (the rest asked again or lost).
#[gpui_kit::test]
fn replace_all_replaces_every_taken_name_and_skip_all_leaves_every_one(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    for name in ["a.txt", "b.txt"] {
        write(root.join(name), "new");
        write(root.join("one").join(name), "old");
        write(root.join("two").join(name), "old");
    }
    let app = opened(cx, &root, 4);
    copy_lines(&[&root.join("a.txt"), &root.join("b.txt")], cx);
    app.use_row_menu("two", "Paste", cx);
    app.click("paste-skip-all", cx);
    assert!(!app.shows("tree-paste-conflict", cx), "Skip All ends the questions");
    cx.run_until_parked();
    assert_eq!(std::fs::read_to_string(root.join("two/b.txt")).unwrap(), "old");
    app.use_row_menu("one", "Paste", cx);
    app.click("paste-replace-all", cx);
    app.wait_disk("both replaced", cx, || {
        ["a.txt", "b.txt"].iter().all(|n| std::fs::read_to_string(root.join("one").join(n)).is_ok_and(|t| t == "new"))
    });
    assert!(!app.shows("tree-paste-conflict", cx));
    for name in ["a.txt", "b.txt"] {
        assert!(scratch().trashed(&root.join("one").join(name)).is_some(), "{name}: the old one is in the trash");
    }
}

// Breaks (bug): a path from a file manager's text is not understood: a `file://` address is not stripped of its
// scheme and host, `%20` and a UTF-8 escape are not decoded, the `copy` / `cut` word line is taken for a path, a path
// that does not exist is tried.
#[gpui_kit::test]
fn paste_understands_file_addresses_and_ignores_the_other_lines(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    write(root.join("a b.txt"), "space");
    write(root.join("cé.txt"), "accent");
    write(root.join("plain.txt"), "plain");
    // A `%` that starts no escape is a `%`: before a letter that is not ASCII, and before `+F`, which is no hex pair.
    write(root.join("100%-été.txt"), "report");
    write(root.join("t%+Fz.txt"), "plus");
    std::fs::create_dir(root.join("dest")).unwrap();
    let app = opened(cx, &root, 6);
    let text = format!(
        "copy\nfile://{r}/a%20b.txt\nfile://localhost{r}/c%C3%A9.txt\n{r}/plain.txt\nfile://{r}/100%-été.txt\nfile://{r}/t%+Fz.txt\n{r}/missing.txt\nnot a path\n",
        r = root.display()
    );
    cx.write_to_clipboard(ClipboardItem::new_string(text));
    app.use_row_menu("dest", "Paste", cx);
    app.wait_disk("five copies", cx, || names_in(&root.join("dest")).len() == 5);
    assert_eq!(names_in(&root.join("dest")), ["100%-été.txt", "a b.txt", "cé.txt", "plain.txt", "t%+Fz.txt"]);
    for (name, text) in [("cé.txt", "accent"), ("100%-été.txt", "report"), ("t%+Fz.txt", "plus")] {
        assert_eq!(std::fs::read_to_string(root.join("dest").join(name)).unwrap(), text, "{name}");
    }
}

// Breaks (bug): an image on the clipboard is not offered as a file named `<uuid>.<type>` or its type is taken from the
// wrong bytes (every known signature has its extension); a type it cannot tell is written as a file anyway; the
// bytes written differ from the clipboard's.
#[gpui_kit::test]
fn an_image_is_pasted_as_a_uuid_named_file_of_the_type_its_bytes_show(cx: &mut TestAppContext) {
    let cases: [(&str, &[u8]); 8] = [
        ("png", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"),
        ("jpg", &[0xff, 0xd8, 0xff, 0xe0, 0, 0x10]),
        ("gif", b"GIF89a\x01\0\x01\0"),
        ("webp", b"RIFF\x24\0\0\0WEBPVP8 "),
        ("bmp", b"BM\x36\0\0\0\0\0"),
        ("pdf", b"%PDF-1.7\n"),
        ("svg", b"<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>"),
        ("tiff", b"II*\0\x08\0\0\0"),
    ];
    let (_guard, root) = dir();
    std::fs::create_dir(root.join("dest")).unwrap();
    let app = opened(cx, &root, 1);
    for (ext, bytes) in cases {
        cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, bytes.to_vec())));
        app.use_row_menu("dest", "Paste", cx);
        app.accept_name_bar(cx);
        app.wait_disk("the image written", cx, || names_in(&root.join("dest")).iter().any(|n| n.ends_with(&format!(".{ext}"))));
        let name = names_in(&root.join("dest")).into_iter().find(|n| n.ends_with(&format!(".{ext}"))).unwrap();
        let stem = name.strip_suffix(&format!(".{ext}")).unwrap();
        let groups: Vec<usize> = stem.split('-').map(str::len).collect();
        assert_eq!(groups, [8, 4, 4, 4, 12], "{ext}: a UUID: {name}");
        assert!(stem.chars().all(|c| c == '-' || c.is_ascii_hexdigit()));
        assert_eq!(&stem[14..15], "4", "{ext}: a version 4 UUID");
        assert_eq!(std::fs::read(root.join("dest").join(&name)).unwrap(), bytes, "{ext}: the clipboard's bytes");
    }
    cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, b"just some text".to_vec())));
    let before = names_in(&root.join("dest"));
    app.use_row_menu("dest", "Paste", cx);
    assert!(!app.shows("tree-create", cx), "no name is offered for bytes of an unknown type");
    assert!(app.notices(cx).iter().any(|n| n.contains("Cannot paste")), "{:?}", app.notices(cx));
    assert_eq!(names_in(&root.join("dest")), before);
}

// --- New File / New Folder ---

// Breaks (bug): `a/b/c.txt` makes only the file or fails on the missing folders; New Folder makes one level; a row's
// menu creates inside the file; a name the tree would write outside the folder (`..`) is taken; the new file does not
// open in the Editor.
#[gpui_kit::test]
fn new_file_and_new_folder_make_the_hierarchy_in_the_right_folder_and_never_outside(cx: &mut TestAppContext) {
    let (_guard, outer) = dir();
    let root = outer.join("proj");
    write(root.join("docs/keep.txt"), "k");
    write(root.join("a.txt"), "A");
    let app = opened(cx, &root, 2);
    app.use_root_menu("New File...", cx);
    app.name_bar("x/y/z.txt", cx);
    app.wait_disk("the file made", cx, || root.join("x/y/z.txt").is_file());
    app.wait_until("the new file open in a tab", cx, |app, cx| app.tabs(cx) == ["z.txt"]);
    app.use_row_menu("docs", "New Folder...", cx);
    app.name_bar("p/q", cx);
    app.wait_disk("the folders made", cx, || root.join("docs/p/q").is_dir());
    app.use_row_menu("a.txt", "New File...", cx);
    app.name_bar("sibling.txt", cx);
    app.wait_disk("beside the file", cx, || root.join("sibling.txt").is_file());
    app.use_root_menu("New File...", cx);
    app.name_bar("../outside.txt", cx);
    cx.run_until_parked();
    assert!(!outer.join("outside.txt").exists(), "a name with .. is refused");
    assert!(!outer.join("proj/../outside.txt").exists());
}

// Breaks (bug): New File on a name that is taken truncates the file (its text is lost) or says nothing.
#[gpui_kit::test]
fn new_file_with_a_taken_name_keeps_the_file_and_says_why(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    write(root.join("a.txt"), "precious");
    let app = opened(cx, &root, 1);
    app.use_root_menu("New File...", cx);
    app.name_bar("a.txt", cx);
    app.wait_until("the notice", cx, |app, cx| !app.notices(cx).is_empty());
    assert!(app.notices(cx)[0].starts_with("Cannot create the file"), "{:?}", app.notices(cx));
    assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "precious");
}

// --- Rename ---

// Breaks (bug): the rename does not happen, or an open Editor tab keeps the old path (its label, and a later save that
// writes the old name again); a folder rename leaves the tabs of files inside it on the old path.
#[gpui_kit::test]
fn rename_moves_the_file_and_an_open_editor_tab_follows_it_and_saves_to_the_new_path(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    write(root.join("a.txt"), "hello\n");
    write(root.join("sub/m.txt"), "inner\n");
    let app = opened(cx, &root, 2);
    app.open_file(root.join("a.txt").to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("hello\n", cx);
    app.use_row_menu("a.txt", "Rename...", cx);
    app.name_bar("z.txt", cx);
    app.wait_disk("renamed on the disk", cx, || root.join("z.txt").exists() && !root.join("a.txt").exists());
    app.wait_until("the tab to follow", cx, |app, cx| app.tabs(cx) == ["z.txt"]);
    app.select_tab("z.txt", cx);
    app.type_key("x", Some("x"), cx);
    app.wait_for_editor_text("xhello\n", cx);
    app.type_key("ctrl-s", None, cx);
    app.wait_until("the save", cx, |_, _| std::fs::read_to_string(root.join("z.txt")).is_ok_and(|t| t == "xhello\n"));
    assert!(!root.join("a.txt").exists(), "the save did not bring the old name back");
    // A folder: the open file inside it follows too.
    app.open_file(root.join("sub/m.txt").to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("inner\n", cx);
    app.use_row_menu("sub", "Rename...", cx);
    app.name_bar("lib", cx);
    app.wait_disk("folder renamed", cx, || root.join("lib/m.txt").exists());
    app.select_tab("m.txt", cx);
    app.type_key("y", Some("y"), cx);
    app.type_key("ctrl-s", None, cx);
    app.wait_until("the save in the new folder", cx, |_, _| {
        std::fs::read_to_string(root.join("lib/m.txt")).is_ok_and(|t| t == "yinner\n")
    });
    assert!(!root.join("sub").exists(), "the save did not bring the old folder back");
}

// Breaks (bug): a rename onto a name that is taken replaces the other file (silent data loss).
#[gpui_kit::test]
fn rename_onto_a_taken_name_changes_nothing_and_says_why(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    write(root.join("a.txt"), "A");
    write(root.join("b.txt"), "B");
    let app = opened(cx, &root, 2);
    app.use_row_menu("a.txt", "Rename...", cx);
    app.name_bar("b.txt", cx);
    app.wait_until("the notice", cx, |app, cx| !app.notices(cx).is_empty());
    assert!(app.notices(cx)[0].starts_with("Cannot rename"), "{:?}", app.notices(cx));
    assert_eq!(std::fs::read_to_string(root.join("b.txt")).unwrap(), "B");
    assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "A");
}

// Breaks (bug): Rename, Copy or Delete work on the open folder itself (the root row has none).
#[gpui_kit::test]
fn the_open_folders_own_menu_cannot_rename_copy_or_delete_it(cx: &mut TestAppContext) {
    let (_guard, outer) = dir();
    let root = outer.join("proj");
    write(root.join("a.txt"), "A");
    let app = opened(cx, &root, 1);
    let at = app.below_rows(cx);
    app.right_at(at, cx);
    let rows = app.menu_levels(cx).remove(0);
    for label in ["Copy", "Rename...", "Delete"] {
        let row = rows.iter().find(|row| row.label == label).unwrap();
        assert!(!row.enabled && row.reason.is_some(), "{label} is off for the open folder");
    }
    for label in ["Paste", "New File...", "New Folder...", "Copy Path"] {
        assert!(rows.iter().find(|row| row.label == label).unwrap().enabled, "{label} is on");
    }
    app.click_own_row(at, own_index("Delete"), cx);
    cx.run_until_parked();
    assert!(root.join("a.txt").exists() && root.exists());
    assert!(scratch().trashed(&root).is_none());
}

// --- Delete ---

// Breaks (bug): Delete removes for good instead of using the trash, or does not remove; it takes the marked rows only
// when the pressed row is one of them (the others stay).
#[gpui_kit::test]
fn delete_moves_the_row_to_the_trash_and_every_marked_row_when_one_of_them_is_pressed(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    for name in ["a.txt", "b.txt", "c.txt", "d.txt"] {
        write(root.join(name), &name.to_uppercase());
    }
    let app = opened(cx, &root, 4);
    app.use_row_menu("a.txt", "Delete", cx);
    app.wait_disk("a.txt gone", cx, || !root.join("a.txt").exists());
    let kept = scratch().trashed(&root.join("a.txt")).expect("in the trash, not deleted");
    assert_eq!(std::fs::read_to_string(kept).unwrap(), "A.TXT");
    app.wait_for_files("the row to go", cx, |a, cx| a.tree_names(cx).len() == 3);
    app.click_row_with("b.txt", Modifiers::control(), cx);
    app.click_row_with("c.txt", Modifiers::control(), cx);
    app.use_row_menu("c.txt", "Delete", cx);
    app.wait_disk("b and c gone", cx, || !root.join("b.txt").exists() && !root.join("c.txt").exists());
    assert!(scratch().trashed(&root.join("b.txt")).is_some() && scratch().trashed(&root.join("c.txt")).is_some());
    assert!(root.join("d.txt").exists(), "an unmarked row stays");
}

// --- Ctrl / Shift rows ---

// Breaks (bug): Ctrl-click does not add a row (or removes the earlier ones), Shift-click takes no range or the wrong
// one, a plain click keeps the marks, Copy on a row that is not marked takes the marks along; the order of the paths
// is not the rows' order of marking.
#[gpui_kit::test]
fn ctrl_and_shift_clicks_mark_rows_and_copy_takes_exactly_the_marked_rows(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    for name in ["a.txt", "b.txt", "c.txt", "d.txt", "e.txt"] {
        write(root.join(name), "");
    }
    let path = |n: &str| root.join(n).display().to_string();
    let app = opened(cx, &root, 5);
    app.click_row_with("a.txt", Modifiers::control(), cx);
    app.click_row_with("c.txt", Modifiers::control(), cx);
    app.use_row_menu("c.txt", "Copy", cx);
    assert_eq!(clipboard_text(cx), Some(format!("{}\n{}", path("a.txt"), path("c.txt"))), "two rows marked with Ctrl");
    app.click_row_with("a.txt", Modifiers::control(), cx);
    app.use_row_menu("c.txt", "Copy", cx);
    assert_eq!(clipboard_text(cx), Some(path("c.txt")), "Ctrl on a marked row unmarks it: one row left");
    app.click_row_with("b.txt", Modifiers::default(), cx);
    app.click_row_with("d.txt", Modifiers::shift(), cx);
    app.use_row_menu("c.txt", "Copy", cx);
    assert_eq!(
        clipboard_text(cx),
        Some(format!("{}\n{}\n{}", path("b.txt"), path("c.txt"), path("d.txt"))),
        "Shift takes the rows from the anchor to the clicked one"
    );
    app.use_row_menu("e.txt", "Copy", cx);
    assert_eq!(clipboard_text(cx), Some(path("e.txt")), "a row that is not marked is copied alone");
    app.click_row_with("a.txt", Modifiers::default(), cx);
    app.use_row_menu("c.txt", "Copy", cx);
    assert_eq!(clipboard_text(cx), Some(path("c.txt")), "a plain click clears the marks");
}

// --- Copy Name / Path / Relative Path ---

// Breaks (bug): the three copy rows put the wrong text (the name for the path, the absolute path for the relative one).
#[gpui_kit::test]
fn copy_name_path_and_relative_path_put_the_right_text_on_the_clipboard(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    write(root.join("src/m.rs"), "");
    let app = opened(cx, &root, 1);
    app.tree_row(app.menu_row_of("src", cx), cx);
    app.wait_for_files("src listed", cx, |a, cx| a.lines(cx).contains(&"m.rs".to_string()));
    app.use_row_menu("m.rs", "Copy Name", cx);
    assert_eq!(clipboard_text(cx).as_deref(), Some("m.rs"));
    app.use_row_menu("m.rs", "Copy Path", cx);
    assert_eq!(clipboard_text(cx), Some(root.join("src/m.rs").display().to_string()));
    app.use_row_menu("m.rs", "Copy Relative Path", cx);
    assert_eq!(clipboard_text(cx).as_deref(), Some("src/m.rs"));
}

// --- Markdown ---

// Breaks (bug): a Markdown file has no Preview / Source switch, the switch does not change what is shown, or another
// kind of file gets the switch.
#[gpui_kit::test]
fn a_markdown_file_switches_between_its_source_and_a_preview_and_a_text_file_has_no_switch(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    write(root.join("README.md"), "# Title\n\nsome *text*\n");
    write(root.join("a.txt"), "plain\n");
    let app = opened(cx, &root, 2);
    app.open_file(root.join("a.txt").to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("plain\n", cx);
    assert!(!app.shows("markdown-toggle", cx), "a text file has no switch");
    app.open_file(root.join("README.md").to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("# Title\n\nsome *text*\n", cx);
    assert!(app.shows("markdown-toggle", cx));
    assert!(!app.shows("markdown-preview", cx), "the source comes first");
    app.click("markdown-toggle", cx);
    app.frame(cx);
    assert!(app.shows("markdown-preview", cx), "the switch shows the rendered text");
    app.click("markdown-toggle", cx);
    app.frame(cx);
    assert!(!app.shows("markdown-preview", cx), "and back to the source");
    assert_eq!(app.editor_text(cx).as_deref(), Some("# Title\n\nsome *text*\n"), "the text is untouched");
}

// --- the renames the open views follow (contract::renames::moved) ---

// Breaks (bug): a path beside the renamed one, with the same start (`/p/ab` for `/p/a`), is moved too (a string prefix
// instead of a path prefix); a path inside a renamed folder is not moved; the renamed path itself is not.
#[test]
fn moved_follows_a_rename_by_path_parts_not_by_text() {
    let (from, to) = (Path::new("/p/a"), Path::new("/p/z"));
    assert_eq!(contract::renames::moved(Path::new("/p/a"), from, to), Some("/p/z".into()));
    assert_eq!(contract::renames::moved(Path::new("/p/a/b/c.rs"), from, to), Some("/p/z/b/c.rs".into()));
    assert_eq!(contract::renames::moved(Path::new("/p/ab"), from, to), None);
    assert_eq!(contract::renames::moved(Path::new("/q/a"), from, to), None);
}
