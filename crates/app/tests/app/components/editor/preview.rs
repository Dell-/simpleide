//! Preview tabs, equal file names, one tab per file, reads that outlive what asked for them.

use contract::FileRequest;
use gpui_kit::{Modifiers, VisualTestContext, point, px};

use super::*;

impl Fixture {
    pub(crate) fn preview_labels(&self, cx: &mut TestAppContext) -> Vec<String> {
        cx.update(|cx| self.app.read(cx).preview_tabs(cx))
    }

    fn row_named(&self, name: &str, cx: &mut TestAppContext) -> usize {
        self.tree_names(cx).iter().position(|n| n == name).unwrap_or_else(|| panic!("no row {name}"))
    }

    pub(crate) fn click_file(&self, name: &str, cx: &mut TestAppContext) {
        self.tree_row(self.row_named(name, cx), cx);
    }

    pub(crate) fn double_click_file(&self, name: &str, cx: &mut TestAppContext) {
        let row = self.row_named(name, cx);
        cx.update_window(self.window.into(), |_, window, cx| window.double_click(("row", row), cx)).unwrap();
        cx.run_until_parked();
        self.frame(cx);
    }

    fn wait_for_tabs(&self, tabs: &[&str], cx: &mut TestAppContext) {
        self.wait_until(&format!("the tabs {tabs:?}"), cx, |app, cx| app.tabs(cx) == tabs);
    }

    /// A click in the middle of the Editor's panel: the keys then go to its text.
    pub(crate) fn click_text(&self, cx: &mut TestAppContext) {
        let panel = self.panels(cx).iter().find(|p| !p.tabs.iter().any(|t| t.starts_with("sh "))).unwrap().id;
        let (x, y, w, h) = self.panel_rect(panel, cx);
        let mut window = VisualTestContext::from_window(self.window.into(), cx);
        window.simulate_click(point(px(x + w / 2.), px(y + h / 2.)), Modifiers::default());
        cx.run_until_parked();
        self.frame(cx);
    }

    fn descriptions(&self, cx: &mut TestAppContext) -> Vec<Option<String>> {
        self.first_strip(cx).tabs.into_iter().map(|tab| tab.description.map(|text| text.text)).collect()
    }

    /// Asks for files without letting anything run in between, so that their reads are in flight together.
    fn request_together(&self, requests: &[(&Path, Opening)], cx: &mut TestAppContext) {
        let ports = self.ports(cx);
        cx.update(|cx| {
            for (path, opening) in requests {
                (ports.open_file)(FileRequest { path: path.to_path_buf(), at: None, opening: *opening }, cx);
            }
        });
    }

    pub(super) fn switch_to(&self, folder: &Path, cx: &mut TestAppContext) {
        let folder = folder.to_path_buf();
        cx.update(|cx| {
            self.app.update(cx, |window, cx| window.open_checked(folder, ::frame::test_support::Origin::ByUser, cx))
        });
    }
}

fn files(names: &[&str]) -> (tempfile::TempDir, PathBuf) {
    let (guard, folder) = dir();
    for name in names {
        let path = folder.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, format!("{name}\n")).unwrap();
    }
    (guard, folder)
}

// Breaks (bug): every click in the tree leaves one more tab; a double click does not keep the preview; a click on an
// open ordinary tab turns it into a preview or doubles it; pictures stay out of the preview tab.
#[gpui_kit::test]
fn a_click_shows_a_file_in_the_one_preview_tab_and_a_double_click_keeps_it(cx: &mut TestAppContext) {
    let (_guard, folder) = files(&["a.txt", "b.txt", "c.txt"]);
    std::fs::write(folder.join("p.ppm"), b"P6\n1 1\n255\nabc").unwrap();
    let app = opened(cx, &folder);

    app.click_file("a.txt", cx);
    app.wait_for_editor_text("a.txt\n", cx);
    assert_eq!(app.preview_labels(cx), ["a.txt"]);
    app.click_file("b.txt", cx);
    app.wait_for_editor_text("b.txt\n", cx);
    assert_eq!((app.tabs(cx), app.preview_labels(cx)), (vec!["b.txt".to_string()], vec!["b.txt".to_string()]));

    app.double_click_file("b.txt", cx);
    app.wait_until("b.txt to be kept", cx, |app, cx| app.preview_labels(cx).is_empty());
    app.click_file("p.ppm", cx);
    app.wait_for_tabs(&["p.ppm", "b.txt"], cx);
    assert_eq!(app.preview_labels(cx), ["p.ppm"]);
    app.click_file("c.txt", cx);
    app.wait_for_tabs(&["c.txt", "b.txt"], cx);

    app.click_file("b.txt", cx);
    app.wait_until("b.txt to be active", cx, |app, cx| app.active_tab(cx).as_deref() == Some("b.txt"));
    assert_eq!(app.preview_labels(cx), ["c.txt"], "an ordinary tab stays ordinary");

    // What another part asks for with `Reveal` is an ordinary tab, also when it was the preview.
    app.open_file(folder.join("c.txt").to_str().unwrap(), Opening::Reveal, cx);
    app.wait_until("c.txt to be kept", cx, |app, cx| app.preview_labels(cx).is_empty());
    assert_eq!(app.tabs(cx), ["c.txt", "b.txt"]);
}

