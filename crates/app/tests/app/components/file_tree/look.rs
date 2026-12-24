//! The tree's look: folder icons and chevrons, indent guides, and the bar on the file the Editor shows.

use std::path::Path;

use super::file_ops::write;
use super::open_marks::{files, listed};
use super::*;
use crate::frame::layout_keep::ALL;
use crate::scratch_env::scratch;

/// (x, y, width, height) from the row's top left.
pub(super) type Rect = (f32, f32, f32, f32);

impl Fixture {
    pub(super) fn in_row(&self, id: impl Into<ElementId>, row: usize, cx: &mut TestAppContext) -> Rect {
        let (of, row) = (self.bounds_of(id, cx), self.bounds_of(("row", row), cx));
        let at = of.origin - row.origin;
        (at.x.into(), at.y.into(), of.size.width.into(), of.size.height.into())
    }

    /// The guides of the row, level 0 first.
    fn guides(&self, row: usize, cx: &mut TestAppContext) -> Vec<Rect> {
        let mut guides = Vec::new();
        while self.shows(format!("guide-{row}-{}", guides.len()), cx) {
            guides.push(self.in_row(format!("guide-{row}-{}", guides.len()), row, cx));
        }
        guides
    }

    /// Lets the Editor's rest pass, after which it has told what it shows.
    pub(super) fn settle_shown(&self, cx: &mut TestAppContext) {
        self.frame(cx);
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
        self.frame(cx);
    }

    /// The names of the drawn rows that carry the bar, as they are now.
    fn barred_now(&self, cx: &mut TestAppContext) -> Vec<String> {
        let names = self.tree_names(cx);
        names.into_iter().enumerate().filter(|(row, _)| self.shows(("shown-bar", *row), cx)).map(|(_, n)| n).collect()
    }

    fn barred(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.settle_shown(cx);
        self.barred_now(cx)
    }

    pub(super) fn wait_for_bar(&self, names: &[&str], cx: &mut TestAppContext) {
        self.wait_until(&format!("the bar on {names:?}"), cx, |app, cx| {
            cx.executor().advance_clock(Duration::from_millis(100));
            cx.run_until_parked();
            app.frame(cx);
            app.barred_now(cx) == names
        });
    }

    /// Hides the only Editor panel by its kind's icon: a first click may only focus it.
    fn hide_editor(&self, tab: &str, cx: &mut TestAppContext) {
        for _ in 0..2 {
            if self.shows(self.numbered("tab", tab, cx), cx) {
                self.click("kind-editor", cx);
                self.frame(cx);
            }
        }
        assert!(!self.shows(self.numbered("tab", tab, cx), cx), "the Editor panel is hidden");
    }
}

#[derive(Clone, Copy)]
enum Shape {
    Closed,
    Open,
    File,
}

fn assert_signs(app: &Fixture, name: &str, depth: usize, shape: Shape, cx: &mut TestAppContext) {
    app.frame(cx);
    let row = app.row_index(name, cx);
    let indent = 12. * depth as f32;
    assert_eq!(app.in_row(("name", row), row, cx).0, 41. + indent, "{name}: the name's x");
    let folder = match shape {
        Shape::Closed => Some(("folder-closed", "folder-open")),
        Shape::Open => Some(("folder-open", "folder-closed")),
        Shape::File => None,
    };
    let Some((drawn, other)) = folder else {
        for id in ["chevron", "folder-closed", "folder-open"] {
            assert!(!app.shows((id, row), cx), "{name}: no {id}");
        }
        return;
    };
    assert!(!app.shows((other, row), cx), "{name}: not {other}");
    assert_eq!(app.in_row((drawn, row), row, cx), (20. + indent, 9., 16., 16.), "{name}: {drawn}");
    assert_eq!(app.in_row(("chevron", row), row, cx), (1. + indent, 10., 14., 14.), "{name}: the chevron");
}

