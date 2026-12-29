//! The file tree: loading, empty and unreadable folders, links, keys, focus, cut labels.

use super::*;

impl Fixture {
    pub(crate) fn tree<R>(&self, cx: &mut TestAppContext, read: impl FnOnce(&TreeView) -> R) -> R {
        cx.update(|cx| read(self.tree_view(cx).expect("a tree").read(cx)))
    }

    pub(crate) fn tree_has_focus(&self, cx: &mut TestAppContext) -> bool {
        cx.update_window(self.window.into(), |_, window, cx| {
            self.tree_view(cx).expect("a tree").read(cx).has_focus(window)
        })
        .unwrap()
    }

    pub(crate) fn tree_row(&self, index: usize, cx: &mut TestAppContext) {
        self.frame(cx);
        self.click(("row", index), cx);
        self.frame(cx);
    }

    pub(crate) fn selected(&self, cx: &mut TestAppContext) -> Option<String> {
        self.tree(cx, TreeView::selected)
    }

    /// The tooltip the row with this name shows under the pointer, after two frames laid the list out.
    pub(crate) fn row_tooltip(&self, name: &str, cx: &mut TestAppContext) -> Option<String> {
        self.frame(cx);
        cx.update_window(self.window.into(), |_, window, cx| {
            self.tree_view(cx).expect("a tree").read(cx).tooltip_of(name, window)
        })
        .unwrap()
    }
}

#[gpui_kit::test]
fn an_unreadable_folder_expands_to_one_message_row_with_the_reason(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt;
    let (_guard, folder) = dir();
    std::fs::create_dir(folder.join("locked")).unwrap();
    std::fs::set_permissions(folder.join("locked"), std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read_dir(folder.join("locked")).is_ok() {
        eprintln!("SKIPPED: the user ignores file modes (root)");
        return;
    }
    let app = open(cx, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx) == ["locked"]);
    app.tree_row(0, cx);
    app.wait_for_files("message", cx, |a, cx| {
        a.tree(cx, TreeView::lines) == ["locked", "Cannot read: permission denied"]
    });
    assert_eq!(app.tree_names(cx), ["locked"], "the message is not an entry");
    std::fs::set_permissions(folder.join("locked"), std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[gpui_kit::test]
fn an_empty_folder_says_so_and_the_text_goes_when_a_file_appears(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    app.wait_for_files("empty text", cx, |a, cx| {
        a.tree(cx, TreeView::empty_lines) == ["This folder is empty.", "Files you create in the terminal appear here."]
    });
    std::fs::write(folder.join("a.txt"), "").unwrap();
    assert!(app.shows("tree-empty", cx), "the text is drawn");
    app.wait_for_files("text gone", cx, |a, cx| a.tree(cx, TreeView::empty_lines).is_empty());
    assert!(!app.shows("tree-empty", cx));
}

#[gpui_kit::test]
fn link_rows_have_tooltips_with_the_target(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::write(folder.join("real.txt"), "").unwrap();
    std::os::unix::fs::symlink("real.txt", folder.join("good")).unwrap();
    std::os::unix::fs::symlink("gone.txt", folder.join("bad")).unwrap();
    let app = open(cx, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 3);
    assert_eq!(app.row_tooltip("good", cx).as_deref(), Some("Link to real.txt"));
    assert_eq!(app.row_tooltip("bad", cx).as_deref(), Some("Broken link: gone.txt (target does not exist)"));
    assert_eq!(app.row_tooltip("real.txt", cx), None);
    for row in [0usize, 1] {
        assert!(app.shows(("link", row), cx), "row {row} draws its link icon");
    }
    assert!(!app.shows(("link", 2usize), cx), "a file has no link icon");
}

#[gpui_kit::test]
fn the_header_shows_the_full_path_on_hover_and_aligns_with_the_rows(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::write(folder.join("a.txt"), "").unwrap();
    let app = open(cx, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx) == ["a.txt"]);
    let tooltip = cx.update(|cx| app.app.read(cx).header_tooltip());
    assert_eq!(tooltip, folder.display().to_string());
    let header = app.bounds_of("header-name", cx);
    let tree = app.bounds_of("tree", cx);
    let row = app.bounds_of(("row", 0usize), cx);
    assert_eq!(header.left(), tree.left() + px(12.));
    assert_eq!(row.left(), header.left());
    assert_eq!(row.right(), tree.right() - px(12.));
    assert_eq!(row.top(), tree.top() + px(5.));
}

// Breaks (bug): a press beside a row's card does nothing, or its right click opens the menu of the open folder; in a
// full tree no place is left for that menu.
#[gpui_kit::test]
fn a_row_answers_across_the_side_bar_and_the_strip_under_a_full_tree_is_the_open_folders(cx: &mut TestAppContext) {
    let (_guard, folder) = tree_with_a_folder_and_a_file();
    let app = open(cx, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx) == ["d", "z.txt"]);
    for (index, dx) in [(1usize, -6.), (0, 6.)] {
        let row = app.bounds_of(("row", index), cx);
        let x = if dx < 0. { row.left() } else { row.right() } + px(dx);
        let at = (f32::from(x), f32::from(row.center().y));
        app.left_at(at, cx);
        let name = app.tree_names(cx)[index].clone();
        assert_eq!(app.tree(cx, TreeView::selected), Some(name.clone()));
        app.right_at(at, cx);
        assert_eq!(app.menu_row(cx), Some(name));
        app.press_key("escape", cx);
    }
    drop(app);

    let (_guard, app, _) = overflowing_tree(cx);
    let tree = app.bounds_of("tree", cx);
    app.right_at((f32::from(tree.center().x), f32::from(tree.bottom()) - 20.), cx);
    let names = app.tree_names(cx);
    assert!(app.menu_is_open(cx) && app.menu_row(cx).is_none_or(|row| !names.contains(&row)), "the open folder's menu");
}

