//! The Open Project popup of a working window and the header button that opens it.
//!
//! The ids the tests read: `open-project` (the header button),
//! `open-folder` (the popup's item), and the list's own `project-row-{i}`, `project-fill-{i}`, `project-slider`,
//! `project-remove-{i}`, as on the start screen. The box's rectangle, the rows and the focus come from the
//! `project_popup*` queries of `AppWindow`.

use super::projects_checks_support::*;
use super::projects_list_support::*;
use super::projects_support::*;
use super::*;
use ::frame::test_support::{CheckFolder, OpenProjectButton, Origin, ShownPopup};

const CANNOT_READ_TITLE: &str = "Cannot read the recent projects list";
const CANNOT_OPEN_TITLE: &str = "Cannot open folder ";
const NEW_WINDOW_PART: &str = " in a new window: ";
const NOTE: &str = "A project opens in this window.";

/// A working window on a list of `names` (the first is this window's folder, the top row).
pub(super) struct Work {
    pub(super) _guard: tempfile::TempDir,
    pub(super) state: PathBuf,
    pub(super) paths: Vec<PathBuf>,
    pub(super) app: Fixture,
}

fn work(
    cx: &mut TestAppContext,
    (width, height): (f32, f32),
    names: &[&str],
    check: CheckFolder,
    start: Option<StartInstance>,
) -> Work {
    let (guard, root) = dir();
    let state = guard.path().join("state");
    let paths = listed(&root, &state, names);
    let mut projects = setup(&state, Origin::ByUser);
    projects.check = check;
    let app = match start {
        Some(start) => open_projects(cx, Some(&paths[0]), projects, start),
        None => open_project_window(cx, size(px(width), px(height)), Some(&paths[0]), projects),
    };
    ready(cx, Work { _guard: guard, state, paths, app })
}

fn ready(cx: &mut TestAppContext, w: Work) -> Work {
    w.app.wait_until("the window's folder", cx, |a, cx| a.folder(cx).is_some());
    w.app.settle(cx);
    w
}

/// `work` in a window without File tree: no side bar, so the button is at the strip's right end.
pub(super) fn tree_off(cx: &mut TestAppContext, (width, height): (f32, f32), names: &[&str]) -> Work {
    let (guard, root) = dir();
    let state = guard.path().join("state");
    let paths = listed(&root, &state, names);
    let mut projects = setup(&state, Origin::ByUser);
    projects.check = every_folder_is_there();
    let off = Choices::off(&["file-tree"]);
    let window_size = size(px(width), px(height));
    let app = open_set_up(cx, window_size, simple_ide::COMPONENTS, &off, projects, Some(&paths[0]));
    ready(cx, Work { _guard: guard, state, paths, app })
}

fn simple(cx: &mut TestAppContext, names: &[&str]) -> Work {
    work(cx, (1280., 800.), names, every_folder_is_there(), None)
}

impl Fixture {
    pub(crate) fn popup(&self, cx: &mut TestAppContext) -> Option<ShownPopup> {
        cx.update_window(self.window.into(), |_, window, cx| self.app.read(cx).project_popup(window, cx)).unwrap()
    }

    pub(crate) fn popup_open(&self, cx: &mut TestAppContext) -> bool {
        self.popup(cx).is_some()
    }

    pub(crate) fn popup_edges(&self, cx: &mut TestAppContext) -> Edges {
        let bounds =
            cx.update_window(self.window.into(), |_, window, cx| self.app.read(cx).project_popup_bounds(window, cx));
        edges(bounds.unwrap())
    }

    pub(crate) fn button(&self, cx: &mut TestAppContext) -> OpenProjectButton {
        cx.update_window(self.window.into(), |_, window, cx| self.app.read(cx).open_project_button(window, cx)).unwrap()
    }

    /// The header button clicked, then the popup waited for until it shows `rows` rows (the list is read again).
    pub(crate) fn open_popup(&self, rows: usize, cx: &mut TestAppContext) {
        self.click("open-project", cx);
        self.wait_until(&format!("the popup with {rows} rows"), cx, |a, cx| {
            a.popup(cx).is_some_and(|popup| popup.rows.len() == rows)
        });
    }
}

