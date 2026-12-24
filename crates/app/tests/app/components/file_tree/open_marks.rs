//! A file row whose file has a tab in this window carries a bookmark.

use std::cell::Cell;
use std::path::Path;

use contract::Opening;
use ::frame::test_support::AppAssets;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::{AssetSource as _, Bounds, Pixels};

use super::super::editor::TREE_AND_EDITOR;
use super::file_ops::write;
use super::*;
use crate::frame::layout_keep::ALL;
use crate::scratch_env::scratch;

impl Fixture {
    /// The names of the drawn rows that carry the bookmark.
    pub(super) fn marked_rows(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.frame(cx);
        let names = self.tree_names(cx);
        names.into_iter().enumerate().filter(|(row, _)| self.shows(("open-mark", *row), cx)).map(|(_, n)| n).collect()
    }

    pub(super) fn wait_for_marks(&self, names: &[&str], cx: &mut TestAppContext) {
        self.wait_until(&format!("the marks on {names:?}"), cx, |app, cx| app.marked_rows(cx) == names);
    }

    pub(super) fn open_to_stay(&self, path: &Path, cx: &mut TestAppContext) {
        self.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    }

    pub(super) fn row_index(&self, name: &str, cx: &mut TestAppContext) -> usize {
        self.tree_names(cx).iter().position(|n| n == name).unwrap_or_else(|| panic!("no row {name}"))
    }

    fn open_mark_bounds(&self, name: &str, cx: &mut TestAppContext) -> Bounds<Pixels> {
        let row = self.row_index(name, cx);
        self.bounds_of(("open-mark", row), cx)
    }
}

pub(super) fn listed(cx: &mut TestAppContext, folder: &Path, rows: usize) -> Fixture {
    let app = open_list(cx, TREE_AND_EDITOR, Some(folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == rows);
    app
}

pub(super) fn files(names: &[&str]) -> (tempfile::TempDir, PathBuf) {
    let (guard, folder) = dir();
    for name in names {
        write(folder.join(name), "x\n");
    }
    (guard, folder)
}

/// How many times the tree told its observers that it changed.
pub(super) fn tree_changes(app: &Fixture, cx: &mut TestAppContext) -> Rc<Cell<usize>> {
    let count = Rc::new(Cell::new(0));
    let seen = count.clone();
    cx.update(|cx| {
        let tree = app.tree_view(cx).expect("a tree");
        cx.observe(&tree, move |_, _| seen.set(seen.get() + 1)).detach();
    });
    count
}

// Breaks (bug): no mark; it stays after the temporary tab was replaced or the tab was closed; an inactive or hidden tab
// loses it; a preview of Markdown does.
#[gpui_kit::test]
fn the_mark_comes_and_goes_with_the_tab_whatever_the_tab_shows(cx: &mut TestAppContext) {
    let (_guard, folder) = files(&["a.md", "b.txt", "c.txt"]);
    let app = listed(cx, &folder, 3);
    assert!(app.marked_rows(cx).is_empty());

    app.click_file("b.txt", cx);
    app.wait_for_marks(&["b.txt"], cx);
    app.click_file("c.txt", cx);
    app.wait_for_marks(&["c.txt"], cx);

    app.open_to_stay(&folder.join("a.md"), cx);
    app.wait_for_marks(&["a.md", "c.txt"], cx);
    app.wait_until("the toggle", cx, |a, cx| a.shows("markdown-toggle", cx));
    app.click("markdown-toggle", cx);
    app.wait_for_marks(&["a.md", "c.txt"], cx);

    app.close_tab("a.md", cx);
    app.wait_for_marks(&["c.txt"], cx);

    app.open_to_stay(&folder.join("b.txt"), cx);
    app.click("kind-editor", cx);
    app.wait_until("the editor panel to be hidden", cx, |a, cx| !a.shows(a.numbered("tab", "b.txt", cx), cx));
    app.wait_for_marks(&["b.txt", "c.txt"], cx);
    app.click("kind-editor", cx);

    let panel = app.panel_numbers(cx)[0];
    let tab = app.numbered("tab", "b.txt", cx);
    app.right_click_in(panel, tab, cx);
    cx.update_window(app.window.into(), |_, window, cx| window.within("split-menu").click("close-all", cx)).unwrap();
    app.wait_for_marks(&[], cx);
}

// Breaks (bug): the mark or the shown file's bar appears or goes only at the next redraw the tree has for another
// reason; or the tree is told to redraw at every change in the editor or the work area.
#[gpui_kit::test]
fn the_tree_hears_of_a_tab_that_comes_or_goes_and_of_nothing_else(cx: &mut TestAppContext) {
    let (_guard, folder) = files(&["a.txt", "b.txt"]);
    let app = listed(cx, &folder, 2);
    app.open_to_stay(&folder.join("b.txt"), cx);
    app.wait_for_marks(&["b.txt"], cx);
    app.wait_for_bar(&["b.txt"], cx);

    let changes = tree_changes(&app, cx);
    app.open_to_stay(&folder.join("a.txt"), cx);
    app.wait_for_bar(&["a.txt"], cx);
    assert_eq!(changes.get(), 2, "one for the tab that came, one for the shown file");

    app.wait_for_editor_text("x\n", cx);
    app.click_text(cx);
    app.type_key("y", Some("y"), cx);
    app.type_key("shift-left", None, cx);
    app.settle_shown(cx);
    assert_eq!(changes.get(), 2, "typing and a selection leave the shown file as it was");

    app.select_tab("b.txt", cx);
    app.wait_for_bar(&["b.txt"], cx);
    app.hover(app.numbered("tab", "a.txt", cx), cx);
    app.settle_shown(cx);
    assert_eq!(changes.get(), 3, "the same files are open, another one is shown");

    app.close_tab("b.txt", cx);
    app.wait_for_bar(&["a.txt"], cx);
    assert_eq!(changes.get(), 5, "one for the closed tab, one for the shown file");
}

// Breaks (bug): a layout brought back at the start shows no marks.
#[gpui_kit::test]
fn the_files_of_a_kept_layout_are_marked_at_the_start(cx: &mut TestAppContext) {
    scratch();
    let (_guard, folder) = files(&["a.txt", "b.txt", "c.txt"]);
    let first = open_list(cx, ALL, Some(&folder));
    first.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 3);
    first.open_to_stay(&folder.join("a.txt"), cx);
    first.open_file(folder.join("c.txt").to_str().unwrap(), Opening::Preview, cx);
    first.wait_for_marks(&["a.txt", "c.txt"], cx);
    first.pass_time(1, cx);

    let second = open_list(cx, ALL, Some(&folder));
    second.wait_until("the kept marks", cx, |a, cx| {
        cx.executor().advance_clock(Duration::from_millis(100));
        a.marked_rows(cx) == ["a.txt", "c.txt"]
    });
}

