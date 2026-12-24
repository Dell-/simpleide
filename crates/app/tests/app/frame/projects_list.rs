//! The start screen with the list: the empty screen, the rectangles, the slider's lane and
//! a click on a row.

use super::projects_list_support::*;
use super::*;

// Break (bug): the list changes the empty screen (a search field or a box shows with no row, the button moves).
#[gpui_kit::test]
fn with_no_rows_the_screen_has_no_list(cx: &mut TestAppContext) {
    let (guard, _root) = dir();
    let state = guard.path().join("state");
    let app = open_1280(cx, read_setup(&state));
    assert!(app.button_focused(cx), "Open Folder… is focused at start");
    assert!(!app.shows("project-search", cx) && !app.shows("project-list-box", cx));
    assert!(app.projects(cx).is_empty());
    let (left, _, right, _) = app.edges_of("open-folder-primary", cx);
    assert!(((left + right) / 2. - 640.).abs() <= 0.5 && (right - left - 160.).abs() <= 0.5, "centred, 160 wide");
    assert!(app.shows("start-hint", cx), "the hint stays on the empty screen");
}

/// A window of `width` x `height` with `rows` made-up projects in the list.
fn layout_at(cx: &mut TestAppContext, width: f32, height: f32, rows: usize) -> (tempfile::TempDir, Fixture) {
    let (guard, _root) = dir();
    let state = guard.path().join("state");
    seed(&state, &numbered(rows));
    let app = open_project_window(cx, size(px(width), px(height)), None, read_setup(&state));
    (guard, app)
}

#[track_caller]
fn assert_top(app: &Fixture, id: &str, want: f32, cx: &mut TestAppContext) {
    let top = app.edges_of(id.to_string(), cx).1;
    assert!((top - want).abs() <= 0.5, "{id} top {top}, want {want}");
}

// Break (bug): the field or the button at another place, the box taller than `rows x 44 + 10` or past 12 px above the
// hint, the hint under the window's bottom edge.
#[gpui_kit::test]
fn the_field_button_box_and_hint_have_their_rectangles_at_1280_by_800(cx: &mut TestAppContext) {
    // (rows, box bottom, hint top): 54 / 362 high boxes, then the cap 12 px above the hint at H - 65 = 735.
    for (rows, box_bottom, hint_top) in [(1, 208., 224.), (8, 516., 532.), (50, 723., 735.)] {
        let (_guard, app) = layout_at(cx, 1280., 800., rows);
        assert_edges("field", app.edges_of("project-search", cx), (360., 110., 748., 142.));
        assert_edges("button", app.edges_of("open-folder-primary", cx), (760., 110., 920., 142.));
        let list = app.edges_of("project-list-box", cx);
        assert_edges(&format!("box with {rows} rows"), list, (360., 154., 920., box_bottom));
        assert_top(&app, "start-hint", hint_top, cx);
    }
}

#[gpui_kit::test]
fn the_column_is_40_to_600_at_640_by_400_and_the_hint_stays_above_the_strip(cx: &mut TestAppContext) {
    for (rows, box_bottom, hint_top) in [(1, 168., 184.), (8, 323., 335.), (50, 323., 335.)] {
        let (_guard, app) = layout_at(cx, 640., 400., rows);
        assert_edges("field", app.edges_of("project-search", cx), (40., 70., 428., 102.));
        assert_edges("button", app.edges_of("open-folder-primary", cx), (440., 70., 600., 102.));
        assert_edges(
            &format!("box with {rows} rows"),
            app.edges_of("project-list-box", cx),
            (40., 114., 600., box_bottom),
        );
        assert_top(&app, "start-hint", hint_top, cx);
    }
}

