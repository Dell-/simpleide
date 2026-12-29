//! The eye in the tree's header: what the tree hides, and how it shows it.

use super::open_marks::{files, listed};
use super::*;

fn project() -> (tempfile::TempDir, PathBuf) {
    let (guard, folder) = files(&["a.txt", ".env", "Thumbs.db"]);
    for name in [".git", ".github", ".side", ".idea", ".vscode"] {
        std::fs::create_dir(folder.join(name)).unwrap();
    }
    std::fs::write(folder.join(".git").join("config"), "x\n").unwrap();
    (guard, folder)
}

// Breaks (bug): `.git` shows from the start, `.env` or `.github` does not; the second click does not take the first back.
#[gpui_kit::test]
fn the_eye_shows_the_hidden_entries_and_hides_them_again(cx: &mut TestAppContext) {
    let (_guard, folder) = project();
    let app = listed(cx, &folder, 3);
    assert_eq!(app.tree_names(cx), [".github", ".env", "a.txt"]);
    app.tree_row(2, cx);

    app.click("toggle-hidden", cx);
    app.frame(cx);
    assert_eq!(app.tree_names(cx), [".git", ".github", ".idea", ".side", ".vscode", ".env", "a.txt", "Thumbs.db"]);
    assert!(app.shows(("hidden-mark", 0_usize), cx) && !app.shows(("hidden-mark", 1_usize), cx), "only a hidden row has the sign");
    assert_eq!(app.row_tooltip(".git", cx).as_deref(), Some("Hidden by .git (Global)"));

    app.click("toggle-hidden", cx);
    app.frame(cx);
    assert_eq!(app.tree_names(cx), [".github", ".env", "a.txt"]);
    assert_eq!(app.selected(cx).as_deref(), Some("a.txt"));
}

// Breaks (bug): the eye covers the crosshair or moves it.
#[gpui_kit::test]
fn the_eye_stands_left_of_the_crosshair(cx: &mut TestAppContext) {
    let (_guard, folder) = project();
    let app = listed(cx, &folder, 3);
    app.frame(cx);
    let (eye, crosshair) = (app.bounds_of("toggle-hidden", cx), app.bounds_of("locate-file", cx));
    assert_eq!((eye.size.width, eye.size.height), (px(28.), px(28.)));
    assert_eq!((crosshair.left() - eye.right(), eye.top()), (px(4.), crosshair.top()));
}

// Breaks (bug): a new repository looks broken: no row, no word, and no way to its files.
#[gpui_kit::test]
fn a_project_with_only_hidden_entries_says_so_and_offers_them(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::create_dir(folder.join(".git")).unwrap();
    let app = open(cx, Some(&folder));
    app.wait_until("the words", cx, |a, cx| a.shows("tree-only-hidden", cx));
    app.click("show-hidden", cx);
    app.frame(cx);
    assert_eq!(app.tree_names(cx), [".git"]);
    assert!(!app.shows("tree-only-hidden", cx));
}

// Breaks (bug): the crosshair does nothing for an open file that the tree hides.
#[gpui_kit::test]
fn the_crosshair_shows_a_hidden_file(cx: &mut TestAppContext) {
    let (_guard, folder) = project();
    let app = listed(cx, &folder, 3);
    app.open_to_stay(&folder.join(".git").join("config"), cx);
    app.wait_for_editor_text("x\n", cx);
    app.settle_shown(cx);
    app.click("locate-file", cx);
    app.wait_until("the row", cx, |a, cx| a.selected(cx).as_deref() == Some("config"));
}

// Breaks (bug): in a long tree the click throws the user to another place.
#[gpui_kit::test]
fn the_row_at_the_top_stays_when_the_hidden_entries_come_and_go(cx: &mut TestAppContext) {
    let names: Vec<String> = (0..200).map(|n| format!("f{n:03}")).collect();
    let (_guard, folder) = files(&names.iter().map(String::as_str).collect::<Vec<_>>());
    std::fs::create_dir(folder.join(".git")).unwrap();
    let app = listed(cx, &folder, 200);
    app.tree_row(0, cx);
    app.type_key("end", None, cx);
    app.frame(cx);
    let top = app.tree(cx, TreeView::top_row);
    assert!(top.as_deref() > Some("f050"));
    for _ in 0..2 {
        app.click("toggle-hidden", cx);
        app.frame(cx);
        assert_eq!(app.tree(cx, TreeView::top_row), top);
    }
}