// Breaks (bug): a renamed file or folder loses the mark; closing one of two tabs of one file takes it away.
#[gpui_kit::test]
fn a_rename_keeps_the_mark_and_two_tabs_of_a_file_keep_it_until_the_last_closes(cx: &mut TestAppContext) {
    scratch();
    let (_guard, folder) = files(&["a.txt", "b.txt", "sub/m.txt"]);
    let app = listed(cx, &folder, 3);
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.open_to_stay(&folder.join("b.txt"), cx);
    app.open_to_stay(&folder.join("sub/m.txt"), cx);
    app.wait_for_marks(&["b.txt"], cx);

    app.use_row_menu("sub", "Rename...", cx);
    app.name_bar("lib", cx);
    app.wait_until("the renamed folder", cx, |a, cx| a.tree_names(cx) == ["lib", "a.txt", "b.txt"]);
    app.click_file("lib", cx);
    app.wait_for_marks(&["m.txt", "b.txt"], cx);

    app.open_to_stay(&folder.join("a.txt"), cx);
    std::fs::remove_file(folder.join("a.txt")).unwrap();
    app.wait_until("a.txt to leave the tree", cx, |a, cx| a.tree_names(cx) == ["lib", "m.txt", "b.txt"]);
    app.wait_for_strike("a.txt", true, cx);
    app.use_row_menu("b.txt", "Rename...", cx);
    app.name_bar("a.txt", cx);
    app.wait_until("both tabs to be a.txt", cx, |a, cx| a.tabs(cx).iter().filter(|t| *t == "a.txt").count() == 2);
    app.wait_for_marks(&["m.txt", "a.txt"], cx);

    app.close_tab("a.txt", cx);
    app.wait_until("one a.txt", cx, |a, cx| a.tabs(cx).iter().filter(|t| *t == "a.txt").count() == 1);
    app.wait_for_marks(&["m.txt", "a.txt"], cx);
    // Until its tab has seen the file again, closing it asks whether to save it.
    app.wait_for_strike("a.txt", false, cx);
    app.close_tab("a.txt", cx);
    app.wait_for_marks(&["m.txt"], cx);
}

// Breaks (bug): a folder opened through a link shows no mark; a link row opened is not marked, or its target is too.
#[gpui_kit::test]
fn the_mark_is_right_through_symbolic_links(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let real = folder.join("real");
    write(real.join("a.txt"), "x\n");
    write(real.join("b.txt"), "x\n");
    std::os::unix::fs::symlink("b.txt", real.join("to-b")).unwrap();
    std::os::unix::fs::symlink("real", folder.join("link")).unwrap();
    let app = listed(cx, &folder.join("link"), 3);

    // As a link in a terminal may spell it: through the link the folder was chosen by.
    app.open_to_stay(&folder.join("link/a.txt"), cx);
    app.wait_for_marks(&["a.txt"], cx);

    app.click_file("to-b", cx);
    app.wait_for_marks(&["a.txt", "to-b"], cx);
}