// Breaks (bug): a folder still looks like a file; the closed shape stays on an open folder; a file gets an icon; an icon
// or a chevron moves the name or lies over it.
#[gpui_kit::test]
fn folders_carry_a_chevron_and_a_folder_icon_and_files_carry_neither(cx: &mut TestAppContext) {
    let (_guard, folder) = files(&["f.txt", "a/g.txt", "a/c/x.txt", "a/d/x.txt", "b/x.txt"]);
    for (target, link) in [
        ("b", "lb"),
        ("f.txt", "lf"),
        ("gone", "zz"),
        ("d", "a/ld"),
        ("g.txt", "a/lg"),
        ("gone", "a/gz"),
    ] {
        std::os::unix::fs::symlink(target, folder.join(link)).unwrap();
    }
    let app = listed(cx, &folder, 6);
    for name in ["a", "b", "lb"] {
        assert_signs(&app, name, 0, Shape::Closed, cx);
    }

    app.click_file("a", cx);
    app.wait_for_files("a", cx, |a, cx| a.tree_names(cx).len() == 12);
    app.click_file("c", cx);
    app.wait_for_files("c", cx, |a, cx| a.tree_names(cx).len() == 13);

    for (name, depth, shape) in [
        ("a", 0, Shape::Open),
        ("b", 0, Shape::Closed),
        ("lb", 0, Shape::Closed),
        ("c", 1, Shape::Open),
        ("d", 1, Shape::Closed),
        ("ld", 1, Shape::Closed),
        ("f.txt", 0, Shape::File),
        ("lf", 0, Shape::File),
        ("zz", 0, Shape::File),
        ("g.txt", 1, Shape::File),
        ("lg", 1, Shape::File),
        ("gz", 1, Shape::File),
    ] {
        assert_signs(&app, name, depth, shape, cx);
    }

    app.click_file("a", cx);
    app.wait_until("a closed", cx, |a, cx| a.tree_names(cx).len() == 6);
    assert_signs(&app, "a", 0, Shape::Closed, cx);
}

// Breaks (bug): the depth cannot be read; a guide is off its folder's icon, broken between rows, or lost on a filled row
// or a message row.
#[gpui_kit::test]
fn every_row_has_one_guide_for_each_level_above_it(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt;
    let (_guard, folder) = files(&["a/b/c/d/e.txt"]);
    let locked = folder.join("a/locked");
    std::fs::create_dir(&locked).unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    let ignores_modes = std::fs::read_dir(&locked).is_ok();
    let app = listed(cx, &folder, 1);
    for (name, rows) in [("a", 3), ("b", 4), ("c", 5), ("d", 6)] {
        app.click_file(name, cx);
        app.wait_for_files(name, cx, |a, cx| a.tree_names(cx).len() == rows);
    }
    app.frame(cx);
    let guides = |count: usize| (0..count).map(|k| (28. + 12. * k as f32, 0., 1., 34.)).collect::<Vec<Rect>>();
    for (name, depth) in [("a", 0), ("b", 1), ("c", 2), ("d", 3), ("e.txt", 4)] {
        assert_eq!(app.guides(app.row_index(name, cx), cx), guides(depth), "{name}");
    }

    app.click_file("e.txt", cx);
    assert_eq!(app.guides(app.row_index("e.txt", cx), cx), guides(4), "on the selected row");

    if ignores_modes {
        eprintln!("SKIPPED: the user ignores file modes (root): no message row");
    } else {
        app.click_file("locked", cx);
        app.wait_for_files("the message", cx, |a, cx| {
            a.tree(cx, TreeView::lines).iter().any(|line| line.starts_with("Cannot read"))
        });
        app.frame(cx);
        let lines = app.tree(cx, TreeView::lines);
        let message = lines.iter().position(|line| line.starts_with("Cannot read")).unwrap();
        assert_eq!(app.guides(message, cx), guides(2), "on the message row");
        for id in ["chevron", "folder-closed", "folder-open"] {
            assert!(!app.shows((id, message), cx), "the message row has no {id}");
        }
    }
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
}

