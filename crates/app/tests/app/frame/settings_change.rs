//! A row of the page of keyboard shortcuts opened in place: what it waits for, takes and saves.

use std::fs;

use ::frame::test_support::{Origin, open_row_lines, open_settings, settings_lines};
use gpui_kit::{ElementId, Pixels, Point, TestAppContext, VisualTestContext, point, px};
use workbench::shortcuts::System;

use super::process_init::{init_on_once, init_on_once_at, window_only, window_with};
use super::projects_support::setup;
use super::settings_words::KEYED;
use super::shortcuts::{TEXTS, WITH_PROBE, done, press};
use super::*;

pub(super) const WAITING: &str = "Press the new keys…";
pub(super) const STOPS: &str = "Esc stops. A key that Linux keeps for itself does not arrive here.";

/// A window with an open file and Settings over it, as Linux shows it.
pub(super) struct Page {
    _home: tempfile::TempDir,
    _guard: tempfile::TempDir,
    file: PathBuf,
    pub(super) app: Fixture,
}

impl Page {
    pub(super) fn new(cx: &mut TestAppContext) -> Self {
        Self::with(cx, TEXTS, System::Linux)
    }

    pub(super) fn with(cx: &mut TestAppContext, parts: &'static [contract::Component], system: System) -> Self {
        let (guard, folder) = dir();
        let file = folder.join("a.txt");
        std::fs::write(&file, "one").unwrap();
        let home = init_on_once(cx, parts, system);
        let app = window_only(cx, Some(&file));
        app.wait_for_editor_text("one", cx);
        // As in a running app: the focus of a window that is not active is nowhere.
        cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
        cx.run_until_parked();
        Page { _home: home, _guard: guard, file, app }
    }

    pub(super) fn open(cx: &mut TestAppContext) -> Self {
        let page = Self::new(cx);
        page.settings(cx);
        page
    }

    pub(super) fn settings(&self, cx: &mut TestAppContext) {
        cx.update_window(self.app.window.into(), |_, window, cx| open_settings(window, cx)).unwrap();
        self.app.frame(cx);
    }

    /// The open row's lines; empty: no row is open.
    pub(super) fn row(&self, cx: &mut TestAppContext) -> Vec<String> {
        let lines = cx.update_window(self.app.window.into(), |_, window, cx| open_row_lines(window, cx)).unwrap();
        lines.unwrap_or_default()
    }

    pub(super) fn is_open(&self, cx: &mut TestAppContext) -> bool {
        cx.update_window(self.app.window.into(), |_, window, cx| settings_lines(window, cx).is_some()).unwrap()
    }

    fn click_at(&self, at: Point<Pixels>, cx: &mut TestAppContext) {
        VisualTestContext::from_window(self.app.window.into(), cx).simulate_click(at, Default::default());
        self.app.frame(cx);
    }

    pub(super) fn click_in(&self, row: &'static str, id: impl Into<ElementId>, cx: &mut TestAppContext) {
        cx.update_window(self.app.window.into(), |_, window, cx| window.within(row).click(id, cx)).unwrap();
        self.app.frame(cx);
    }

    pub(super) fn click_cell(&self, row: &'static str, cx: &mut TestAppContext) {
        let cell = self.app.placed(&[row.into(), "settings-cell".into()], cx).expect("the cell");
        // On the first key: the middle of a wide cell can be another one.
        self.click_at(point(cell.left() + px(8.), cell.top() + px(8.)), cx);
    }

    pub(super) fn press(&self, keys: &str, cx: &mut TestAppContext) {
        self.app.pressed(keys, cx);
    }
}

pub(super) fn lines(name: &str, boxes: &str) -> Vec<String> {
    let mut lines = vec![name.to_owned(), boxes.to_owned()];
    if boxes.contains(WAITING) {
        lines.push(STOPS.to_owned());
    }
    lines
}

// Break (bug): two rows listen at once, a row that cannot be changed opens, or the keyboard cannot open one.
#[gpui_kit::test]
fn a_click_enter_and_space_open_one_changeable_row_and_wait(cx: &mut TestAppContext) {
    let page = Page::open(cx);
    let before = page.app.line("Close the tab", cx);
    page.click_cell("settings-row-close-tab", cx);
    assert_eq!(page.row(cx), lines("Close the tab", &format!("{WAITING} | Ctrl+F4")));
    page.click_cell("settings-row-open-project", cx);
    assert_eq!(page.row(cx), lines("Open Project…", WAITING));
    assert_eq!(page.app.line("Close the tab", cx), before);

    page.click_cell("settings-row-close-tab", cx);
    page.press("escape", cx);
    page.click_in("settings-row-close-tab", ("settings-key", 1usize), cx);
    assert_eq!(page.row(cx), lines("Close the tab", &format!("Ctrl+W | {WAITING}")));
    page.press("escape escape", cx);
    assert_eq!(page.row(cx), Vec::<String>::new());

    page.press("end", cx);
    page.app.press_enter(cx);
    page.app.frame(cx);
    assert_eq!(page.row(cx), Vec::<String>::new(), "a fixed row");
    page.press("home", cx);
    page.app.press_enter(cx);
    page.app.frame(cx);
    assert_eq!(page.row(cx), lines("Open Project…", WAITING), "Enter");
    page.press("escape escape", cx);
    page.press("space", cx);
    assert_eq!(page.row(cx), lines("Open Project…", WAITING), "Space");
}

