//! The keys and the focus of the start screen's list. Every key is pressed
//! the way the window receives it (the keymap and the focus decide); what is asserted is what the window then shows
//! or does. The colours are the theme's, as literals: list.sel 0x273555, list.sel.inactive 0x33353a.

use super::projects_list_support::*;
use crate::temp_home::temp_home_env;
use super::*;
use ::frame::test_support::Origin;

const SEL: u32 = 0x273555;
const SEL_INACTIVE: u32 = 0x33353a;

/// Five real folders `proj0`..`proj4` (proj0 the most recent) recorded in a list file; `seen` records what is checked.
struct Five {
    _guard: tempfile::TempDir,
    folders: Vec<PathBuf>,
    check: ::frame::test_support::CheckFolder,
    seen: Seen,
    state: PathBuf,
}

fn five() -> Five {
    let (guard, root) = dir();
    let state = guard.path().join("state");
    let folders: Vec<PathBuf> = (0..5)
        .map(|i| {
            let folder = root.join(format!("proj{i}"));
            std::fs::create_dir(&folder).unwrap();
            folder
        })
        .collect();
    let entries: Vec<(PathBuf, u64)> =
        folders.iter().rev().enumerate().map(|(i, f)| (f.clone(), 1_000 + i as u64)).collect();
    seed(&state, &entries);
    let (seen, check) = recording_check();
    Five { _guard: guard, folders, check, seen, state }
}

impl Five {
    /// A setup that read the list in `run`, the way a window without a folder starts.
    fn projects(&self) -> ProjectsSetup {
        let mut projects = read_setup(&self.state);
        projects.check = self.check.clone();
        projects
    }
}

impl Fixture {
    pub(crate) fn fill(&self, cx: &mut TestAppContext) -> Option<u32> {
        cx.update_window(self.window.into(), |_, window, cx| self.app.read(cx).highlight_fill(window, cx)).unwrap()
    }

    /// One key press with a frame after it.
    fn key(&self, keystroke: &str, cx: &mut TestAppContext) {
        self.keys(keystroke, cx);
        self.frame(cx);
    }
}

// Break (bug): the start screen with rows has the focus on "Open Folder…", or Enter does not open
// the highlighted row (the element does not report "chosen" for Enter as for a click), or the first typed key is lost.
#[gpui_kit::test]
fn with_rows_the_field_has_the_focus_row_1_is_highlighted_and_enter_opens_it(cx: &mut TestAppContext) {
    let five = five();
    let app = open_1280(cx, five.projects());
    assert!(app.field_focused(cx), "the focus is in the search field at the first frame");
    assert!(!app.button_focused(cx));
    assert_eq!(app.highlighted(cx), Some(0));
    assert_eq!(app.fill(cx), Some(SEL), "list.sel while the focus is in the field");

    app.press_enter(cx);
    app.wait_until("the folder of row 1", cx, |a, cx| a.folder(cx).is_some());
    assert_eq!(app.folder(cx), Some(five.folders[0].clone()), "Enter opens the first row, in this window");
    assert!(app.launched.borrow().is_empty(), "no second process");
    // The showing checks every shown path; the choice joins or starts the check of row 1.
    let seen = five.seen.lock().unwrap();
    assert!(seen.contains(&five.folders[0]), "the chosen folder was checked");
    assert!(seen.iter().all(|p| five.folders.contains(p)), "only listed folders: {seen:?}");
}

// Break (bug): the empty list regressed to a focused field (there is none) or Enter on Open Folder… stops opening
// the dialog: a list file that was read and holds no project shows the empty screen.
#[gpui_kit::test]
fn with_no_rows_open_folder_has_the_focus_and_enter_opens_the_dialog(cx: &mut TestAppContext) {
    let (guard, _root) = dir();
    let state = guard.path().join("state");
    let app = open_1280(cx, read_setup(&state));
    assert!(!app.shows("project-search", cx), "the empty screen has no field");
    assert!(app.button_focused(cx));
    app.press_enter(cx);
    assert!(cx.did_prompt_for_paths(), "Enter on the focused button opens the dialog");
}