// Breaks (bug): the tree points at the file clicked last instead of the shown one; the shown sign moves the selection or
// scrolls the list.
#[gpui_kit::test]
fn the_bar_follows_the_editor_tab_and_leaves_selection_and_scroll_alone(cx: &mut TestAppContext) {
    let names: Vec<String> = (10..70).map(|n| format!("m{n}.txt")).collect();
    let mut all = vec!["a.txt", "z.txt"];
    all.extend(names.iter().map(String::as_str));
    let (_guard, folder) = files(&all);
    // A folder to select: a click on a file row would open it.
    std::fs::create_dir(folder.join("d")).unwrap();
    let app = listed(cx, &folder, 63);
    app.open_to_stay(&folder.join("a.txt"), cx);
    app.open_to_stay(&folder.join("z.txt"), cx);
    app.tree_row(0, cx);
    app.select_tab("a.txt", cx);
    app.wait_for_bar(&["a.txt"], cx);
    let row = app.row_index("a.txt", cx);
    assert_eq!(app.in_row(("shown-bar", row), row, cx), (0., 0., 3., 34.));

    app.select_tab("z.txt", cx);
    app.wait_for_bar(&[], cx);
    assert!(!app.tree(cx, TreeView::is_scrolled), "the shown file is out of view and the list stays");
    assert_eq!(app.selected(cx).as_deref(), Some("d"));

    app.select_tab("a.txt", cx);
    app.wait_for_bar(&["a.txt"], cx);
    assert_eq!(app.selected(cx).as_deref(), Some("d"));
}

// Breaks (bug): the bar waits for the editor to take the focus.
#[gpui_kit::test]
fn a_file_previewed_by_a_click_in_the_tree_is_the_shown_one(cx: &mut TestAppContext) {
    let (_guard, folder) = files(&["a.txt", "b.txt"]);
    let app = listed(cx, &folder, 2);
    app.click_file("a.txt", cx);
    app.wait_for_bar(&["a.txt"], cx);
    assert!(app.tree_has_focus(cx), "a preview takes no focus");
    app.click_file("b.txt", cx);
    app.wait_for_bar(&["b.txt"], cx);
}

// Breaks (bug): the sign goes when the user types in the shell; it stays on a closed file; a terminal is taken for a file.
#[gpui_kit::test]
fn the_bar_stays_while_a_terminal_has_the_focus_and_goes_with_the_last_editor_tab(cx: &mut TestAppContext) {
    scratch();
    let (_guard, folder) = files(&["a.txt", "b.txt"]);
    let app = open_list(cx, ALL, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 2);
    assert!(app.barred(cx).is_empty(), "a window with a terminal only");

    app.open_to_stay(&folder.join("a.txt"), cx);
    app.open_to_stay(&folder.join("b.txt"), cx);
    app.wait_for_bar(&["b.txt"], cx);
    app.select_tab("sh 1", cx);
    assert!(app.terminal_focused(cx));
    assert_eq!(app.barred(cx), ["b.txt"]);

    app.close_tab("b.txt", cx);
    app.wait_for_bar(&["a.txt"], cx);
    app.close_tab("a.txt", cx);
    app.wait_for_bar(&[], cx);
}

/// A window of `folder` whose kept layout has two Editor panels, a file in each, the first one focused, over a terminal.
/// Splitting an Editor panel is not offered, so the test writes the layout the window keeps.
fn two_editor_panels(cx: &mut TestAppContext, folder: &Path) -> Fixture {
    scratch();
    let first = open_list(cx, ALL, Some(folder));
    first.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 2);
    first.open_to_stay(&folder.join("a.txt"), cx);
    first.pass_time(1, cx);
    let layouts = scratch().state.join("simple-ide/layouts");
    let tab = format!("tab {}", folder.join("a.txt").display());
    let kept = std::fs::read_dir(layouts)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|file| std::fs::read_to_string(file).is_ok_and(|text| text.lines().any(|line| line == tab)))
        .expect("the kept layout of this folder");
    let side = std::fs::read_to_string(&kept).unwrap().lines().next().unwrap().to_string();
    let editor = |name: &str, focused: u8| {
        format!("panel editor 0 0 {focused} 1\ntab {}\n", folder.join(name).display())
    };
    let layout = format!(
        "{side}\nsplit column 2\nshare 0.7\nsplit row 2\nshare 0.5\n{}share 0.5\n{}share 0.3\npanel terminal 0 0 0 1\ntab -\n",
        editor("a.txt", 1),
        editor("b.txt", 0),
    );
    std::fs::write(&kept, layout).unwrap();
    let app = open_list(cx, ALL, Some(folder));
    app.wait_until("both files", cx, |a, cx| {
        cx.executor().advance_clock(Duration::from_millis(100));
        a.all_tabs(cx) == ["a.txt", "b.txt", "sh 1"]
    });
    app.pass_time(1, cx);
    app
}