// Break (bug): the pressed key also acts, Tab moves the focus, Escape closes the window, or the row goes on taking
// keys while the app is not the active one.
#[gpui_kit::test]
fn a_waiting_row_takes_the_press_and_nothing_else_happens(cx: &mut TestAppContext) {
    let page = Page::new(cx);
    page.press("end x", cx);
    page.settings(cx);
    page.click_cell("settings-row-open-project", cx);
    let waiting = lines("Open Project…", WAITING);
    let refused = [("tab", "Tab"), ("shift", "Tab"), ("ctrl", "Tab"), ("alt", "Tab"), ("a", "A"), ("enter", "Enter")];
    for (keys, named) in refused {
        page.press(keys, cx);
        let alone = format!("{named} alone cannot be a shortcut. Add Ctrl or Alt.");
        assert_eq!(page.row(cx), [waiting.clone(), vec![alone]].concat(), "after {keys}");
    }

    let taken = "Ctrl+W is the key of “Close the tab”, which works in the same place. If you move it here, \
                 “Close the tab” keeps Ctrl+F4.";
    let inner = "Ctrl+S is also “Save” (Editor). There it stays “Save”.";
    let saving = [lines("Open Project…", "Ctrl+S"), vec![inner.to_owned()]].concat();
    page.press("ctrl-w", cx);
    assert_eq!(page.row(cx), [lines("Open Project…", "Ctrl+W"), vec![taken.to_owned()]].concat());
    page.click_in("settings-row-open-project", ("settings-key", 0usize), cx);
    page.press("ctrl-s", cx);
    assert_eq!(page.row(cx), saving);
    assert_eq!(page.app.tabs(cx).len(), 1, "Ctrl+W closed nothing");
    assert_eq!(std::fs::read_to_string(&page.file).unwrap(), "one", "Ctrl+S saved nothing");

    page.click_in("settings-row-open-project", ("settings-key", 0usize), cx);
    page.press("escape", cx);
    assert_eq!(page.row(cx), saving, "Escape stops");
    assert!(page.is_open(cx));

    page.click_in("settings-row-open-project", ("settings-key", 0usize), cx);
    VisualTestContext::from_window(page.app.window.into(), cx).deactivate_window();
    cx.run_until_parked();
    page.app.frame(cx);
    assert_eq!(page.row(cx), saving, "deactivation stops");
}

// Break (bug): a closed Settings goes on taking keys, or a row takes the keys of a question over the window.
#[gpui_kit::test]
fn the_row_takes_no_key_meant_for_anything_else(cx: &mut TestAppContext) {
    let page = Page::open(cx);
    page.click_cell("settings-row-open-project", cx);
    page.app.clicked("settings-close", cx);
    assert!(!page.is_open(cx));
    page.press("ctrl-w", cx);
    assert!(page.app.tabs(cx).is_empty(), "the key acts");

    let page = Page::new(cx);
    page.press("end x", cx);
    page.settings(cx);
    page.click_cell("settings-row-open-project", cx);
    page.app.system_close(cx);
    page.app.wait_window_question(cx);
    page.app.frame(cx);
    let first = page.app.window_focus(cx);
    page.press("tab", cx);
    assert_ne!(page.app.window_focus(cx), first, "Tab is the question's");
    page.press("escape", cx);
    assert!(page.app.window_lines(cx).is_none(), "Escape is the question's");
    assert_eq!(page.row(cx), lines("Open Project…", "Ctrl+R"));

    page.click_in("settings-row-open-project", ("settings-key", 0usize), cx);
    page.app.system_close(cx);
    page.app.wait_window_question(cx);
    page.app.frame(cx);
    page.app.press_enter(cx);
    page.app.wait_closed(cx);
    assert_eq!(std::fs::read_to_string(&page.file).unwrap().trim_end(), "onex", "Enter is the question's");
}

