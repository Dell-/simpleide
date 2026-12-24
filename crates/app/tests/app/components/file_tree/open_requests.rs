//! The tree asks to open a file: the requests its gestures send, and its reveal.

use super::*;

use contract::points::{FileOpener, RevealFile};
use contract::{Component, Contributes, FileRequest, Opening, Placement, Point, Ports, Routed, Start, WindowParts};
use gpui_kit::component::IconName;

use crate::frame::test_kind::TKIND;

thread_local! {
    static REQUESTS: RefCell<Vec<FileRequest>> = const { RefCell::new(Vec::new()) };
}

fn record(request: FileRequest, _: &WindowParts, _: Ports, _: Placement, _: &mut gpui_kit::App) {
    REQUESTS.with_borrow_mut(|seen| seen.push(request));
}

const RECORDER: Component = Component {
    id: "recording-opener",
    name: "recording-opener",
    icon: IconName::FolderOpen,
    written_for: contract::VERSION,
    can_run: None,
    keeps: None,
    requires: &[],
    replaces: None,
    contributes: &[Contributes { point: FileOpener::ID, what: "Record file requests" }],
    start: |start: &mut Start| start.contribute::<FileOpener>(FileOpener { kind: "tkind", open: record }),
};

// The window router only calls openers whose item kind is registered.
const WITH_OPENER: &[Component] = &[file_tree_component::COMPONENT, TKIND, RECORDER];
const NO_OPENER: &[Component] = &[file_tree_component::COMPONENT];

fn requests() -> Vec<FileRequest> {
    REQUESTS.with_borrow(Clone::clone)
}

fn forget_requests() {
    REQUESTS.with_borrow_mut(Vec::clear);
}

fn request(path: PathBuf, opening: Opening) -> FileRequest {
    FileRequest { path, at: None, opening }
}

impl Fixture {
    fn row_of(&self, name: &str, cx: &mut TestAppContext) -> usize {
        self.tree_names(cx).iter().position(|n| n == name).unwrap_or_else(|| panic!("no row {name}"))
    }

    fn click_named(&self, name: &str, cx: &mut TestAppContext) {
        let index = self.row_of(name, cx);
        self.tree_row(index, cx);
    }

    fn double_click_named(&self, name: &str, cx: &mut TestAppContext) {
        self.frame(cx);
        let index = self.row_of(name, cx);
        cx.update_window(self.window.into(), |_, window, cx| window.double_click(("row", index), cx)).unwrap();
        cx.run_until_parked();
        self.frame(cx);
    }

    fn focus_tree(&self, cx: &mut TestAppContext) {
        cx.update_window(self.window.into(), |_, window, cx| {
            self.app.read(cx).side_focus().expect("the tree's handle").focus(window, cx);
        })
        .unwrap();
        self.frame(cx);
    }

    fn open_requested(&self, path: PathBuf, cx: &mut TestAppContext) -> Routed {
        let ports = self.ports(cx);
        cx.update(|cx| (ports.open_file)(request(path, Opening::Reveal), cx))
    }
}

/// `src/` (with `main.rs`), `a.txt`, a link to a file, a link to a folder and a broken link.
fn sample() -> (tempfile::TempDir, PathBuf) {
    let (guard, folder) = dir();
    std::fs::create_dir(folder.join("src")).unwrap();
    std::fs::write(folder.join("src").join("main.rs"), "").unwrap();
    std::fs::write(folder.join("a.txt"), "").unwrap();
    std::os::unix::fs::symlink("a.txt", folder.join("to-file")).unwrap();
    std::os::unix::fs::symlink("src", folder.join("to-dir")).unwrap();
    std::os::unix::fs::symlink("gone.txt", folder.join("broken")).unwrap();
    (guard, folder)
}