// Breaks (bug, data loss): a preview tab with edits, or of a file deleted on disk, is replaced by the next click.
#[gpui_kit::test]
fn a_preview_that_was_edited_or_deleted_is_not_replaced(cx: &mut TestAppContext) {
    let (_guard, folder) = files(&["a.txt", "b.txt", "c.txt"]);
    let app = opened(cx, &folder);
    app.click_file("a.txt", cx);
    app.wait_for_editor_text("a.txt\n", cx);
    app.click_text(cx);
    app.type_key("x", Some("x"), cx);
    assert!(app.preview_labels(cx).is_empty(), "the first edit keeps the tab");
    assert!(app.first_tab_has_dot(cx));
    app.type_key("ctrl-z", None, cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("a.txt\n"), "precondition: nothing is unsaved any more");

    app.click_file("b.txt", cx);
    app.wait_for_tabs(&["b.txt", "a.txt"], cx);
    assert_eq!(app.preview_labels(cx), ["b.txt"]);

    app.wait_for_editor_text("b.txt\n", cx);
    std::fs::remove_file(folder.join("b.txt")).unwrap();
    app.wait_until("the deleted mark", cx, |app, cx| app.first_strip(cx).tabs[0].strike);
    app.click_file("c.txt", cx);
    app.wait_for_tabs(&["c.txt", "b.txt", "a.txt"], cx);
    assert_eq!(app.preview_labels(cx), ["c.txt"]);
}

// Breaks (bug, data loss): a preview picture whose file was deleted, which is only in the tab, goes with the next click.
#[gpui_kit::test]
fn a_preview_picture_whose_file_was_deleted_is_not_replaced(cx: &mut TestAppContext) {
    let (_guard, folder) = files(&["a.txt"]);
    let picture = folder.join("logo.ppm");
    std::fs::write(&picture, b"P6\n1 1\n255\nabc").unwrap();
    let app = opened(cx, &folder);
    app.click_file("logo.ppm", cx);
    app.wait_for_tabs(&["logo.ppm"], cx);
    assert_eq!(app.preview_labels(cx), ["logo.ppm"]);

    std::fs::remove_file(&picture).unwrap();
    app.wait_until("the deleted mark", cx, |app, cx| app.first_strip(cx).tabs[0].strike);
    app.click_file("a.txt", cx);
    app.wait_for_tabs(&["a.txt", "logo.ppm"], cx);
    assert_eq!(app.preview_labels(cx), ["a.txt"]);
}

// Breaks (bug): a preview tab that came back with its folder is not kept by an edit, so the next click replaces it.
#[gpui_kit::test]
fn an_edit_keeps_a_preview_that_came_back_with_its_folder(cx: &mut TestAppContext) {
    crate::scratch_env::scratch();
    let (_guard, folder) = files(&["a.txt", "b.txt"]);
    let open = |cx: &mut TestAppContext| crate::frame::open_keeping(cx, TREE_AND_EDITOR, Some(&folder));
    let first = open(cx);
    first.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 2);
    first.click_file("a.txt", cx);
    first.wait_for_tabs(&["a.txt"], cx);
    first.frame(cx);

    let app = open(cx);
    app.wait_until("the kept preview", cx, |app, cx| {
        cx.executor().advance_clock(std::time::Duration::from_millis(100));
        app.preview_labels(cx) == ["a.txt"]
    });
    app.wait_for_editor_text("a.txt\n", cx);
    app.click_text(cx);
    app.type_key("x", Some("x"), cx);
    assert!(app.preview_labels(cx).is_empty(), "the first edit keeps the tab");
    app.type_key("ctrl-s", None, cx);
    app.wait_until("the save", cx, |_, _| std::fs::read(folder.join("a.txt")).unwrap() != b"a.txt\n");
    app.wait_until("the dot to go", cx, |app, cx| !app.first_tab_has_dot(cx));

    app.click_file("b.txt", cx);
    app.wait_for_tabs(&["b.txt", "a.txt"], cx);
}