// Breaks (bug): the bar shows the first panel's file (the frame's fallback), or two rows have it.
#[gpui_kit::test]
fn the_bar_is_on_the_file_of_the_editor_panel_the_focus_was_in_last(cx: &mut TestAppContext) {
    let (_guard, folder) = files(&["a.txt", "b.txt"]);
    let app = two_editor_panels(cx, &folder);
    app.select_tab("b.txt", cx);
    app.wait_for_bar(&["b.txt"], cx);
    app.select_tab("a.txt", cx);
    app.wait_for_bar(&["a.txt"], cx);
    app.select_tab("b.txt", cx);
    app.wait_for_bar(&["b.txt"], cx);
    app.select_tab("sh 1", cx);
    assert!(app.terminal_focused(cx));
    assert_eq!(app.barred(cx), ["b.txt"]);
}

// Breaks (bug): the sign is lost on hiding the only panel, or stays on a hidden panel's file beside a drawn one.
#[gpui_kit::test]
fn hiding_the_shown_files_panel_keeps_the_bar_unless_another_editor_panel_is_drawn(cx: &mut TestAppContext) {
    let (_guard, folder) = files(&["a.txt", "b.txt"]);
    let app = two_editor_panels(cx, &folder);
    app.select_tab("b.txt", cx);
    app.wait_for_bar(&["b.txt"], cx);
    app.click("kind-editor", cx);
    app.row(1, cx);
    app.wait_until("the second panel hidden", cx, |a, cx| !a.shows(a.numbered("tab", "b.txt", cx), cx));
    app.wait_for_bar(&["a.txt"], cx);

    app.click("kind-editor", cx);
    app.click("panel-list-all", cx);
    app.wait_until("no Editor panel", cx, |a, cx| !a.shows(a.numbered("tab", "a.txt", cx), cx));
    assert_eq!(app.barred(cx), ["a.txt"]);
}

// Breaks (bug): a folder is marked as shown; the bar does not come back.
#[gpui_kit::test]
fn a_shown_file_in_a_collapsed_folder_has_no_bar_until_the_folder_opens(cx: &mut TestAppContext) {
    let (_guard, folder) = files(&["sub/m.txt"]);
    let app = listed(cx, &folder, 1);
    app.click_file("sub", cx);
    app.wait_for_files("sub", cx, |a, cx| a.tree_names(cx).len() == 2);
    app.open_to_stay(&folder.join("sub/m.txt"), cx);
    app.wait_for_bar(&["m.txt"], cx);
    app.click_file("sub", cx);
    app.wait_for_bar(&[], cx);
    assert_eq!(app.barred(cx), Vec::<String>::new());
    app.click_file("sub", cx);
    app.wait_for_bar(&["m.txt"], cx);
}

// Breaks (bug): no sign until the first click.
#[gpui_kit::test]
fn a_kept_layout_brought_back_has_its_bar_with_no_click(cx: &mut TestAppContext) {
    scratch();
    let (_guard, folder) = files(&["a.txt", "b.txt"]);
    let first = open_list(cx, ALL, Some(&folder));
    first.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 2);
    first.open_to_stay(&folder.join("a.txt"), cx);
    first.open_to_stay(&folder.join("b.txt"), cx);
    first.select_tab("sh 1", cx);
    first.pass_time(1, cx);

    let second = open_list(cx, ALL, Some(&folder));
    second.wait_until("the kept tabs", cx, |a, cx| {
        cx.executor().advance_clock(Duration::from_millis(100));
        a.all_tabs(cx).len() == 3
    });
    second.wait_for_bar(&["b.txt"], cx);
    assert!(second.terminal_focused(cx));
}

// Breaks (bug): one shown file for the whole program.
#[gpui_kit::test]
fn the_shown_file_of_another_window_has_no_bar(cx: &mut TestAppContext) {
    let (_guard, folder) = files(&["a.txt"]);
    let first = listed(cx, &folder, 1);
    let second = listed(cx, &folder, 1);
    first.open_to_stay(&folder.join("a.txt"), cx);
    first.wait_for_bar(&["a.txt"], cx);
    assert!(second.barred(cx).is_empty());
}