// Break (bug): the kit's wrap at the ends, or the field's own Up / Down moving the caret (a later key then lands at
// the start of the text), or the focus leaving the field, or the keys reaching only some of the rows.
#[gpui_kit::test]
fn up_and_down_move_the_highlight_over_all_rows_stop_at_the_ends_and_keep_the_focus_in_the_field(
    cx: &mut TestAppContext,
) {
    let five = five();
    let app = open_1280(cx, five.projects());
    app.type_text("pro", cx);
    app.key("up", cx);
    assert_eq!(app.highlighted(cx), Some(0), "no wrap above the first row");
    for want in 1..5 {
        app.key("down", cx);
        assert_eq!(app.highlighted(cx), Some(want));
    }
    app.key("down", cx);
    assert_eq!(app.highlighted(cx), Some(4), "no wrap below the last row");
    app.key("up", cx);
    assert_eq!(app.highlighted(cx), Some(3));
    assert!(app.field_focused(cx), "the focus stays in the field");
    assert!(app.shows("project-fill-3", cx) && !app.shows("project-fill-4", cx), "the fill follows the highlight");
    app.type_text("j", cx);
    assert_eq!(app.search_text(cx), "proj", "the caret did not move: the key was not the field's own");
    assert_eq!(app.highlighted(cx), Some(0), "a changed search highlights the first row again");

    // Over the rows that stay after a search, not over the whole list.
    app.type_text("3", cx);
    assert_eq!(app.project_names(cx), ["proj3"]);
    app.key("down", cx);
    assert_eq!(app.highlighted(cx), Some(0), "one row shown: Down stays on it");
}

// Break (bug): the highlighted row is scrolled out of sight, so Enter opens a row the user cannot see.
#[gpui_kit::test]
fn down_through_many_rows_keeps_the_highlighted_row_in_view(cx: &mut TestAppContext) {
    let (guard, _root) = dir();
    let state = guard.path().join("state");
    seed(&state, &numbered(50));
    let app = open_1280(cx, read_setup(&state));
    for _ in 0..49 {
        app.keys("down", cx);
    }
    app.frame(cx);
    assert_eq!(app.highlighted(cx), Some(49));
    let list = app.edges_of("project-list-box", cx);
    assert!(app.shows("project-row-49", cx), "the last row is drawn");
    let row = app.edges_of("project-row-49", cx);
    assert!(row.1 >= list.1 && row.3 <= list.3, "the highlighted row {row:?} lies inside the box {list:?}");
}

// Break (bug): a changed search (typing, Escape) highlights row 1 without scrolling to it, so Enter opens a row that
// is out of sight.
#[gpui_kit::test]
fn typing_and_escape_after_scrolling_down_show_the_highlighted_first_row(cx: &mut TestAppContext) {
    let (guard, _root) = dir();
    let state = guard.path().join("state");
    seed(&state, &numbered(50));
    let app = open_1280(cx, read_setup(&state));
    for _ in 0..49 {
        app.keys("down", cx);
    }
    app.frame(cx);
    app.type_text("p", cx);
    app.frame(cx);
    assert_eq!(app.highlighted(cx), Some(0));
    let list = app.edges_of("project-list-box", cx);
    assert!(app.shows("project-row-0", cx), "row 1 is drawn after typing");
    let row = app.edges_of("project-row-0", cx);
    assert!(row.1 >= list.1 && row.3 <= list.3, "after typing row 1 {row:?} lies inside the box {list:?}");

    for _ in 0..49 {
        app.keys("down", cx);
    }
    app.key("escape", cx);
    assert_eq!(app.highlighted(cx), Some(0));
    assert!(app.shows("project-row-0", cx), "row 1 is drawn after Escape");
    let row = app.edges_of("project-row-0", cx);
    assert!(row.1 >= list.1 && row.3 <= list.3, "after Escape row 1 {row:?} lies inside the box {list:?}");
}