// Breaks (bug): two tabs named mod.rs cannot be told apart, or keep the folder after only one of them is left.
#[gpui_kit::test]
fn tabs_of_the_same_name_show_the_folder_that_tells_them_apart(cx: &mut TestAppContext) {
    let (_guard, folder) = files(&["src/tree/mod.rs", "tests/mod.rs", "one.rs"]);
    let app = opened(cx, &folder);
    app.open_file(folder.join("src/tree/mod.rs").to_str().unwrap(), Opening::Keep, cx);
    app.open_file(folder.join("tests/mod.rs").to_str().unwrap(), Opening::Keep, cx);
    app.open_file(folder.join("one.rs").to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_tabs(&["mod.rs", "mod.rs", "one.rs"], cx);
    assert_eq!(app.descriptions(cx), [Some("tree".to_string()), Some("tests".to_string()), None]);
    app.close_tab("mod.rs", cx);
    app.wait_until("one mod.rs without a folder", cx, |app, cx| app.descriptions(cx) == [None, None]);
}

// Breaks (bug): the same file through a link or another spelling of its path opens a second tab, whose save
// then finds the file changed; a save through a link replaces the link by a file.
#[gpui_kit::test]
fn a_file_reached_through_a_link_or_another_spelling_has_one_tab(cx: &mut TestAppContext) {
    let (_guard, folder) = files(&["src/a.txt", "src/b.txt"]);
    std::os::unix::fs::symlink("src/a.txt", folder.join("la")).unwrap();
    std::os::unix::fs::symlink("src", folder.join("ld")).unwrap();
    std::os::unix::fs::symlink("src/b.txt", folder.join("lb")).unwrap();
    let app = opened(cx, &folder);
    // A tab shown again takes the keys only in an active window.
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    let open = |name: &str, cx: &mut TestAppContext| {
        app.open_file(folder.join(name).to_str().unwrap(), Opening::Keep, cx);
    };
    open("src/a.txt", cx);
    app.wait_for_editor_text("src/a.txt\n", cx);
    for spelling in ["la", "ld/a.txt", "src/../src/a.txt"] {
        open(spelling, cx);
    }
    assert_eq!(app.tabs(cx), ["a.txt"]);

    open("lb", cx);
    app.wait_for_editor_text("src/b.txt\n", cx);
    open("src/b.txt", cx);
    assert_eq!(app.tabs(cx), ["a.txt", "lb"]);
    app.type_key("x", Some("x"), cx);
    app.type_key("ctrl-s", None, cx);
    app.wait_until("the save", cx, |_, _| std::fs::read(folder.join("src/b.txt")).unwrap() == b"xsrc/b.txt\n");
    assert!(std::fs::symlink_metadata(folder.join("lb")).unwrap().file_type().is_symlink());
}

// Breaks (bug): of two previews read at once, the one asked first lands on top of the one asked last; a slow read takes
// the panel back from the tab the user chose meanwhile.
#[gpui_kit::test]
fn the_preview_asked_for_last_is_the_one_shown(cx: &mut TestAppContext) {
    let (_guard, folder) = files(&["a.txt", "b.txt", "c.txt"]);
    let [a, b, c] = ["a.txt", "b.txt", "c.txt"].map(|name| folder.join(name));
    let app = opened(cx, &folder);
    app.request_together(&[(&a, Opening::Preview), (&b, Opening::Preview)], cx);
    app.wait_for_editor_text("b.txt\n", cx);
    assert_eq!(app.tabs(cx), ["b.txt"]);

    app.open_file(c.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("c.txt\n", cx);
    app.request_together(&[(&a, Opening::Preview), (&c, Opening::Preview)], cx);
    app.wait_for_editor_text("c.txt\n", cx);
    assert_eq!(app.tabs(cx), ["b.txt", "c.txt"]);
}

// Breaks (bug): a read that ends after another project opened puts its file into the new project (with its watch), or
// keeps the new project from opening the same file.
#[gpui_kit::test]
fn a_read_that_outlives_its_project_leaves_nothing_behind(cx: &mut TestAppContext) {
    let (_first, folder) = files(&["a.txt"]);
    let (_second, other) = files(&["b.txt"]);
    let (_outside, outside) = files(&["o.txt"]);
    let app = opened(cx, &folder);

    app.request_together(&[(&folder.join("a.txt"), Opening::Keep), (&outside.join("o.txt"), Opening::Keep)], cx);
    app.switch_to(&other, cx);
    app.request_together(&[(&outside.join("o.txt"), Opening::Keep)], cx);
    app.wait_for_editor_text("o.txt\n", cx);
    app.open_file(other.join("b.txt").to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("b.txt\n", cx);
    assert_eq!(app.tabs(cx), ["o.txt", "b.txt"]);
    let view = cx.update(|cx| app.app.read(cx).active_view(cx)).unwrap().downcast::<TextView>().unwrap();
    let mut watched = cx.update(|cx| view.read(cx).watches().dirs());
    watched.sort();
    let mut expected = [other.clone(), outside.clone()];
    expected.sort();
    assert_eq!(watched, expected, "nothing of the old folder is watched");
}
