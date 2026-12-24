//! A row's words and the one conversion over `jiff`.

use super::projects_list_support::*;
use super::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use workbench::project_text::{CivilTime, Weekday};

fn civil(year: i32, month: u8, day: u8, weekday: Weekday, hour: u8, minute: u8) -> CivilTime {
    CivilTime { year, month, day, weekday, hour, minute }
}

// Break (bug): the time words come from a wrong instant (the opening's instead of now's day), the `~` is not
// written, a row's words are worked out again in every frame (the clock read per frame).
#[gpui_kit::test]
fn a_row_shows_name_path_and_time_and_the_time_is_fixed_while_the_screen_is_shown(cx: &mut TestAppContext) {
    let (guard, _root) = dir();
    let state = guard.path().join("state");
    let home = home();
    // Instants (made up): 5000 is now; 4000 .. 500 are the openings, newest first.
    let opened = [
        (PathBuf::from("/srv/projects/today"), 4_000),
        (PathBuf::from("/srv/projects/yesterday"), 3_000),
        (home.join("work/weekday"), 2_000),
        (PathBuf::from("/srv/projects/thisyear"), 1_000),
        (PathBuf::from("/srv/projects/lastyear"), 500),
    ];
    let oldest_first: Vec<(PathBuf, u64)> = opened.iter().rev().cloned().collect();
    seed(&state, &oldest_first);
    let known = vec![
        (5_000, civil(2026, 12, 10, Weekday::Thursday, 14, 20)),
        (4_000, civil(2026, 12, 10, Weekday::Thursday, 9, 5)),
        (3_000, civil(2026, 12, 9, Weekday::Wednesday, 18, 2)),
        (2_000, civil(2026, 12, 7, Weekday::Monday, 8, 0)),
        (1_000, civil(2026, 12, 2, Weekday::Wednesday, 7, 7)),
        (500, civil(2025, 12, 2, Weekday::Tuesday, 7, 7)),
    ];
    let clock_calls = Arc::new(AtomicUsize::new(0));
    let zone_calls = Arc::new(AtomicUsize::new(0));
    let mut projects = read_setup(&state);
    // A row whose folder is missing shows its reason instead of the time; these folders are there.
    projects.check = every_folder_is_there();
    projects.clock = counting_clock(5_000, &clock_calls);
    projects.time = Arc::new(FixedZone { known, fallback: None, calls: zone_calls.clone() });
    let app = open_1280(cx, projects);

    let rows: Vec<(String, String, String)> = app.projects(cx).into_iter().map(|r| (r.name, r.path, r.time)).collect();
    let want = [
        ("today", "/srv/projects/today", "Today, 09:05"),
        ("yesterday", "/srv/projects/yesterday", "Yesterday, 18:02"),
        ("weekday", "~/work/weekday", "Monday"),
        ("thisyear", "/srv/projects/thisyear", "2 Dec"),
        ("lastyear", "/srv/projects/lastyear", "2 Dec 2025"),
    ];
    let want: Vec<(String, String, String)> =
        want.iter().map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string())).collect();
    assert_eq!(rows, want);

    // Frames, a hover and time passing change nothing and ask for no time again.
    let (clock_after_show, zone_after_show) = (clock_calls.load(Ordering::SeqCst), zone_calls.load(Ordering::SeqCst));
    app.hover("project-row-2", cx);
    app.settle(cx);
    app.frame(cx);
    let again: Vec<(String, String, String)> = app.projects(cx).into_iter().map(|r| (r.name, r.path, r.time)).collect();
    assert_eq!(again, want);
    assert_eq!(clock_calls.load(Ordering::SeqCst), clock_after_show, "the clock was read again while shown");
    assert_eq!(zone_calls.load(Ordering::SeqCst), zone_after_show, "the zone was asked again while shown");
}

// Break (bug): the highlighted row's text keeps the muted colours (9D9D9D on 04395E is 4.4, under 4.5), or every row
// has the highlight's colours.
#[gpui_kit::test]
fn the_highlighted_rows_text_is_white_over_light_grey_and_the_others_are_not(cx: &mut TestAppContext) {
    let (guard, _root) = dir();
    let state = guard.path().join("state");
    seed(&state, &numbered(3));
    let mut projects = read_setup(&state);
    // A missing folder's row is muted; these folders are there.
    projects.check = every_folder_is_there();
    let any = civil(2026, 12, 10, Weekday::Thursday, 9, 5);
    projects.time = Arc::new(FixedZone { known: Vec::new(), fallback: Some(any), calls: Arc::default() });
    let app = open_1280(cx, projects);
    assert_eq!(app.highlighted(cx), Some(0));
    let rows = app.projects(cx);
    assert_eq!((rows[0].name_color, rows[0].path_color), (0xFFFFFF, 0xCCCCCC));
    assert_eq!(rows[1].path_color, 0x9D9D9D, "an unhighlighted row's path is muted");
    assert_ne!(rows[1].name_color, 0xFFFFFF, "the name is white only on the highlight");
}