#[track_caller]
fn assert_near(what: &str, actual: f32, want: f32) {
    assert!((actual - want).abs() <= 0.5, "{what}: {actual}, want {want}");
}

// Break (bug): the tooltip of the empty screen, "Open Folder…", a button that does not look pressed while its popup is open,
// or a second click that closes the popup on the mouse-down outside and then opens it again on the click. The second
// row has no tree: the button is at the same place.
#[gpui_kit::test]
fn the_button_says_open_project_looks_pressed_while_open_and_a_second_click_closes(cx: &mut TestAppContext) {
    for w in [simple(cx, &["own", "a"]), tree_off(cx, (640., 400.), &["own", "a"])] {
        assert_edges("button", w.app.edges_of("open-project", cx), (44., 3.5, 72., 25.5));
        let button = w.app.button(cx);
        assert_eq!(button.tooltip, "Open Project…");
        assert!(!button.pressed && !w.app.popup_open(cx));
        w.app.click("open-project", cx);
        assert!(w.app.popup_open(cx));
        assert!(w.app.button(cx).pressed, "toolbar.active while the popup is open");
        w.app.click("open-project", cx);
        assert!(!w.app.popup_open(cx), "the second click closes it and does not open it again");
        assert!(!w.app.button(cx).pressed);
        w.app.click("open-project", cx);
        assert!(w.app.popup_open(cx), "and the button toggles again");
    }
}

// Break (bug): a popup off the window or of another size, the field without the focus, the own row
// highlighted, or a modal overlay that stops the terminal under it from painting.
#[gpui_kit::test]
fn the_popup_has_its_rectangles_the_field_focused_and_no_overlay(cx: &mut TestAppContext) {
    let names = ["own", "a", "b", "c", "d", "e", "f", "g"];
    for (window_size, want) in [((1280., 800.), (44., 34., 524., 478.)), ((640., 400.), (44., 34., 524., 354.))] {
        let w = work(cx, window_size, &names, every_folder_is_there(), None);
        w.app.open_popup(8, cx);
        assert_edges("popup", w.app.popup_edges(cx), want);
        let popup = w.app.popup(cx).unwrap();
        assert!(popup.field_focused, "the field has the focus");
        assert_eq!(popup.highlighted, Some(1), "the first row that is not this window's");
        assert_eq!(popup.note, None);
    }
    // No overlay: a terminal under the open popup keeps painting what its program prints.
    let w = simple(cx, &["own", "a"]);
    std::fs::write(w.paths[0].join("go"), "sleep 1\necho LATE_OUTPUT\n").unwrap();
    w.app.run("sh go x", cx);
    w.app.open_popup(2, cx);
    w.app.wait_for_text("LATE_OUTPUT", cx);
    assert!(w.app.popup_open(cx));
}

// Break (bug): the own project removable or reopened from its row, a "This window" row without the words.
#[gpui_kit::test]
fn the_own_row_says_this_window_has_no_x_and_choosing_it_starts_nothing(cx: &mut TestAppContext) {
    let w = simple(cx, &["own", "a", "b"]);
    w.app.open_popup(3, cx);
    let rows = w.app.popup(cx).unwrap().rows;
    assert_eq!((rows[0].name.as_str(), rows[0].time.as_str()), ("own", "This window"));
    w.app.hover("project-row-1", cx);
    w.app.frame(cx);
    assert!(w.app.shows("project-remove-1", cx), "another row shows its x when hovered");
    w.app.hover("project-row-0", cx);
    w.app.frame(cx);
    assert!(!w.app.shows("project-remove-0", cx), "the own row has no remove button");
    w.app.click("project-row-0", cx);
    assert!(!w.app.popup_open(cx), "a click on the own row closes the popup");
    w.app.open_popup(3, cx);
    w.app.keys("up", cx);
    assert_eq!(w.app.popup(cx).unwrap().highlighted, Some(0));
    w.app.press_enter(cx);
    assert!(!w.app.popup_open(cx), "Enter on the own row closes the popup");
    w.app.settle(cx);
    assert!(w.app.launched.borrow().is_empty());
    assert_eq!(w.app.folder(cx), Some(w.paths[0].clone()));
    assert!(w.app.notices(cx).is_empty());
}

