//! Pick in Tree: from the page of Settings to the tree, a click per entry, and back with Done.

use ::frame::test_support::{open_settings, settings_side};

use super::kept::window;
use super::*;

struct Picked {
    app: Fixture,
    home: tempfile::TempDir,
    folder: PathBuf,
    _guard: tempfile::TempDir,
}

fn lines(file: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    text.lines().filter(|line| !line.starts_with('#') && !line.starts_with("format")).map(str::to_string).collect()
}

impl Picked {
    fn open(cx: &mut TestAppContext) -> Self {
        let (_guard, folder) = dir();
        for name in [".git", ".side", "docs/old", "target"] {
            std::fs::create_dir_all(folder.join(name)).unwrap();
        }
        std::fs::write(folder.join("a.txt"), "").unwrap();
        let home = tempfile::tempdir().unwrap();
        let app = window(cx, home.path(), &folder);
        app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx) == ["docs", "target", "a.txt"]);
        Self { app, home, folder, _guard }
    }

    fn click(&self, id: &'static str, cx: &mut TestAppContext) {
        self.app.click(id, cx);
        self.app.frame(cx);
    }

    fn start(&self, side: &'static str, cx: &mut TestAppContext) {
        cx.update_window(self.app.window.into(), |_, window, cx| open_settings(window, cx)).unwrap();
        self.app.frame(cx);
        self.click("settings-nav-page-file-tree", cx);
        self.click(side, cx);
        self.click("tree-list-pick", cx);
        cx.run_until_parked();
        self.app.frame(cx);
        assert!(self.app.shows("pick-header", cx) && !self.app.shows("settings-header", cx));
    }

    /// The chosen side of the page File Tree; none: Settings is closed.
    fn side(&self, cx: &mut TestAppContext) -> Option<String> {
        self.app.frame(cx);
        if !self.app.shows("tree-page", cx) {
            return None;
        }
        let sides = cx.update_window(self.app.window.into(), |_, window, cx| settings_side(window, cx)).unwrap();
        sides.into_iter().find(|side| side.contains(" | on"))
    }

    fn wait(&self, file: PathBuf, has: &str, cx: &mut TestAppContext) {
        self.app.wait_for_files("the list", cx, |_, _| lines(&file).iter().any(|line| line == has));
    }

    fn names(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.app.tree_names(cx)
    }

    /// The line about the last click.
    fn said(&self, cx: &mut TestAppContext) -> Option<String> {
        cx.update(|cx| self.app.tree_view(cx)?.read(cx).hidden_line_text(cx))
    }
}

// Breaks (bug): the picker leaves hidden entries out, a click opens a folder or a file instead of hiding it, a second one does not
// take it back, or Done forgets the eye or the side.
#[gpui_kit::test]
fn clicks_in_the_tree_fill_the_projects_list_and_done_comes_back(cx: &mut TestAppContext) {
    let picked = Picked::open(cx);
    let app = &picked.app;
    picked.start("settings-side-project", cx);
    assert_eq!(picked.names(cx), [".git", ".side", "docs", "target", "a.txt"]);
    assert!(app.tree_has_focus(cx));

    app.select_row("docs", cx);
    app.select_row("a.txt", cx);
    picked.wait(picked.folder.join(".side/hidden"), "hide = /docs", cx);
    picked.wait(picked.folder.join(".side/hidden"), "hide = /a.txt", cx);
    assert_eq!(picked.names(cx), [".git", ".side", "docs", "target", "a.txt"], "all stay in sight");
    // Two clicks at one place are a double click.
    app.keys("space", cx);
    app.frame(cx);

    picked.click("pick-done", cx);
    assert!(picked.side(cx).is_some_and(|side| side.starts_with("Project: ")));
    assert!(!app.shows("pick-header", cx));
    assert_eq!(picked.names(cx), ["target", "a.txt"]);
    app.wait_for_files("the list", cx, |_, _| lines(&picked.folder.join(".side/hidden")) == ["hide = /docs"]);
}

// Breaks (bug): a pick at Global makes a rule of the name alone or lands in the project's list; a name rule cannot be passed
// by at one place; Escape leaves the user without Settings.
#[gpui_kit::test]
fn at_global_the_path_goes_on_the_list_and_escape_is_done(cx: &mut TestAppContext) {
    let picked = Picked::open(cx);
    let app = &picked.app;
    picked.start("settings-side-global", cx);
    let at = app.row_point("docs", 25., cx);
    app.left_at(at, cx);
    app.wait_for_files("the folder", cx, |a, cx| a.tree_names(cx).iter().any(|name| name == "old"));
    app.select_row("old", cx);
    assert_eq!(picked.said(cx).as_deref(), Some("“docs/old” is hidden in every project."));
    app.select_row(".git", cx);
    app.keys("escape", cx);
    cx.run_until_parked();
    assert_eq!(picked.side(cx).as_deref(), Some("Global | on"));
    assert_eq!(picked.names(cx), [".git", "docs", "target", "a.txt"]);
    let global = picked.home.path().join(".simple-ide/hidden");
    picked.wait(global.clone(), "show = /.git", cx);
    let kept = lines(&global);
    assert!(kept.contains(&"hide = /docs/old".to_string()) && kept.contains(&"hide = .git".to_string()), "{kept:?}");
    assert!(!picked.folder.join(".side/hidden").exists());
}