// Break (bug): the button follows the content: it moves while the list is filtered (one place whatever the
// search).
#[gpui_kit::test]
fn open_folder_keeps_its_rectangle_while_searching(cx: &mut TestAppContext) {
    let (_guard, app) = layout_at(cx, 1280., 800., 50);
    let before = app.edges_of("open-folder-primary", cx);
    let field = app.edges_of("project-search", cx);
    app.search_for("p3", cx);
    app.frame(cx);
    assert_eq!(app.project_names(cx).len(), 10, "p30..p39: the filter ran");
    assert_eq!(app.edges_of("open-folder-primary", cx), before);
    assert_eq!(app.edges_of("project-search", cx), field);
    app.search_for("nothing like it", cx);
    app.frame(cx);
    assert!(app.projects(cx).is_empty());
    assert_eq!(app.edges_of("open-folder-primary", cx), before);
}

// Break (bug): 50 rows do not scroll (the box grows or clips), or the last row cannot be brought into the view.
#[gpui_kit::test]
fn fifty_rows_scroll_inside_the_box(cx: &mut TestAppContext) {
    let (_guard, app) = layout_at(cx, 1280., 800., 50);
    let list = app.edges_of("project-list-box", cx);
    let inside = |app: &Fixture, cx: &mut TestAppContext| {
        app.shows("project-row-49", cx) && app.edges_of("project-row-49", cx).3 <= list.3
    };
    assert!(!inside(&app, cx), "row 49 starts outside the view");
    app.scroll_list(-200., cx);
    app.frame(cx);
    assert!(inside(&app, cx), "after the scroll row 49 is in the box");
    assert_eq!(app.edges_of("project-list-box", cx), list, "the box itself does not move");
}

// Break (bug): the highlight (or the hover fill, or the row's target) runs under the slider.
#[gpui_kit::test]
fn with_a_slider_no_hovered_or_highlighted_pixel_lies_in_the_lane(cx: &mut TestAppContext) {
    let (_guard, app) = layout_at(cx, 1280., 800., 50);
    let slider = app.edges_of("project-slider", cx);
    assert_edges("slider", slider, (909., slider.1, 919., slider.3));
    let list = app.edges_of("project-list-box", cx);
    assert!(slider.1 >= list.1 + 4. && slider.3 <= list.3 - 4., "inside the box's 4 px padding: {slider:?}");
    // The first row is highlighted at show.
    let (left, top, right, bottom) = app.edges_of("project-fill-0", cx);
    assert_edges("highlight", (left, top, right, bottom), (365., top, 905., top + 44.));
    assert!(app.edges_of("project-row-0", cx).2 <= 905.0, "the row's target ends at the lane");
    // The hover fill of another row.
    app.hover("project-row-1", cx);
    app.frame(cx);
    let hovered = app.edges_of("project-fill-1", cx);
    assert_edges("hover", hovered, (365., hovered.1, 905., hovered.1 + 44.));
    assert!(app.shows("project-fill-0", cx), "the highlight stays while another row is hovered");
}

// Break (bug): the kit paints its thumb from the list's bounds, 18 px left of the lane, over the rows;
// the wrapper's rectangle stays right. The thumb answers a drag where it is painted, so both its edges must.
#[gpui_kit::test]
fn the_painted_thumb_lies_in_the_lane(cx: &mut TestAppContext) {
    let (_guard, app) = layout_at(cx, 1280., 800., 50);
    for x in [909.5, 918.5] {
        assert!(app.shows("project-row-0", cx), "the list starts at its top");
        let mut pointer = VisualTestContext::from_window(app.window.into(), cx);
        let grab = point(px(x), px(200.));
        pointer.simulate_mouse_move(grab, None, Modifiers::default());
        pointer.simulate_mouse_down(grab, MouseButton::Left, Modifiers::default());
        pointer.simulate_mouse_move(point(px(x), px(260.)), Some(MouseButton::Left), Modifiers::default());
        pointer.simulate_mouse_up(point(px(x), px(260.)), MouseButton::Left, Modifiers::default());
        pointer.run_until_parked();
        app.frame(cx);
        assert!(!app.shows("project-row-0", cx), "a drag at x {x} scrolls the list past row 0");
        app.scroll_list(500., cx);
    }
}