// Breaks (bug): the sign is lost where the bookmark is kept.
#[gpui_kit::test]
fn the_bar_is_right_in_a_folder_opened_through_a_link(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    write(folder.join("real/a.txt"), "x\n");
    std::os::unix::fs::symlink("real", folder.join("link")).unwrap();
    let app = listed(cx, &folder.join("link"), 1);
    app.open_to_stay(&folder.join("link/a.txt"), cx);
    app.wait_for_bar(&["a.txt"], cx);
}

/// Renames the shown file from the tree's menu; with `hidden`, while its panel is hidden.
fn rename_shown(cx: &mut TestAppContext, name: &str, renamed: &str, text: &str, hidden: bool) {
    scratch();
    let (_guard, folder) = dir();
    write(folder.join(name), text);
    let app = listed(cx, &folder, 1);
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.open_to_stay(&folder.join(name), cx);
    app.wait_for_bar(&[name], cx);
    if hidden {
        app.hide_editor(name, cx);
        app.settle_shown(cx);
    }
    app.use_row_menu(name, "Rename...", cx);
    app.name_bar(renamed, cx);
    app.wait_for_files("the rename", cx, |a, cx| a.tree_names(cx) == [renamed]);
    app.wait_for_bar(&[renamed], cx);
}

// Breaks (bug): a renamed shown file loses the bar.
#[gpui_kit::test]
fn the_bar_follows_a_rename(cx: &mut TestAppContext) {
    rename_shown(cx, "a.txt", "c.txt", "x\n", false);
}

// Breaks (bug): the Editor does not tell a rename while nothing of it is drawn.
#[gpui_kit::test]
fn the_bar_follows_a_rename_of_a_text_file_whose_panel_is_hidden(cx: &mut TestAppContext) {
    rename_shown(cx, "a.txt", "c.txt", "x\n", true);
}

// Breaks (bug): the Editor does not tell a picture's rename while nothing of it is drawn.
#[gpui_kit::test]
fn the_bar_follows_a_rename_of_a_picture_whose_panel_is_hidden(cx: &mut TestAppContext) {
    rename_shown(cx, "a.ppm", "c.ppm", "P6\n1 1\n255\nabc", true);
}

// Breaks (bug): the header's button leaves the tree where it is, or gives the terminal or the text the keys; or it acts
// with no file of this folder on screen: none opened, the Editor hidden, a file from elsewhere.
#[gpui_kit::test]
fn the_headers_button_takes_the_user_to_the_row_of_the_file_on_screen(cx: &mut TestAppContext) {
    let (_guard, folder) = files(&["a.txt"]);
    std::fs::create_dir(folder.join("sub")).unwrap();
    write(folder.join("sub").join("deep.txt"), "x\n");
    let (_elsewhere, other) = files(&["other.txt"]);
    let app = listed(cx, &folder, 2);
    app.click("locate-file", cx);
    assert!(app.selected(cx).is_none() && !app.tree_has_focus(cx), "no file is open");

    app.open_to_stay(&folder.join("sub").join("deep.txt"), cx);
    app.wait_for_editor_text("x\n", cx);
    app.settle_shown(cx);
    app.click_text(cx);
    assert!(!app.tree_has_focus(cx));
    app.click("locate-file", cx);
    app.wait_until("the row", cx, |a, cx| a.selected(cx).as_deref() == Some("deep.txt"));
    assert!(app.tree_has_focus(cx));
    assert_eq!(app.tree_names(cx), ["sub", "deep.txt", "a.txt"]);

    app.type_key("home", None, cx);
    app.hide_editor("deep.txt", cx);
    app.settle_shown(cx);
    app.click("locate-file", cx);
    assert_eq!(app.selected(cx).as_deref(), Some("sub"), "no file is on screen");

    app.open_to_stay(&other.join("other.txt"), cx);
    app.settle_shown(cx);
    app.click("locate-file", cx);
    assert_eq!(app.selected(cx).as_deref(), Some("sub"), "the file is not in this folder");
}