// Break (bug): Enter opens something with no row shown, or the kit's secondary confirm (Ctrl+Enter) opens the
// highlighted project: there is no second action.
#[gpui_kit::test]
fn enter_with_no_row_shown_and_ctrl_enter_open_nothing(cx: &mut TestAppContext) {
    let five = five();
    let app = open_1280(cx, five.projects());
    app.wait_until("the showing's checks", cx, |_, _| five.seen.lock().unwrap().len() == 5);
    app.settle(cx);
    let showing = five.seen.lock().unwrap().clone();
    app.type_text("zzz", cx);
    app.frame(cx);
    assert!(app.projects(cx).is_empty());
    app.press_enter(cx);
    app.settle(cx);
    assert_eq!(app.folder(cx), None);
    assert_eq!(*five.seen.lock().unwrap(), showing, "Enter added no check beyond the showing's");

    app.key("ctrl-enter", cx);
    app.settle(cx);
    assert_eq!(app.folder(cx), None);
    assert_eq!(*five.seen.lock().unwrap(), showing);

    // With a row highlighted Ctrl+Enter still does nothing.
    app.key("escape", cx);
    assert_eq!(app.highlighted(cx), Some(0));
    app.key("ctrl-enter", cx);
    app.settle(cx);
    assert_eq!(app.folder(cx), None, "Ctrl+Enter opens no project");
    assert_eq!(*five.seen.lock().unwrap(), showing, "Ctrl+Enter added no check");
    assert!(app.launched.borrow().is_empty());
}

// Break (bug): Escape is swallowed by the kit (the field keeps its text), or it closes the window / moves the focus
// or does not send the highlight back to the first row.
#[gpui_kit::test]
fn escape_clears_the_field_and_does_nothing_else(cx: &mut TestAppContext) {
    let five = five();
    let app = open_1280(cx, five.projects());
    app.wait_until("the showing's checks", cx, |_, _| five.seen.lock().unwrap().len() == 5);
    app.settle(cx);
    let showing = five.seen.lock().unwrap().clone();
    app.type_text("proj", cx);
    app.key("down", cx);
    app.key("down", cx);
    assert_eq!(app.highlighted(cx), Some(2));
    app.key("escape", cx);
    assert_eq!(app.search_text(cx), "", "Escape clears the field");
    assert_eq!(app.project_names(cx).len(), 5, "the whole list is back");
    assert_eq!(app.highlighted(cx), Some(0), "the highlight returns to the first shown row");
    assert!(app.field_focused(cx));
    assert_eq!(app.folder(cx), None);

    app.key("escape", cx);
    assert_eq!(cx.windows().len(), 1, "Escape on an empty field closes no window");
    assert!(app.field_focused(cx) && app.shows("project-search", cx));
    assert_eq!(app.highlighted(cx), Some(0));
    app.settle(cx);
    assert_eq!(*five.seen.lock().unwrap(), showing, "and checks and opens nothing");
}