// Break (bug): a double start, the popup left open for a frame, a check of the chosen folder in this window
// (a second one beside the showing's), this window's shells touched, a double entry in the list.
#[cfg(target_os = "linux")]
#[gpui_kit::test]
fn a_choice_starts_one_instance_closes_at_once_and_touches_nothing_here(cx: &mut TestAppContext) {
    let probe = Probe::real();
    let w = work(cx, (1280., 800.), &["own", "a", "b"], probe.check(), None);
    let pid = crate::components::updates::update_popover::shell_pid(&w.app, cx);
    w.app.open_popup(3, cx);
    w.app.wait_until("the showing's checks", cx, |_, _| probe.total() >= 2 && probe.finished() == probe.total());
    w.app.settle(cx);
    let (checks, list) = (probe.calls_for(&w.paths[2]), bytes(&w.state).unwrap());
    // One click, no waiting: the instance is started and the popup is closed in the same frame.
    cx.update_window(w.app.window.into(), |_, window, cx| window.click("project-row-2", cx)).unwrap();
    assert!(!w.app.popup_open(cx), "closed at once");
    assert_eq!(*w.app.launched.borrow(), [w.paths[2].clone()]);
    w.app.settle(cx);
    assert_eq!(*w.app.launched.borrow(), [w.paths[2].clone()], "exactly one instance");
    assert_eq!(w.app.folder(cx), Some(w.paths[0].clone()));
    assert_eq!(probe.calls_for(&w.paths[2]), checks, "no check of the chosen folder in this window");
    assert_eq!(bytes(&w.state), Some(list), "this window records nothing: the new process does");
    assert!(!process_gone(pid) && w.app.tabs(cx) == ["sh 1"], "this window's shell goes on");
}

// Break (bug): a silent failure, or a failed start that closes nothing / changes the list.
#[gpui_kit::test]
fn a_failing_start_gives_the_window_notice_and_changes_nothing(cx: &mut TestAppContext) {
    let failing: StartInstance = Rc::new(|_| Err(std::io::Error::other("no")));
    let w = work(cx, (1280., 800.), &["own", "a", "b"], every_folder_is_there(), Some(failing));
    w.app.open_popup(3, cx);
    let before = bytes(&w.state);
    w.app.click("project-row-1", cx);
    w.app.settle(cx);
    let notices = w.app.notices(cx);
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert!(notices[0].starts_with("Cannot open ") && notices[0].contains(NEW_WINDOW_PART), "{notices:?}");
    assert!(!w.app.popup_open(cx));
    assert_eq!(w.app.folder(cx), Some(w.paths[0].clone()));
    assert_eq!(bytes(&w.state), before);
}

// Break (bug): Escape or an outside click that does not close, a click that reaches the terminal
// (it takes the focus), the focus not back on the header button, Tab leaving the popup.
#[gpui_kit::test]
fn escape_and_a_click_outside_close_it_the_focus_returns_and_tab_stays_inside(cx: &mut TestAppContext) {
    let w = simple(cx, &["own", "a", "b"]);
    w.app.open_popup(3, cx);
    w.app.keys("escape", cx);
    w.app.frame(cx);
    assert!(!w.app.popup_open(cx));
    assert!(w.app.button(cx).focused, "Escape: the focus is back on the header button");

    w.app.open_popup(3, cx);
    w.app.press_at((1000., 400.), cx); // on the terminal
    assert!(!w.app.popup_open(cx), "a click outside closes it");
    assert!(!w.app.terminal_focused(cx), "and reaches no terminal");
    assert!(w.app.button(cx).focused, "the focus is back on the header button");

    w.app.open_popup(3, cx);
    assert!(w.app.popup(cx).unwrap().field_focused);
    let step = |key: &str, cx: &mut TestAppContext| {
        w.app.keys(key, cx);
        w.app.frame(cx);
        w.app.popup(cx).expect("Tab keeps the popup open")
    };
    assert!(step("tab", cx).item_focused, "field -> Open Folder…");
    assert!(step("tab", cx).remove_focused, "-> the highlighted row's x");
    assert!(step("tab", cx).field_focused, "-> back to the field");
    assert!(step("shift-tab", cx).remove_focused, "Shift+Tab is the reverse");
}