#[gpui_kit::test]
fn no_reading_text_is_left_once_the_listing_ended(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::write(folder.join("a.txt"), "").unwrap();
    let app = open(cx, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx) == ["a.txt"]);
    assert_eq!(app.tree(cx, TreeView::reading_text), None);
}

fn tree_with_a_folder_and_a_file() -> (tempfile::TempDir, PathBuf) {
    let (guard, folder) = dir();
    std::fs::create_dir(folder.join("d")).unwrap();
    std::fs::write(folder.join("d/f.txt"), "").unwrap();
    std::fs::write(folder.join("z.txt"), "").unwrap();
    (guard, folder)
}

#[gpui_kit::test]
fn up_down_home_end_and_pages_move_the_selection_in_the_focused_tree(cx: &mut TestAppContext) {
    let (_guard, folder) = tree_with_a_folder_and_a_file();
    let app = open(cx, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx) == ["d", "z.txt"]);
    app.tree_row(1, cx);
    assert_eq!(app.selected(cx).as_deref(), Some("z.txt"));
    app.press_key("up", cx);
    assert_eq!(app.selected(cx).as_deref(), Some("d"));
    app.press_key("up", cx);
    assert_eq!(app.selected(cx).as_deref(), Some("d"), "no wrap");
    app.press_key("end", cx);
    assert_eq!(app.selected(cx).as_deref(), Some("z.txt"));
    app.press_key("down", cx);
    assert_eq!(app.selected(cx).as_deref(), Some("z.txt"), "no wrap");
    app.press_key("home", cx);
    assert_eq!(app.selected(cx).as_deref(), Some("d"));
    app.press_key("pagedown", cx);
    assert_eq!(app.selected(cx).as_deref(), Some("z.txt"));
    app.press_key("pageup", cx);
    assert_eq!(app.selected(cx).as_deref(), Some("d"));
}

#[gpui_kit::test]
fn right_left_enter_and_space_open_and_close_the_selected_folder(cx: &mut TestAppContext) {
    let (_guard, folder) = tree_with_a_folder_and_a_file();
    let app = open(cx, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx) == ["d", "z.txt"]);
    app.tree_row(1, cx);
    app.press_key("home", cx);
    app.press_key("right", cx);
    app.wait_for_files("opened", cx, |a, cx| a.tree_names(cx) == ["d", "f.txt", "z.txt"]);
    app.press_key("right", cx);
    assert_eq!(app.selected(cx).as_deref(), Some("f.txt"), "an open folder: its first child");
    app.press_key("left", cx);
    assert_eq!(app.selected(cx).as_deref(), Some("d"), "a file: the folder it is in");
    app.press_key("left", cx);
    assert_eq!(app.tree_names(cx), ["d", "z.txt"], "an open folder closes");
    app.press_key("enter", cx);
    app.wait_for_files("enter opens", cx, |a, cx| a.tree_names(cx) == ["d", "f.txt", "z.txt"]);
    app.press_key("space", cx);
    assert_eq!(app.tree_names(cx), ["d", "z.txt"], "space closes it again");
    app.press_key("end", cx);
    app.press_key("enter", cx);
    assert_eq!(app.tree_names(cx), ["d", "z.txt"], "Enter on a file does nothing");
}

#[gpui_kit::test]
fn tree_keys_do_nothing_while_the_terminal_has_the_focus(cx: &mut TestAppContext) {
    let (_guard, folder) = tree_with_a_folder_and_a_file();
    let app = open(cx, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx) == ["d", "z.txt"]);
    app.press_key("down", cx);
    assert_eq!(app.selected(cx), None);
}

