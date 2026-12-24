//! Which file and selection the Editor tells its listeners (`ShownFile`).

use contract::{Component, Contributes, Point};
use editor_points::{LONGEST_TEXT, Place, Selection, Shown, ShownFile, ShownState};

use super::*;

thread_local! {
    static TOLD: RefCell<Vec<ShownState>> = const { RefCell::new(Vec::new()) };
}

const LISTENER: Component = Component {
    id: "listener",
    name: "Listener",
    contributes: &[Contributes { point: ShownFile::ID, what: "Test listener" }],
    start: |start| {
        start.contribute::<ShownFile>(|_, _| Rc::new(|state, _| TOLD.with_borrow_mut(|told| told.push(state.clone()))));
    },
    ..editor_component::COMPONENT
};

pub(super) const COMPONENTS: &[Component] = &[file_tree_component::COMPONENT, editor_component::COMPONENT, LISTENER];

/// What was told since the last call, once all came to rest.
pub(super) fn told(app: &Fixture, cx: &mut TestAppContext) -> Vec<ShownState> {
    app.frame(cx);
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    TOLD.take()
}

fn selected(path: &Path, start: (u32, u32), end: (u32, u32), text: &str) -> ShownState {
    let place = |(line, character)| Place { line, character };
    let selection = Selection { start: place(start), end: place(end), text: Some(text.into()) };
    ShownState::OnScreen(Shown { path: path.to_path_buf(), selection: Some(selection), focused: true })
}

pub(super) fn file(path: &Path, focused: bool) -> ShownState {
    ShownState::OnScreen(Shown { path: path.to_path_buf(), selection: None, focused })
}

// Breaks (bug): the chat gets the file of another tab: a preview, which has no focus, is not told, or a tab gone back
// to, or the last one stays told after its close, or a hidden Editor's selection is told, or its file is forgotten or
// keeps its old name. Or a wrong selection: places not in
// UTF-16, a text not the unsaved one, a drag told at every step, a move of the cursor told at all.
#[gpui_kit::test]
fn the_listener_hears_the_file_and_the_selection_the_user_works_with(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let (a, b) = (folder.join("a.txt"), folder.join("b.txt"));
    std::fs::write(&a, "😀 one\ntwo\n").unwrap();
    std::fs::write(&b, "second\n").unwrap();
    let app = open_list(cx, COMPONENTS, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 2);
    TOLD.take();

    app.open_file(a.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("😀 one\ntwo\n", cx);
    assert_eq!(told(&app, cx), [file(&a, true)], "a file");
    app.type_key("right", None, cx);
    assert_eq!(told(&app, cx), [], "a move of the cursor");
    app.type_key("x", Some("x"), cx);
    for key in ["shift-right", "shift-right", "shift-down"] {
        app.type_key(key, None, cx);
    }
    let selection = selected(&a, (0, 3), (1, 3), " one\ntwo");
    assert_eq!(told(&app, cx), std::slice::from_ref(&selection), "a selection, once it rests");

    app.open_file(b.to_str().unwrap(), Opening::Preview, cx);
    app.wait_for_editor_text("second\n", cx);
    assert_eq!(told(&app, cx), [file(&b, false)], "a preview beside the tab with the focus");
    app.open_file(a.to_str().unwrap(), Opening::Keep, cx);
    app.wait_until("the first tab", cx, |app, cx| app.active_tab(cx).as_deref() == Some("a.txt"));
    assert_eq!(told(&app, cx), std::slice::from_ref(&selection), "the tab gone back to");

    for _ in 0..2 {
        app.click("kind-editor", cx);
        assert_eq!(app.editor_icon(cx), KindState::Hidden, "precondition");
        assert_eq!(told(&app, cx), [ShownState::Hidden(a.clone())], "the Editor hidden");
        app.click("kind-editor", cx);
        assert_eq!(told(&app, cx), std::slice::from_ref(&selection), "the Editor shown again");
    }

    let c = folder.join("c.txt");
    app.click("kind-editor", cx);
    assert_eq!(told(&app, cx), [ShownState::Hidden(a.clone())], "hidden before the rename");
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.use_row_menu("a.txt", "Rename...", cx);
    app.name_bar("c.txt", cx);
    app.wait_for_files("the rename", cx, |a, cx| a.tree_names(cx) == ["b.txt", "c.txt"]);
    assert_eq!(told(&app, cx), [ShownState::Hidden(c.clone())], "renamed while hidden");
    app.click("kind-editor", cx);
    let shown = told(&app, cx);
    let [ShownState::OnScreen(shown)] = shown.as_slice() else { panic!("shown again after the rename: {shown:?}") };
    assert_eq!(shown.path, c);

    app.close_tab("c.txt", cx);
    app.click("close-confirm-discard", cx);
    app.close_tab("b.txt", cx);
    assert_eq!(told(&app, cx).last(), Some(&ShownState::Nothing), "the last tab closed");
}

// Breaks (bug): a tab closed while its panel is hidden stays the hidden file for ever.
#[gpui_kit::test]
fn a_file_closed_while_the_editor_is_hidden_is_told_no_more(cx: &mut TestAppContext) {
    let ((_guard, folder), (_other, other)) = (dir(), dir());
    let path = folder.join("a.txt");
    std::fs::write(&path, "one\n").unwrap();
    let app = open_list(cx, COMPONENTS, Some(&folder));
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("one\n", cx);
    // Only a window whose folder is gone takes another one in its own place, and that ends its tabs.
    std::fs::rename(&folder, folder.with_extension("moved")).unwrap();
    app.wait_for_files("gone", cx, |a, cx| a.is_gone(cx));
    // The tab hears of it on its own, and has no question before.
    app.wait_until("the deleted mark", cx, |app, cx| app.first_strip(cx).tabs[0].strike);
    told(&app, cx);
    app.click("kind-editor", cx);
    assert_eq!(told(&app, cx), [ShownState::Hidden(path)], "precondition");

    app.click("open-folder-gone", cx);
    app.choose(&other, cx);
    // The deleted file's text counts as unsaved.
    app.click("close-dialog-discard", cx);
    assert_eq!(told(&app, cx).last(), Some(&ShownState::Nothing));
    std::fs::rename(folder.with_extension("moved"), &folder).unwrap();
}

// Breaks (bug): Ctrl+A in a big file copies all of it on the UI thread each time the selection rests.
#[gpui_kit::test]
fn a_selection_over_the_limit_is_told_without_its_text(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let path = folder.join("a.txt");
    let lines = LONGEST_TEXT as u32 / 2;
    let text = "x\n".repeat(lines as usize);
    std::fs::write(&path, &text).unwrap();
    let app = open_list(cx, COMPONENTS, Some(&folder));
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text(&text, cx);
    TOLD.take();
    app.type_key("ctrl-a", None, cx);
    assert_eq!(told(&app, cx), [selected(&path, (0, 0), (lines, 0), &text)], "at the limit");
    app.type_key("ctrl-end", None, cx);
    app.type_key("y", Some("y"), cx);
    app.type_key("ctrl-a", None, cx);
    let mut over = selected(&path, (0, 0), (lines, 1), "");
    let ShownState::OnScreen(shown) = &mut over else { unreachable!() };
    shown.selection.as_mut().unwrap().text = None;
    assert_eq!(told(&app, cx), [over], "one byte over it");
}