// Break (bug): after a click outside the focus sits on the header button with no outline,
// so a space typed for the shell reopens the popup. The focus goes back to where it was before the popup opened;
// Escape still sends it to the button.
#[gpui_kit::test]
fn a_click_outside_puts_the_focus_back_where_it_was(cx: &mut TestAppContext) {
    let w = simple(cx, &["own", "a", "b"]);
    assert!(w.app.terminal_focused(cx), "start: the terminal has the focus");
    w.app.open_popup(3, cx);
    w.app.press_at((1000., 400.), cx);
    assert!(!w.app.popup_open(cx));
    assert!(w.app.terminal_focused(cx), "a click outside: the terminal has the focus again");
    assert!(!w.app.button(cx).focused);

    w.app.open_popup(3, cx);
    w.app.keys("escape", cx);
    w.app.frame(cx);
    assert!(w.app.button(cx).focused, "Escape: the header button");
}

// Break (bug): a new instance for a dead window, a second check of the chosen path (it joins the one in
// flight), a check on the UI thread, the opening not recorded, the focus left on the header button.
#[gpui_kit::test]
fn with_the_folder_gone_a_choice_opens_here_through_the_check_and_is_recorded(cx: &mut TestAppContext) {
    let (guard, root) = dir();
    let state = guard.path().join("state");
    let paths = listed(&root, &state, &["own", "a", "b"]);
    let probe = Probe::holding(vec![paths[2].clone()]);
    let _release = ReleaseAtEnd(probe.clone());
    let mut projects = setup(&state, Origin::ByUser);
    projects.check = probe.check();
    let app = open_project_window(cx, size(px(1280.), px(800.)), Some(&paths[0]), projects);
    app.wait_until("the folder", cx, |a, cx| a.folder(cx).is_some());
    app.settle(cx);
    std::fs::remove_dir(&paths[0]).unwrap();
    app.wait_for_files("gone", cx, |a, cx| a.is_gone(cx));
    app.open_popup(3, cx);
    assert_eq!(app.popup(cx).unwrap().note.as_deref(), Some(NOTE));
    app.wait_until("the showing's check of b", cx, |_, _| probe.calls_for(&paths[2]) == 1);

    let started = Instant::now();
    app.click("project-row-2", cx);
    assert!(started.elapsed() < Duration::from_secs(2), "the held check does not hold the UI thread");
    app.settle(cx);
    assert_eq!(probe.calls_for(&paths[2]), 1, "the choice joined the check in flight");
    assert!(app.is_gone(cx) && app.launched.borrow().is_empty(), "nothing opens before the check answers");

    probe.release();
    app.wait_until("b opens here", cx, |a, cx| a.folder(cx).as_deref() == Some(paths[2].as_path()));
    assert!(!app.is_gone(cx) && app.has_tree(cx));
    app.wait_until("its terminal", cx, |a, cx| a.terminal_shown(cx));
    assert!(app.launched.borrow().is_empty(), "no new instance for a dead window");
    app.wait_for_list(&state, &[&paths[2], &paths[0], &paths[1]], cx);
    app.wait_until("the terminal has the focus", cx, |a, cx| a.terminal_focused(cx));
    assert!(!app.button(cx).focused);
}

// Break (bug): a failed check of the choice that is silent, or leaves the popup open.
#[gpui_kit::test]
fn with_the_folder_gone_a_failed_check_gives_the_open_notice_and_closes_the_popup(cx: &mut TestAppContext) {
    let probe = Probe::real();
    let w = work(cx, (1280., 800.), &["own", "a", "b"], probe.check(), None);
    std::fs::remove_dir(&w.paths[0]).unwrap();
    w.app.wait_for_files("gone", cx, |a, cx| a.is_gone(cx));
    w.app.open_popup(3, cx);
    w.app.wait_until("the checks", cx, |_, _| probe.total() >= 2 && probe.finished() == probe.total());
    std::fs::remove_dir(&w.paths[2]).unwrap();
    w.app.click("project-row-2", cx);
    w.app.wait_until("the cannot-open notice", cx, |a, cx| a.notices_with(CANNOT_OPEN_TITLE, cx) == 1);
    assert!(!w.app.popup_open(cx));
    assert!(w.app.is_gone(cx) && w.app.launched.borrow().is_empty());
}