// Breaks (bug): a folder over an open file is marked; a terminal marks something.
#[gpui_kit::test]
fn folders_and_terminals_carry_no_mark(cx: &mut TestAppContext) {
    let (_guard, folder) = files(&["sub/m.txt"]);
    let app = open_list(cx, ALL, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx) == ["sub"]);
    app.open_to_stay(&folder.join("sub/m.txt"), cx);
    app.wait_for_editor_text("x\n", cx);
    assert!(app.marked_rows(cx).is_empty(), "a collapsed folder and a terminal");
    app.click_file("sub", cx);
    app.wait_for_marks(&["m.txt"], cx);
}

// Breaks (bug): the set of open files is one for the whole program.
#[gpui_kit::test]
fn the_tabs_of_another_window_mark_nothing(cx: &mut TestAppContext) {
    let (_guard, folder) = files(&["a.txt"]);
    let first = listed(cx, &folder, 1);
    let second = listed(cx, &folder, 1);
    first.open_to_stay(&folder.join("a.txt"), cx);
    first.wait_for_marks(&["a.txt"], cx);
    assert!(second.marked_rows(cx).is_empty());
}

// Breaks (bug): the mark runs under the slider or out of the row, covers the link's icon, or a long name is not cut for it.
#[gpui_kit::test]
fn the_mark_ends_the_row_after_the_link_icon_and_the_name_is_cut_earlier(cx: &mut TestAppContext) {
    let (_guard, folder) = files(&["real.txt"]);
    std::os::unix::fs::symlink("real.txt", folder.join("a-link")).unwrap();
    let names: Vec<String> = (10..70).map(|length| "n".repeat(length)).collect();
    for name in &names {
        write(folder.join(name), "x\n");
    }
    let app = listed(cx, &folder, 62);
    assert!(app.tree(cx, TreeView::overflows));
    // The longest name the row still shows whole: one letter more is cut.
    let mut shorter = names.iter().take_while(|name| app.row_tooltip(name, cx).is_none());
    let whole = shorter.by_ref().last().expect("a whole name").clone();
    assert!(app.row_tooltip(names.last().unwrap(), cx).is_some(), "precondition: the list reaches a cut name");

    app.open_to_stay(&folder.join(&whole), cx);
    app.open_to_stay(&folder.join("a-link"), cx);
    app.wait_until("both marks", cx, |a, cx| a.marked_rows(cx).len() == 2);
    assert_eq!(app.row_tooltip(&whole, cx), Some(whole.clone()), "the mark takes room from the name");

    let tree = app.bounds_of("tree", cx);
    for name in ["a-link", whole.as_str()] {
        let row = app.row_index(name, cx);
        let (row, mark) = (app.bounds_of(("row", row), cx), app.open_mark_bounds(name, cx));
        assert_eq!(mark.size.width, px(14.));
        assert_eq!(mark.right(), row.right() - px(8.), "{name}: the link icon's margin");
        assert!(mark.left() >= row.left() && mark.right() <= tree.right() - px(14.), "{name}: clear of the slider");
    }
    let link = app.bounds_of(("link", app.row_index("a-link", cx)), cx);
    assert!(link.right() < app.open_mark_bounds("a-link", cx).left(), "after the link icon");
}

// Breaks (bug): the app does not embed the icon, so the mark takes its room and shows nothing.
#[test]
fn the_app_has_the_bookmark_to_draw() {
    assert!(AppAssets.load(&Lucide::Bookmark.path()).unwrap().is_some());
}

// Breaks (bug): a draw goes through every listed row or every tab, or places each open path again at each change.
#[gpui_kit::test]
fn a_draw_looks_at_the_shown_rows_only(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    for n in 0..1000 {
        write(folder.join(format!("f{n:04}.txt")), "x\n");
    }
    let app = open_list(cx, TREE_AND_EDITOR, Some(&folder));
    app.wait_within(Duration::from_secs(30), "listing", cx, |a, cx| a.tree_names(cx).len() == 1000);
    for n in 0..30 {
        app.open_to_stay(&folder.join(format!("f{n:04}.txt")), cx);
    }
    app.wait_until("30 tabs", cx, |a, cx| a.tabs(cx).len() == 30);
    app.frame(cx);

    let before = app.tree(cx, TreeView::mark_lookups);
    cx.update_window(app.window.into(), |_, window, cx| window.render_frame(cx)).unwrap();
    let in_one_draw = app.tree(cx, TreeView::mark_lookups) - before;
    assert!((1..=40).contains(&in_one_draw), "{in_one_draw} rows looked up in one draw");
    assert_eq!(app.tree(cx, TreeView::marks_placed), 30, "each open path was placed once");
}