#[gpui_kit::test]
fn a_listing_that_changed_nothing_does_not_repaint_the_tree(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::write(folder.join("a.txt"), "").unwrap();
    let app = open(cx, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx) == ["a.txt"]);
    let repaints = std::rc::Rc::new(std::cell::Cell::new(0));
    let _watching = cx.update(|cx| {
        let tree = app.tree_view(cx).expect("a tree");
        let repaints = repaints.clone();
        cx.observe(&tree, move |_, _| repaints.set(repaints.get() + 1))
    });
    let settle = |cx: &mut TestAppContext| {
        for _ in 0..40 {
            cx.run_until_parked();
            app.frame(cx);
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    settle(cx);
    let before = repaints.get();
    // A file made and deleted inside one debounce batch: the folder is listed again and looks the same.
    std::fs::write(folder.join("tmp.o"), "").unwrap();
    std::fs::remove_file(folder.join("tmp.o")).unwrap();
    settle(cx);
    assert_eq!(repaints.get(), before, "nothing changed on screen");
    std::fs::write(folder.join("b.txt"), "").unwrap();
    app.wait_for_files("b.txt", cx, |a, cx| a.tree_names(cx) == ["a.txt", "b.txt"]);
    assert!(repaints.get() > before, "a changed listing repaints");
}

#[gpui_kit::test]
fn a_tree_reached_by_tab_with_no_row_selected_outlines_its_first_row(cx: &mut TestAppContext) {
    let (_guard, folder) = tree_with_a_folder_and_a_file();
    let app = open(cx, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx) == ["d", "z.txt"]);
    assert!(!app.shows(("focus-row", 0usize), cx), "the terminal has the focus");
    app.tab_to(cx, |a, cx| a.tree_has_focus(cx));
    assert_eq!(app.selected(cx), None);
    assert!(app.shows(("focus-row", 0usize), cx), "the focused tree shows where Down starts");
    assert!(!app.shows(("focus-row", 1usize), cx));
    app.press_key("down", cx);
    app.frame(cx);
    assert_eq!(app.selected(cx).as_deref(), Some("d"));
    app.press_key("down", cx);
    app.frame(cx);
    assert!(app.shows(("focus-row", 1usize), cx), "then the selected row carries it");
    assert!(!app.shows(("focus-row", 0usize), cx));
    app.blur(cx);
    assert!(!app.shows(("focus-row", 1usize), cx), "no focus, no outline");
}

#[gpui_kit::test]
fn a_click_on_a_row_outlines_that_row_only(cx: &mut TestAppContext) {
    let (_guard, folder) = tree_with_a_folder_and_a_file();
    let app = open(cx, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx) == ["d", "z.txt"]);
    app.tree_row(1, cx);
    assert!(app.shows(("focus-row", 1usize), cx));
    assert!(!app.shows(("focus-row", 0usize), cx));
}

fn long_name(ending: &str) -> String {
    format!("{}{ending}", "long-".repeat(24))
}

impl Fixture {
    pub(crate) fn bounds_of(
        &self,
        id: impl Into<ElementId>,
        cx: &mut TestAppContext,
    ) -> gpui_kit::Bounds<gpui_kit::Pixels> {
        cx.update_window(self.window.into(), |_, window, _| window.find(id).bounds()).unwrap()
    }
}

#[gpui_kit::test]
fn a_label_that_does_not_fit_shows_its_relative_path_and_a_short_one_shows_nothing(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::create_dir(folder.join("d")).unwrap();
    std::fs::write(folder.join("d").join(long_name(".txt")), "").unwrap();
    std::fs::write(folder.join(long_name(".rs")), "").unwrap();
    std::fs::write(folder.join("z.txt"), "").unwrap();
    let app = open(cx, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 3);
    app.tree_row(0, cx);
    app.wait_for_files("d opened", cx, |a, cx| a.tree_names(cx).len() == 4);
    assert_eq!(app.row_tooltip(&long_name(".rs"), cx), Some(long_name(".rs")), "cut at level 0");
    assert_eq!(app.row_tooltip(&long_name(".txt"), cx), Some(format!("d/{}", long_name(".txt"))), "cut at level 1");
    assert_eq!(app.row_tooltip("d", cx), None);
    assert_eq!(app.row_tooltip("z.txt", cx), None, "nothing cut, nothing to say");
}