fn opened(cx: &mut TestAppContext, list: &'static [Component], folder: &Path) -> Fixture {
    forget_requests();
    let app = open_list(cx, list, Some(folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() >= 2);
    app
}

// Breaks (bug): with no opener a click on a file does something visible, or the router answers `Nowhere` (the
// tree contributes no `RevealFile`), or a gesture panics.
#[gpui_kit::test]
fn with_no_opener_a_file_is_only_selected_and_the_request_goes_to_the_tree(cx: &mut TestAppContext) {
    let (_guard, folder) = sample();
    let app = opened(cx, NO_OPENER, &folder);
    let names = app.tree_names(cx);
    let panels = app.list(cx);
    app.click_named("a.txt", cx);
    assert_eq!(app.selected(cx).as_deref(), Some("a.txt"));
    app.double_click_named("a.txt", cx);
    app.press_key("space", cx);
    app.press_key("enter", cx);
    assert_eq!(app.selected(cx).as_deref(), Some("a.txt"));
    assert_eq!(app.tree_names(cx), names, "nothing expands");
    assert_eq!(app.list(cx), panels, "nothing is added to the work area");
    assert_eq!(app.open_requested(folder.join("a.txt"), cx), Routed::Tree);
}

// Breaks (bug): a relative path (the Editor then opens a file of the process's cwd); a folder row sending a request;
// the click sending nothing, or twice.
#[gpui_kit::test]
fn one_click_on_a_file_sends_one_absolute_preview_request_and_a_folder_sends_none(cx: &mut TestAppContext) {
    let (_guard, folder) = sample();
    let app = opened(cx, WITH_OPENER, &folder);
    app.click_named("a.txt", cx);
    assert_eq!(requests(), [request(folder.join("a.txt"), Opening::Preview)]);
    forget_requests();
    let before = app.tree_names(cx).len();
    app.click_named("src", cx);
    app.wait_for_files("src expands", cx, |a, cx| a.tree_names(cx).len() > before);
    assert_eq!(requests(), []);
}

// Breaks (bug): a double click as one `Keep` only (the preview never shown) or three requests.
#[gpui_kit::test]
fn a_double_click_sends_preview_then_keep(cx: &mut TestAppContext) {
    let (_guard, folder) = sample();
    let app = opened(cx, WITH_OPENER, &folder);
    app.double_click_named("a.txt", cx);
    let path = folder.join("a.txt");
    assert_eq!(requests(), [request(path.clone(), Opening::Preview), request(path, Opening::Keep)]);
}

// Breaks (bug): Enter or Space on a folder opens a request; the tree gives the focus away; a key with no
// selected row sends something.
#[gpui_kit::test]
fn space_previews_and_enter_keeps_the_selected_file_and_the_tree_keeps_the_focus(cx: &mut TestAppContext) {
    let (_guard, folder) = sample();
    let app = opened(cx, WITH_OPENER, &folder);
    app.focus_tree(cx);
    app.press_key("space", cx);
    app.press_key("enter", cx);
    assert_eq!(requests(), [], "no row is selected");
    app.click_named("a.txt", cx);
    forget_requests();
    let path = folder.join("a.txt");
    app.press_key("space", cx);
    assert_eq!(requests(), [request(path.clone(), Opening::Preview)]);
    app.press_key("enter", cx);
    assert_eq!(requests(), [request(path.clone(), Opening::Preview), request(path, Opening::Keep)]);
    assert!(app.tree_has_focus(cx));
    forget_requests();
    let before = app.tree_names(cx).len();
    app.click_named("src", cx);
    app.wait_for_files("src expands", cx, |a, cx| a.tree_names(cx).len() > before);
    app.press_key("enter", cx);
    assert_eq!(app.tree_names(cx).len(), before, "Enter collapses the folder");
    app.press_key("space", cx);
    assert_eq!(app.tree_names(cx).len(), before + 1, "Space expands it again");
    assert_eq!(requests(), []);
    assert!(app.tree_has_focus(cx));
}

// Breaks (bug): a request for a directory (a link to a folder), for a broken link, or none for a link to a file.
#[gpui_kit::test]
fn a_link_to_a_file_sends_a_request_and_a_link_to_a_folder_or_a_broken_link_sends_none(cx: &mut TestAppContext) {
    let (_guard, folder) = sample();
    let app = opened(cx, WITH_OPENER, &folder);
    app.click_named("to-file", cx);
    assert_eq!(requests(), [request(folder.join("to-file"), Opening::Preview)]);
    forget_requests();
    app.click_named("to-dir", cx);
    app.click_named("broken", cx);
    app.press_key("enter", cx);
    assert_eq!(requests(), []);
}

// Breaks (bug): a request for an unreadable folder's message row.
#[gpui_kit::test]
fn the_message_row_of_an_unreadable_folder_sends_no_request(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt;
    let (_guard, folder) = dir();
    std::fs::create_dir(folder.join("locked")).unwrap();
    std::fs::set_permissions(folder.join("locked"), std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read_dir(folder.join("locked")).is_ok() {
        eprintln!("SKIPPED: the user ignores file modes (root)");
        return;
    }
    forget_requests();
    let app = open_list(cx, WITH_OPENER, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx) == ["locked"]);
    app.tree_row(0, cx);
    app.wait_for_files("message", cx, |a, cx| a.tree(cx, TreeView::lines).len() == 2);
    app.tree_row(1, cx);
    app.press_key("enter", cx);
    assert_eq!(requests(), []);
    std::fs::set_permissions(folder.join("locked"), std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// `a/b/c/z.txt` with thirty files beside it, so that the row is far below the first screen.
fn deep() -> (tempfile::TempDir, PathBuf) {
    let (guard, folder) = dir();
    let c = folder.join("a").join("b").join("c");
    std::fs::create_dir_all(&c).unwrap();
    for n in 0..30 {
        std::fs::write(c.join(format!("f{n:02}.txt")), "").unwrap();
    }
    std::fs::write(c.join("z.txt"), "").unwrap();
    std::fs::write(folder.join("top.txt"), "").unwrap();
    (guard, folder)
}

// Breaks (bug): a reveal that selects the wrong row, expands the whole tree, does not scroll, or leaves the folders
// closed.
#[gpui_kit::test]
fn revealing_a_deep_file_expands_its_folders_selects_it_and_scrolls_it_in(cx: &mut TestAppContext) {
    let (_guard, folder) = deep();
    let app = opened(cx, NO_OPENER, &folder);
    let target = folder.join("a").join("b").join("c").join("z.txt");
    assert_eq!(app.open_requested(target, cx), Routed::Tree);
    app.wait_for_files("revealed", cx, |a, cx| a.selected(cx).as_deref() == Some("z.txt"));
    let names = app.tree_names(cx);
    assert_eq!(&names[..4], ["a", "b", "c", "f00.txt"], "the three folders are open");
    assert_eq!(names.len(), 3 + 31 + 1, "nothing else expands");
    assert!(app.tree(cx, TreeView::is_scrolled), "the row is scrolled into view");
}

// Breaks (bug): a reveal of a folder path that does not select and expand the folder.
#[gpui_kit::test]
fn revealing_a_folder_selects_and_expands_it(cx: &mut TestAppContext) {
    let (_guard, folder) = deep();
    let app = opened(cx, NO_OPENER, &folder);
    app.open_requested(folder.join("a").join("b"), cx);
    app.wait_for_files("revealed", cx, |a, cx| a.selected(cx).as_deref() == Some("b"));
    assert_eq!(app.tree_names(cx), ["a", "b", "c", "top.txt"]);
}

// Breaks (bug): a path outside the folder, or one with `..` that leaves it, moving the selection or listing anything.
#[gpui_kit::test]
fn a_path_outside_the_folder_changes_nothing(cx: &mut TestAppContext) {
    let (_guard, folder) = deep();
    let app = opened(cx, NO_OPENER, &folder);
    app.click_named("top.txt", cx);
    let (names, loads) = (app.tree_names(cx), app.tree(cx, TreeView::loads));
    let reveal = cx.update(|cx| app.app.read(cx).ports().contributions.of::<RevealFile>()[0]);
    let parts = cx.update(|cx| app.app.read(cx).parts().clone());
    let outside = [
        PathBuf::from("/etc/passwd"),
        folder.join("a").join("..").join("..").join("elsewhere"),
        folder.join("..").join("a").join("b"),
    ];
    for path in outside {
        assert_eq!(app.open_requested(path.clone(), cx), Routed::Nowhere);
        cx.update(|cx| reveal(&path, &parts, cx));
        cx.run_until_parked();
        app.frame(cx);
    }
    assert_eq!(app.selected(cx).as_deref(), Some("top.txt"));
    assert_eq!((app.tree_names(cx), app.tree(cx, TreeView::loads)), (names, loads));
}

// Breaks: a reveal that still waits takes the tree back from the user: it moves the selection from the row they
// clicked or went to by a key, and opens folders for a file they no longer look for.
#[gpui_kit::test]
fn the_users_own_click_or_key_ends_a_waiting_reveal(cx: &mut TestAppContext) {
    // With no opener the click's own request comes back to the tree as a reveal.
    for (gesture, components) in [("click", WITH_OPENER), ("click", NO_OPENER), ("key", NO_OPENER)] {
        let (_guard, folder) = deep();
        let app = opened(cx, components, &folder);
        app.focus_tree(cx);
        let reveal = cx.update(|cx| app.app.read(cx).ports().contributions.of::<RevealFile>()[0]);
        let parts = cx.update(|cx| app.app.read(cx).parts().clone());
        cx.update(|cx| reveal(&folder.join("a").join("b").join("c").join("z.txt"), &parts, cx));
        if gesture == "click" {
            let row = app.row_of("top.txt", cx);
            cx.update_window(app.window.into(), |_, window, cx| window.click(("row", row), cx)).unwrap();
        } else {
            app.press_key("end", cx);
        }
        cx.run_until_parked();
        app.frame(cx);
        assert_eq!(app.selected(cx).as_deref(), Some("top.txt"), "{gesture}");
        assert_eq!(app.tree_names(cx), ["a", "b", "top.txt"], "{gesture}: only the folder already asked for opens");
    }
}

// Breaks (bug): a request while a folder is still being listed starts a second listing of it, or is lost.
#[gpui_kit::test]
fn a_reveal_asked_while_a_folder_loads_finishes_without_a_second_listing(cx: &mut TestAppContext) {
    let (_guard, folder) = deep();
    let app = opened(cx, NO_OPENER, &folder);
    let c = folder.join("a").join("b").join("c");
    cx.update(|cx| {
        let ports = app.app.read(cx).ports();
        (ports.open_file)(request(c.join("f01.txt"), Opening::Reveal), cx);
        (ports.open_file)(request(c.join("z.txt"), Opening::Reveal), cx);
    });
    app.wait_for_files("revealed", cx, |a, cx| a.selected(cx).as_deref() == Some("z.txt"));
    assert_eq!(app.tree(cx, TreeView::loads), 4, "the open folder, a, b and c: one listing each");
}