// Break (bug): an instance for a dead folder, from a click or from Enter.
#[gpui_kit::test]
fn a_missing_row_opens_nothing_from_the_popup(cx: &mut TestAppContext) {
    // The real folder check, so the removed folder is really reported missing.
    let w = work(cx, (1280., 800.), &["own", "a", "b"], Probe::real().check(), None);
    std::fs::remove_dir(&w.paths[2]).unwrap();
    w.app.open_popup(3, cx);
    w.app.wait_until("b muted", cx, |a, cx| a.popup(cx).is_some_and(|p| p.rows[2].warning));
    w.app.click("project-row-2", cx);
    w.app.settle(cx);
    assert!(w.app.launched.borrow().is_empty(), "a click");
    // The field takes the keys again whatever the click did to the focus; Down reaches the missing row.
    w.app.click("project-search", cx);
    w.app.keys("down", cx);
    w.app.keys("down", cx);
    w.app.frame(cx);
    assert_eq!(w.app.popup(cx).map(|p| p.highlighted), Some(Some(2)));
    w.app.press_enter(cx);
    w.app.settle(cx);
    assert!(w.app.launched.borrow().is_empty(), "Enter");
    assert!(w.app.notices(cx).is_empty() && w.app.folder(cx) == Some(w.paths[0].clone()));
}

// Break (bug): the search text of the last showing is kept and hides rows.
#[gpui_kit::test]
fn the_second_opening_has_an_empty_field_and_every_row(cx: &mut TestAppContext) {
    let w = simple(cx, &["own", "a", "b"]);
    w.app.open_popup(3, cx);
    w.app.type_text("zzq", cx);
    let typed = w.app.popup(cx).unwrap();
    assert_eq!((typed.search.as_str(), typed.rows.len()), ("zzq", 0));
    w.app.click("open-project", cx);
    assert!(!w.app.popup_open(cx));
    w.app.open_popup(3, cx);
    let again = w.app.popup(cx).unwrap();
    assert_eq!(again.search, "");
    assert_eq!(again.highlighted, Some(1));
}

// Break (bug): a popup that shows stale rows (no check at the showing), or a second check for a path still in
// flight (threads growing with each showing).
#[gpui_kit::test]
fn a_showing_starts_the_checks_and_none_for_a_path_in_flight(cx: &mut TestAppContext) {
    let probe = Probe::holding(Vec::new());
    let _release = ReleaseAtEnd(probe.clone());
    let w = work(cx, (1280., 800.), &["own", "a", "b"], probe.check(), None);
    let (a, b) = (w.paths[1].clone(), w.paths[2].clone());
    w.app.open_popup(3, cx);
    w.app.wait_until("both checks", cx, |_, _| probe.calls_for(&a) == 1 && probe.calls_for(&b) == 1);
    w.app.click("open-project", cx);
    w.app.open_popup(3, cx);
    w.app.settle(cx);
    assert_eq!((probe.calls_for(&a), probe.calls_for(&b)), (1, 1), "the second showing joins the checks in flight");
    probe.release();
    w.app.wait_until("the checks end", cx, |_, _| probe.finished() == probe.total());
    w.app.click("open-project", cx);
    w.app.open_popup(3, cx);
    w.app.wait_until("a new showing checks again", cx, |_, _| probe.calls_for(&a) == 2 && probe.calls_for(&b) == 2);
}