#[gpui_kit::test]
fn a_cut_link_label_keeps_its_icon_in_the_row_and_the_tooltip_has_the_path_then_the_target(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::os::unix::fs::symlink("gone.txt", folder.join(long_name(""))).unwrap();
    std::os::unix::fs::symlink("gone.txt", folder.join("short")).unwrap();
    let app = open(cx, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 2);
    app.frame(cx);
    assert_eq!(
        app.row_tooltip(&long_name(""), cx),
        Some(format!("{}\nBroken link: gone.txt (target does not exist)", long_name("")))
    );
    assert_eq!(app.row_tooltip("short", cx).as_deref(), Some("Broken link: gone.txt (target does not exist)"));
    let row = app.bounds_of(("row", 0usize), cx);
    let icon = app.bounds_of(("link", 0usize), cx);
    assert!(icon.right() <= row.right(), "the icon stays in the row: {icon:?} {row:?}");
}

const LANE: f32 = 12.;

/// A folder with two link rows and enough files to overflow the tree.
fn overflowing_tree(cx: &mut TestAppContext) -> (tempfile::TempDir, Fixture, f32) {
    let (guard, folder) = dir();
    std::fs::write(folder.join("real.txt"), "").unwrap();
    std::os::unix::fs::symlink("real.txt", folder.join("a-good")).unwrap();
    std::os::unix::fs::symlink("gone.txt", folder.join("a-bad")).unwrap();
    for i in 0..60 {
        std::fs::write(folder.join(format!("f{i:02}.txt")), "").unwrap();
    }
    let app = open(cx, Some(&folder));
    app.wait_for_files("many", cx, |a, cx| a.tree_names(cx).len() == 63);
    app.frame(cx);
    assert!(app.tree(cx, TreeView::overflows));
    let full = app.bounds_of("tree", cx).right().into();
    (guard, app, full)
}

// Break (bug): the selection fill / outline, the hover fill and a link's icon run under the slider
// (the tree's slider has a lane of its own). A row paints its own fill, so its bounds are the paint.
#[gpui_kit::test]
fn with_a_slider_no_row_pixel_and_no_link_icon_lies_in_the_lane(cx: &mut TestAppContext) {
    let (_guard, app, full) = overflowing_tree(cx);
    app.tree_row(0, cx);
    app.hover(("row", 1usize), cx);
    app.frame(cx);
    let lane = full - LANE;
    // Rows 0 and 1 are the two links (sorted by name: a-bad, a-good); 0 is selected, 1 hovered.
    for index in [0usize, 1] {
        let row = app.bounds_of(("row", index), cx);
        assert!(f32::from(row.right()) <= lane, "row {index} ends at the lane {lane}: {row:?}");
        let icon = app.bounds_of(("link", index), cx);
        assert!(f32::from(icon.right()) <= lane, "link icon {index} ends at the lane {lane}: {icon:?}");
    }
}

// Guard: the thumb stays painted in its 10 px slider at the lane's right end: both its edges answer a drag.
#[gpui_kit::test]
fn the_painted_thumb_lies_in_the_trees_lane(cx: &mut TestAppContext) {
    let (_guard, app, full) = overflowing_tree(cx);
    for x in [full - 11.5, full - 2.5] {
        assert!(app.shows(("row", 0usize), cx), "the list starts at its top");
        let mut pointer = VisualTestContext::from_window(app.window.into(), cx);
        let grab = point(px(x), px(100.));
        pointer.simulate_mouse_move(grab, None, Modifiers::default());
        pointer.simulate_mouse_down(grab, MouseButton::Left, Modifiers::default());
        pointer.simulate_mouse_move(point(px(x), px(200.)), Some(MouseButton::Left), Modifiers::default());
        pointer.simulate_mouse_up(point(px(x), px(200.)), MouseButton::Left, Modifiers::default());
        pointer.run_until_parked();
        app.frame(cx);
        assert!(!app.shows(("row", 0usize), cx), "a drag at x {x} scrolls the tree past its first row");
        cx.update_window(app.window.into(), |_, window, cx| {
            window.scroll("tree", ScrollDelta::Lines(point(0., 500.)), cx)
        })
        .unwrap();
        app.frame(cx);
    }
}

// Breaks (bug): a file made while a folder is first listed stays out of the tree until the next change there.
#[gpui_kit::test]
fn a_folder_that_changed_during_its_first_listing_is_listed_once_more(cx: &mut TestAppContext) {
    let (_guard, folder) = tree_with_a_folder_and_a_file();
    let app = open(cx, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx) == ["d", "z.txt"]);
    app.frame(cx);
    let tree = cx.update(|cx| app.tree_view(cx)).unwrap();
    // The open folder itself may have been listed twice: the watch reports it when it likes.
    let before = app.tree(cx, TreeView::repeats);
    // In one update, so that no listing runs between the click and the change.
    cx.update_window(app.window.into(), |_, window, cx| {
        window.click(("row", 0_usize), cx);
        tree.update(cx, |tree, cx| tree.say_changed("d", cx));
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(app.tree(cx, TreeView::repeats), before + 1);
}