// Break (bug): the pointer in the lane hovers a row, or a press there opens or highlights a row.
#[gpui_kit::test]
fn the_lane_hovers_nothing_and_a_press_in_it_opens_and_highlights_nothing(cx: &mut TestAppContext) {
    let (guard, _root) = dir();
    let state = guard.path().join("state");
    seed(&state, &numbered(50));
    let (seen, check) = recording_check();
    let mut projects = read_setup(&state);
    projects.check = check;
    let app = open_1280(cx, projects);
    // The showing checks the shown paths; a press in the lane must add no check to those.
    app.settle(cx);
    let after_showing = seen.lock().unwrap().len();
    let row2 = app.edges_of("project-row-2", cx);
    let y = (row2.1 + row2.3) / 2.;
    app.move_pointer_to((914., y), cx);
    assert!(!app.shows("project-fill-2", cx), "the pointer in the lane hovers no row");
    app.press_at((914., y), cx);
    app.settle(cx);
    assert_eq!(app.highlighted(cx), Some(0), "the highlight did not move");
    assert_eq!(app.folder(cx), None);
    assert!(app.launched.borrow().is_empty());
    assert_eq!(seen.lock().unwrap().len(), after_showing, "the press started no check: {:?}", seen.lock().unwrap());
}

// Break (bug): with no slider the highlight's right edge is 4 px from the box's inner edge no longer (915), or a
// slider is drawn for rows that fit.
#[gpui_kit::test]
fn without_a_slider_the_highlight_ends_4_px_from_the_inner_right_edge(cx: &mut TestAppContext) {
    let (_guard, app) = layout_at(cx, 1280., 800., 8);
    assert!(!app.shows("project-slider", cx));
    let (left, top, right, bottom) = app.edges_of("project-fill-0", cx);
    assert_edges("highlight", (left, top, right, bottom), (365., top, 915., top + 44.));
}

// Break (bug): a click on a row starts a second process, or does not record the opening first in the list, or
// opens the wrong row.
#[gpui_kit::test]
fn a_click_on_row_3_opens_it_in_this_window_and_records_it_first(cx: &mut TestAppContext) {
    let (guard, root) = dir();
    let state = guard.path().join("state");
    let folders: Vec<PathBuf> = (0..5)
        .map(|i| {
            let folder = root.join(format!("proj{i}"));
            std::fs::create_dir(&folder).unwrap();
            folder
        })
        .collect();
    // Oldest first: proj0 is the top row, proj4 the bottom one.
    let entries: Vec<(PathBuf, u64)> =
        folders.iter().rev().enumerate().map(|(i, f)| (f.clone(), 1_000 + i as u64)).collect();
    seed(&state, &entries);
    let (seen, check) = recording_check();
    let mut projects = read_setup(&state);
    projects.check = check;
    let app = open_1280(cx, projects);
    assert_eq!(app.project_names(cx), ["proj0", "proj1", "proj2", "proj3", "proj4"]);
    app.click("project-row-3", cx);
    app.wait_until("the folder of row 3", cx, |a, cx| a.folder(cx).is_some());
    assert_eq!(app.folder(cx), Some(folders[3].clone()));
    assert!(app.has_tree(cx), "the tree shows the folder");
    assert!(app.launched.borrow().is_empty(), "no second process: {:?}", app.launched.borrow());
    // The showing checked every row's folder; the choice joined row 3's check or started one (1 or 2
    // calls), and no other folder was checked again.
    let seen = seen.lock().unwrap().clone();
    for (i, folder) in folders.iter().enumerate() {
        let calls = seen.iter().filter(|p| *p == folder).count();
        assert!(if i == 3 { (1..=2).contains(&calls) } else { calls == 1 }, "{folder:?} was checked {calls} times");
    }
    assert_eq!(seen.len(), seen.iter().filter(|p| folders.contains(p)).count(), "only the listed folders: {seen:?}");
    app.wait_for_list(&state, &[&folders[3], &folders[0], &folders[1], &folders[2], &folders[4]], cx);
}
