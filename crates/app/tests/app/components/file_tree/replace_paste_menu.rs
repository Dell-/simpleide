//! The tree's Replace, paste and menu rows.

use super::file_ops::{clipboard_text, copy_lines, opened, write};
use super::folder_menu::{OWN, own_row_point};
use super::*;
use crate::scratch_env::scratch;

fn text(path: impl AsRef<Path>) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

// Breaks (bug): Replace moves the old item to the trash before it knows the copy can succeed. Copy the folder
// `docs`, paste inside `docs` (which holds a `docs` of its own), answer Replace: `docs/docs` goes to the trash, then the
// copy is refused (a folder cannot be pasted into itself) and the user's folder is gone from the project.
#[gpui_kit::test]
fn replace_with_a_folder_that_holds_the_one_it_replaces_loses_nothing(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    write(root.join("docs/x.txt"), "x");
    write(root.join("docs/docs/m.txt"), "mine");
    let app = opened(cx, &root, 1);
    copy_lines(&[&root.join("docs")], cx);
    app.use_row_menu("docs", "Paste", cx);
    assert!(app.shows("tree-paste-conflict", cx), "`docs` is taken inside `docs`: asked");
    app.click("paste-replace", cx);
    // A wrong Replace trashes at once, in the background; give it the time it needs, then look.
    for _ in 0..40 {
        cx.run_until_parked();
        if scratch().trashed(&root.join("docs/docs")).is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    cx.run_until_parked();
    assert_eq!(text(root.join("docs/docs/m.txt")), "mine", "the user's folder is still where it was");
    assert!(scratch().trashed(&root.join("docs/docs")).is_none(), "nothing was put in the trash for a copy that cannot be made");
}

// Breaks (bug): two pasted items with the same name are both found free on the UI thread, then both copied
// to the same target at the same time: one silently replaces the other (or the bytes mix) and nothing is asked. The
// second `mod.rs` must be asked about, like any taken name.
#[gpui_kit::test]
fn two_pasted_items_with_one_name_ask_about_the_second_and_skip_keeps_the_first(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    write(root.join("a/mod.rs"), "from a");
    write(root.join("b/mod.rs"), "from b");
    std::fs::create_dir(root.join("c")).unwrap();
    let app = opened(cx, &root, 3);
    copy_lines(&[&root.join("a/mod.rs"), &root.join("b/mod.rs")], cx);
    app.use_row_menu("c", "Paste", cx);
    assert!(app.shows("tree-paste-conflict", cx), "the second `mod.rs` is a taken name: asked");
    app.click("paste-skip", cx);
    app.wait_disk("the first copied", cx, || root.join("c/mod.rs").exists());
    cx.run_until_parked();
    assert_eq!(text(root.join("c/mod.rs")), "from a", "the first one is in place; Skip left the second out");
}

// Breaks (bug, Keep Both): the free name for the second same-name item is chosen before the first copy
// exists, so both get the same name and one copy overwrites the other. After Keep Both both texts must be on the disk,
// under two different names.
#[gpui_kit::test]
fn two_pasted_items_with_one_name_can_both_be_kept_under_different_names(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    write(root.join("a/mod.rs"), "from a");
    write(root.join("b/mod.rs"), "from b");
    std::fs::create_dir(root.join("c")).unwrap();
    let app = opened(cx, &root, 3);
    copy_lines(&[&root.join("a/mod.rs"), &root.join("b/mod.rs")], cx);
    app.use_row_menu("c", "Paste", cx);
    assert!(app.shows("tree-paste-conflict", cx), "the second `mod.rs` is a taken name: asked");
    app.click("paste-both", cx);
    if app.shows("tree-create", cx) {
        app.accept_name_bar(cx);
    }
    app.wait_disk("two files", cx, || std::fs::read_dir(root.join("c")).unwrap().count() == 2);
    let mut texts: Vec<String> =
        std::fs::read_dir(root.join("c")).unwrap().map(|e| text(e.unwrap().path())).collect();
    texts.sort();
    assert_eq!(texts, ["from a", "from b"], "neither copy overwrote the other");
}

// Breaks (bug): a click on a row of the tree's menu also reaches the
// tree row under the menu row (the menu opens at the pointer, so the row below the pointer is under its first rows): that
// row is selected (a file opens), the marks are cleared, and the act then runs on what is left. With two rows marked,
// `Copy` copies one path instead of both.
#[gpui_kit::test]
fn choosing_a_menu_row_does_not_click_the_row_beneath_it(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    // Enough rows that one lies beneath every row of the menu's first groups.
    for name in ('a'..='p').map(|letter| format!("{letter}.txt")) {
        write(root.join(name), "");
    }
    let app = opened(cx, &root, 16);
    app.click_row_with("a.txt", Modifiers::control(), cx);
    app.click_row_with("c.txt", Modifiers::control(), cx);
    let at = app.right_click_row("c.txt", cx);
    app.click_own_row(at, OWN.iter().position(|own| *own == "Copy").unwrap(), cx);
    cx.run_until_parked();
    let path = |name: &str| root.join(name).display().to_string();
    assert_eq!(clipboard_text(cx), Some(format!("{}\n{}", path("a.txt"), path("c.txt"))), "Copy took both marked rows");
    assert_eq!(app.selected(cx), None, "no row was selected by the click on the menu");
}

// Breaks (bug): the pointer on a menu row also hovers the tree row beneath the menu, which lights up
// beside it. The right-clicked row keeps its fill while its menu is open.
#[gpui_kit::test]
fn the_pointer_on_a_menu_row_does_not_light_the_tree_row_beneath_it(cx: &mut TestAppContext) {
    let (_guard, root) = dir();
    for name in ('a'..='p').map(|letter| format!("{letter}.txt")) {
        write(root.join(name), "");
    }
    let app = opened(cx, &root, 16);
    let at = app.right_click_row("c.txt", cx);
    for (k, label) in OWN.iter().enumerate() {
        app.point_at(own_row_point(at, k), cx);
        assert_eq!(app.menu_highlighted(cx), [(0, k)], "the menu row under the pointer is highlighted");
        assert_eq!(app.lit_rows(cx), ["c.txt"], "with the pointer on the menu row {label}");
    }
}