// Breaks (bug): a folder cannot be opened to pick inside it, what lies in a hidden one can be picked with no effect, or the
// tree's menu and Delete act meanwhile.
#[gpui_kit::test]
fn left_of_its_icon_a_folder_opens_and_the_trees_own_acts_rest(cx: &mut TestAppContext) {
    let picked = Picked::open(cx);
    let app = &picked.app;
    picked.start("settings-side-project", cx);
    let at = app.row_point("docs", 25., cx);
    app.left_at(at, cx);
    app.wait_for_files("the folder", cx, |a, cx| a.tree_names(cx).iter().any(|name| name == "old"));
    assert!(!picked.folder.join(".side/hidden").exists());

    app.select_row("docs", cx);
    picked.wait(picked.folder.join(".side/hidden"), "hide = /docs", cx);
    app.select_row("old", cx);
    assert_eq!(app.row_tooltip("old", cx).as_deref(), Some("Inside a hidden folder."));
    app.keys("shift-f10", cx);
    app.keys("delete", cx);
    app.keys("f2", cx);
    app.frame(cx);
    assert!(!app.menu_is_open(cx) && !app.shows("tree-create", cx));
    assert!(picked.folder.join("docs/old").exists());
    assert_eq!(lines(&picked.folder.join(".side/hidden")), ["hide = /docs"]);
}

// Breaks (bug): Enter on Undo picks the selected row as well, so nothing is taken back.
#[gpui_kit::test]
fn undo_by_key_takes_the_pick_back(cx: &mut TestAppContext) {
    let picked = Picked::open(cx);
    let app = &picked.app;
    picked.start("settings-side-project", cx);
    app.select_row("docs", cx);
    let list = picked.folder.join(".side/hidden");
    picked.wait(list.clone(), "hide = /docs", cx);
    app.keys("tab", cx);
    app.frame(cx);
    // The line's x is the first stop, Undo the next.
    app.keys("tab", cx);
    app.frame(cx);
    assert!(!app.tree_has_focus(cx));
    app.press_enter(cx);
    app.frame(cx);
    app.wait_for_files("the list", cx, |_, _| lines(&list).is_empty());
    assert!(app.tree_has_focus(cx) && !app.shows("tree-hidden-line", cx));
}

// Breaks (bug, data loss): Always Show of a paste that ends during a pick at Global writes the project's list without its rows; or
// the question about a taken name can be answered in the picker.
#[gpui_kit::test]
fn a_paste_that_ends_during_a_global_pick_leaves_the_projects_rows(cx: &mut TestAppContext) {
    let picked = Picked::open(cx);
    let app = &picked.app;
    let list = picked.folder.join(".side/hidden");
    app.use_row_menu("a.txt", "Hide", cx);
    picked.wait(list.clone(), "hide = /a.txt", cx);
    app.use_row_menu("docs", "Copy", cx);
    app.use_root_menu("Paste", cx);
    app.wait_for_files("the question", cx, |a, cx| a.shows("tree-paste-conflict", cx));

    picked.start("settings-side-global", cx);
    assert!(!app.shows("tree-paste-conflict", cx));
    cx.update(|cx| app.tree_view(cx).unwrap().update(cx, |tree, cx| tree.say_made("target/.git", cx)));
    app.frame(cx);
    app.click("tree-hidden-always", cx);
    app.frame(cx);
    picked.wait(list.clone(), "show = /target/.git", cx);
    assert_eq!(lines(&list), ["hide = /a.txt", "show = /target/.git"]);
    picked.click("pick-done", cx);
    assert!(app.shows("tree-paste-conflict", cx), "it is asked again after Done");
}

// Breaks (bug): a click on a name that no list can hold does nothing and does not say why.
#[gpui_kit::test]
fn a_name_that_no_list_can_hold_says_so(cx: &mut TestAppContext) {
    let picked = Picked::open(cx);
    let app = &picked.app;
    // A list trims what it reads, so a space at the end is lost.
    std::fs::write(picked.folder.join("b.txt "), "").unwrap();
    app.wait_for_files("the file", cx, |a, cx| a.tree_names(cx).iter().any(|name| name == "b.txt "));
    for side in ["settings-side-global", "settings-side-project"] {
        picked.start(side, cx);
        assert_eq!(app.row_tooltip("b.txt ", cx).as_deref(), Some("Its name cannot be in a list."), "{side}");
        app.select_row("b.txt ", cx);
        assert!(!app.shows("tree-hidden-line", cx));
        app.keys("escape", cx);
        cx.run_until_parked();
        app.frame(cx);
    }
}