// Break (bug): the buttons of a row opened at the bottom are below the edge, at once or after a press adds sentences.
#[gpui_kit::test]
fn an_opened_row_scrolls_into_view_whole(cx: &mut TestAppContext) {
    const ROWS: [&str; 6] = [
        "settings-row-open-project",
        "settings-row-open-folder",
        "settings-row-close-tab",
        "settings-row-next-tab",
        "settings-row-previous-tab",
        "settings-row-split-right",
    ];
    let page = Page::with(cx, KEYED, System::Linux);
    // The list holds little more than the open row with its sentences.
    page.app.resize(640., 400., cx);
    page.settings(cx);
    let list = page.app.placed(&["settings-rows".into()], cx).expect("the rows");
    let (row, cell) = ROWS
        .into_iter()
        .filter_map(|row| Some((row, page.app.placed(&[row.into(), "settings-cell".into()], cx)?)))
        .take_while(|(_, cell)| cell.top() + px(8.) < list.bottom())
        .last()
        .expect("a row in view");
    page.click_at(point(cell.center().x, cell.top() + px(4.)), cx);
    assert!(!page.row(cx).is_empty(), "{row} is open");
    let whole = |cx: &mut TestAppContext| {
        let open = page.app.placed(&[row.into()], cx).expect("the open row");
        assert!(open.top() >= list.top() - px(1.) && open.bottom() <= list.bottom() + px(1.), "{open:?} in {list:?}");
    };
    whole(cx);
    page.press("ctrl-o", cx);
    assert_eq!(page.row(cx).len(), 3, "a sentence more: {:?}", page.row(cx));
    whole(cx);
}

// Break (bug): the field of an opened row starts away from the key that was clicked.
#[gpui_kit::test]
fn an_opened_rows_field_starts_where_its_key_was(cx: &mut TestAppContext) {
    const ROW: &str = "settings-row-open-project";
    let page = Page::open(cx);
    for width in [1280., 992., 800.] {
        page.app.resize(width, 800., cx);
        page.app.frame(cx);
        let key = page.app.placed(&[ROW.into(), ("settings-key", 0usize).into()], cx).expect("the key");
        page.click_cell(ROW, cx);
        let field = page.app.placed(&[ROW.into(), "settings-waiting".into()], cx).expect("the field");
        assert_eq!(field.left(), key.left(), "{width}");
        page.press("escape escape", cx);
    }
}

// Break (bug): one Escape does two steps.
#[gpui_kit::test]
fn escape_stops_closes_the_row_clears_the_search_and_closes_the_window(cx: &mut TestAppContext) {
    let page = Page::open(cx);
    let all = page.app.line("Open Project…", cx);
    page.app.typed("open project", cx);
    page.click_cell("settings-row-open-project", cx);
    let rows = |cx: &mut TestAppContext| {
        cx.update_window(page.app.window.into(), |_, window, cx| settings_lines(window, cx).map(|lines| lines.len()))
            .unwrap()
    };
    let found = rows(cx);
    page.press("escape", cx);
    assert_eq!((page.row(cx), rows(cx)), (lines("Open Project…", "Ctrl+R"), found), "stops");
    page.press("escape", cx);
    assert_eq!((page.row(cx), rows(cx)), (Vec::new(), found), "closes the row");
    page.press("escape", cx);
    assert!(rows(cx) > found, "clears the search");
    assert_eq!(page.app.line("Open Project…", cx), all);
    page.press("escape", cx);
    assert!(!page.is_open(cx));
}

pub(super) const HEAD: &str = "# simple-ide: keyboard shortcuts\nformat = 1\n";

/// A window with Settings open over a state folder whose keys file holds `lines`.
pub(super) struct Kept {
    pub(super) state: tempfile::TempDir,
    pub(super) page: Page,
}

impl Kept {
    pub(super) fn open(cx: &mut TestAppContext, parts: &'static [contract::Component], lines: &str) -> Self {
        Self::open_in(cx, parts, lines, ".", |_, _| {})
    }

    /// `open` on the folder `name` of a scratch folder; `prepare` gets the state folder and that folder first.
    pub(super) fn open_in(
        cx: &mut TestAppContext,
        parts: &'static [contract::Component],
        lines: &str,
        name: &str,
        prepare: impl FnOnce(&Path, &Path),
    ) -> Self {
        let (guard, root) = dir();
        let folder = root.join(name);
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("a.txt");
        fs::write(&file, "one").unwrap();
        let state = tempfile::tempdir().unwrap();
        fs::write(state.path().join("keys"), format!("{HEAD}{lines}")).unwrap();
        prepare(state.path(), &folder);
        // With a HOME the window has its record of known settings, without which no `.side` is read or written.
        let home = init_on_once_at(cx, parts, state.path(), System::Linux);
        let app = window_with(cx, Some(&folder), setup(state.path(), Origin::ByUser));
        cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
        cx.run_until_parked();
        done();
        let page = Page { _home: home, _guard: guard, file, app };
        page.settings(cx);
        Kept { state, page }
    }