// Break (bug): the popup is closed, or left at the old place, when the window gets narrower.
#[gpui_kit::test]
fn after_a_resize_the_popup_stays_open_at_the_rectangle_of_the_new_size(cx: &mut TestAppContext) {
    let w = simple(cx, &["own", "a", "b", "c", "d", "e", "f", "g"]);
    w.app.open_popup(8, cx);
    assert_edges("1280 x 800", w.app.popup_edges(cx), (44., 34., 524., 478.));
    w.app.resize(640., 400., cx);
    assert!(w.app.popup_open(cx));
    assert_edges("640 x 400", w.app.popup_edges(cx), (44., 34., 524., 354.));
}

// Break (bug): the host gives the element a wrong inner width: the highlight or hover under the slider, the
// lane that hovers or opens a row, a remove button that moves with the slider.
#[gpui_kit::test]
fn the_popups_lane_and_remove_button_keep_their_places(cx: &mut TestAppContext) {
    let many: Vec<String> = (1..50).map(|i| format!("p{i:02}")).collect();
    // (window, the popup's left edge)
    for (window_size, left) in [((1280., 800.), 44.), ((640., 400.), 44.)] {
        for rows in [4usize, 50] {
            let mut names = vec!["own"];
            names.extend(many.iter().take(rows - 1).map(String::as_str));
            let w = work(cx, window_size, &names, every_folder_is_there(), None);
            w.app.open_popup(rows, cx);
            let slider = rows == 50;
            assert_eq!(w.app.shows("project-slider", cx), slider, "{rows} rows at {window_size:?}");
            w.app.hover("project-row-2", cx);
            w.app.frame(cx);
            let right = if slider { left + 465. } else { left + 475. };
            for fill in ["project-fill-1", "project-fill-2"] {
                assert_near(fill, w.app.edges_of(fill, cx).2, right);
            }
            for index in [1, 2] {
                let button = w.app.edges_of(format!("project-remove-{index}"), cx);
                assert_near("button left", button.0, left + 437.);
                assert_near("button right", button.2, left + 457.);
            }
            if slider {
                let lane = w.app.edges_of("project-slider", cx);
                assert_near("slider left", lane.0, left + 469.);
                assert_near("slider right", lane.2, left + 479.);
                let row3 = w.app.edges_of("project-row-3", cx);
                let at = (left + 474., (row3.1 + row3.3) / 2.);
                w.app.move_pointer_to(at, cx);
                assert!(!w.app.shows("project-fill-3", cx), "the lane hovers no row");
                w.app.press_at(at, cx);
                w.app.settle(cx);
                assert!(
                    w.app.popup_open(cx) && w.app.launched.borrow().is_empty(),
                    "a press in the lane opens nothing"
                );
                assert_eq!(w.app.popup(cx).unwrap().highlighted, Some(1), "and moves no highlight");
            }
        }
    }
}

// Break (bug): a popup that hangs or shows rows on an unreadable list, no notice, or the notice again at the
// second opening.
#[gpui_kit::test]
fn a_garbage_list_gives_no_rows_a_working_item_and_one_read_notice(cx: &mut TestAppContext) {
    let w = simple(cx, &["own", "a"]);
    std::fs::write(list_file(&w.state), GARBAGE).unwrap();
    w.app.click("open-project", cx);
    w.app.wait_until("the unreadable-list notice", cx, |a, cx| a.notices_with(CANNOT_READ_TITLE, cx) == 1);
    w.app.settle(cx);
    assert!(w.app.popup(cx).unwrap().rows.is_empty());
    let copies = kept_copies(&w.state);
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert_eq!(std::fs::read(&copies[0]).unwrap(), GARBAGE);
    let name = copies[0].file_name().unwrap().to_string_lossy().into_owned();
    assert!(w.app.details(cx).iter().any(|d| d.contains(&name)), "{:?}", w.app.details(cx));
    w.app.click("open-folder", cx);
    assert!(cx.did_prompt_for_paths(), "the item works on a list that cannot be read");
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
    if w.app.popup_open(cx) {
        w.app.click("open-project", cx);
    }
    w.app.click("open-project", cx);
    w.app.settle(cx);
    assert_eq!(w.app.notices_with(CANNOT_READ_TITLE, cx), 1, "no second notice");
    assert_eq!(kept_copies(&w.state).len(), 1);
}