// Break (bug): the pill is no longer the next stop after the gear, or it is inserted among the list's stops.
#[gpui_kit::test]
fn with_the_update_pill_shown_it_stays_before_the_list_stops(cx: &mut TestAppContext) {
    use crate::components::updates::update_pill::{installed, publish, setup};
    let (_install_guard, install) = installed();
    publish(&install, "0.3.1");
    let five = five();
    cx.executor().allow_parking();
    let home_root = tempfile::tempdir().unwrap();
    cx.update(|cx| {
        ::frame::test_support::init_with_probe(
            cx, None, simple_ide::COMPONENTS, &Choices::all_on(), crate::frame::test_facts(&[]),
        );
        terminal_component::test_support::use_shell(cx, "/bin/sh");
        terminal_component::test_support::use_env(cx, &temp_home_env(home_root.path()));
    });
    let start: StartInstance = Rc::new(|_| Ok(()));
    let updates = setup(&install, install.binary()).apply(cx);
    let projects = five.projects();
    let mut content = None;
    let window = cx.open_window(size(px(1280.), px(800.)), |window, cx| {
        let app = cx.new(|cx| AppWindow::from_prepared_launch(None, start, updates, projects, window, cx));
        content = Some(app.clone());
        Root::new(app, window, cx)
    });
    cx.run_until_parked();
    let app = Fixture { _home: home_root, window, app: content.unwrap(), launched: Launched::default() };
    app.wait_for_shells(cx);
    app.frame(cx);
    app.wait_for_pill("Update to 0.3.1", cx);
    app.blur(cx);
    app.key("tab", cx);
    assert!(app.shows("focus-settings-gear", cx), "the gear is the first stop");
    app.key("tab", cx);
    assert!(app.shows("focus-update-pill", cx), "then the pill");
    app.key("tab", cx);
    assert!(app.field_focused(cx), "then the field");
    app.key("tab", cx);
    assert!(app.button_focused(cx), "then Open Folder…");
    app.key("shift-tab", cx);
    assert!(app.field_focused(cx));
    app.key("shift-tab", cx);
    assert!(app.shows("focus-update-pill", cx), "Shift+Tab from the field goes to the pill");
}

// Break (bug): the element registers a binding with no key context (an app hotkey, or a key taken from the
// terminal): any binding of the app without a context is a bug, whichever key it is on.
#[gpui_kit::test]
fn every_registered_binding_carries_a_key_context(cx: &mut TestAppContext) {
    let five = five();
    let _app = open_1280(cx, five.projects());
    let bare: Vec<String> = cx.update(|cx| {
        cx.key_bindings()
            .borrow()
            .bindings()
            .filter(|binding| binding.predicate().is_none())
            // The kit's own two (the inspector and Shift+F10); not the element's, and none is a list key.
            .filter(|binding| !["inspector::ToggleInspector", "menu::ShowContextMenu"].contains(&binding.action().name()))
            .map(|binding| format!("{:?} -> {}", binding.keystrokes(), binding.action().name()))
            .collect()
    });
    assert!(bare.is_empty(), "bindings without a key context: {bare:?}");
}

// Break (bug): rows that arrive after the first frame (the list was not read in `run`) take the focus from Open
// Folder…, or the highlight is drawn as the active one, or Tab does not reach the field.
#[gpui_kit::test]
fn late_rows_leave_the_focus_on_open_folder_highlight_inactive_and_tab_reaches_the_field(cx: &mut TestAppContext) {
    let (guard, root) = dir();
    let state = guard.path().join("state");
    seed(&state, &numbered(3));
    let app = open_project_window(
        cx,
        size(px(1280.), px(800.)),
        Some(&root.join("missing")),
        super::projects_support::setup(&state, Origin::ByUser),
    );
    assert!(app.button_focused(cx));
    app.wait_until("the rows", cx, |a, cx| a.shows("project-search", cx));
    assert_eq!(app.project_names(cx).len(), 3);
    assert!(app.button_focused(cx), "the focus stays on Open Folder…");
    assert!(!app.field_focused(cx));
    assert_eq!(app.highlighted(cx), Some(0));
    assert_eq!(app.fill(cx), Some(SEL_INACTIVE), "row 1 is list.sel.inactive");
    // Rows are present, so the remove button is a Tab stop.
    app.key("tab", cx);
    assert_eq!(app.remove_focus(cx), Some(0), "Tab: Open Folder… -> the highlighted row's remove button");
    app.key("tab", cx);
    assert!(app.shows("focus-settings-gear", cx), "round again, the gear");
    app.key("tab", cx);
    assert!(app.field_focused(cx), "Tab reaches the field");
    assert_eq!(app.fill(cx), Some(SEL));
}