    pub(super) fn file_lines(&self, cx: &mut TestAppContext) -> Vec<String> {
        cx.run_until_parked();
        let text = fs::read_to_string(self.state.path().join("keys")).unwrap();
        text.strip_prefix(HEAD).unwrap_or(&text).lines().map(str::to_owned).collect()
    }
}

pub(super) fn enter(page: &Page, cx: &mut TestAppContext) {
    page.app.press_enter(cx);
    page.app.frame(cx);
}

// Break (bug): the saved key does not act or the old one still does, the focus is lost after Save, Cancel saves, or a
// default is written as a change.
#[gpui_kit::test]
fn a_saved_key_acts_at_once_and_is_in_the_users_file(cx: &mut TestAppContext) {
    const ROW: &str = "settings-row-probe-window";
    let kept = Kept::open(cx, WITH_PROBE, "");
    let page = &kept.page;

    // The probe's rows are below the edge.
    page.app.typed("a row", cx);
    page.click_cell(ROW, cx);
    page.press("f9", cx);
    page.click_in(ROW, "settings-cancel", cx);
    assert_eq!(page.row(cx), Vec::<String>::new(), "Cancel closes the row");
    assert_eq!(kept.file_lines(cx), Vec::<String>::new(), "and saves nothing");

    page.click_cell(ROW, cx);
    page.press("f9", cx);
    assert_eq!(page.row(cx), lines("A row", "F9 | F8"));
    let outline = page.app.placed(&[ROW.into(), "focus-settings-save".into()], cx);
    assert!(outline.is_some(), "a recorded press is a key: the focused Save shows it");
    enter(page, cx);
    assert_eq!(page.row(cx), Vec::<String>::new(), "Enter is Save's");
    assert_eq!(kept.file_lines(cx), ["linux.probe-window = f9, f8"]);
    enter(page, cx);
    assert_eq!(page.row(cx), lines("A row", &format!("{WAITING} | F8")), "the focus is on the row");

    page.press("escape escape escape escape", cx);
    assert!(!page.is_open(cx));
    assert_eq!(press(&page.app, "f9", cx), ["window"]);
    assert_eq!(press(&page.app, "f7", cx), Vec::<&str>::new());

    page.settings(cx);
    page.app.typed("a row", cx);
    page.click_cell(ROW, cx);
    page.press("f7", cx);
    enter(page, cx);
    assert_eq!(kept.file_lines(cx), Vec::<String>::new(), "the default leaves no line");
}

// Break (bug): a changed row is not marked, an unchanged one is, a reset asks, or it leaves a row with no key and
// nothing to click.
#[gpui_kit::test]
fn a_changed_row_is_marked_and_one_reset_brings_its_keys_back(cx: &mut TestAppContext) {
    const SAVE: &str = "settings-row-save";
    const FIND: &str = "settings-row-find";
    let kept = Kept::open(cx, TEXTS, "linux.find = ctrl-s\n");
    let page = &kept.page;
    let marks = |row: &'static str, cx: &mut TestAppContext| {
        ["settings-changed", "settings-reset"].map(|mark| page.app.placed(&[row.into(), mark.into()], cx).is_some())
    };
    let line = |name: &str, cx: &mut TestAppContext| page.app.line(name, cx);
    // The rows of the editor are below the edge.
    page.app.clicked("settings-nav-editor", cx);

    assert_eq!(line("Save", cx), "Save | No key | Default: Ctrl+S");
    assert_eq!(line("Find", cx), "Find | Ctrl+S | Default: Ctrl+F");
    assert_eq!((marks(SAVE, cx), marks(FIND, cx)), ([true, true], [true, true]));

    page.click_in(SAVE, "settings-reset", cx);
    assert_eq!(page.row(cx), Vec::<String>::new(), "the arrow opens no row");
    assert_eq!(line("Save", cx), "Save | Ctrl+S");
    assert_eq!(marks(SAVE, cx), [false, false]);
    assert_eq!(kept.file_lines(cx), ["linux.find = "]);

    assert_eq!(line("Find", cx), "Find | No key | Default: Ctrl+F");
    page.click_cell(FIND, cx);
    page.click_in(FIND, "settings-reset-link", cx);
    assert_eq!(page.row(cx), Vec::<String>::new(), "the button closes the row");
    assert_eq!(line("Find", cx), "Find | Ctrl+F");
    assert_eq!(marks(FIND, cx), [false, false]);
    assert_eq!(kept.file_lines(cx), Vec::<String>::new());
}
