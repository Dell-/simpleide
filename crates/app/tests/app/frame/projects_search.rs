//! The search field and the filter.

use super::projects_list_support::*;
use super::*;

fn paths(names: &[&str]) -> Vec<(PathBuf, u64)> {
    names
        .iter()
        .enumerate()
        .map(|(i, name)| (PathBuf::from(format!("/srv/projects/{name}")), 1_000 + i as u64))
        .collect()
}

// Break (bug): the match is case-sensitive, the shown path (`~/…`) is matched but not the full path, no-match shows
// another line or none, the clear button does nothing, the field keeps its text at the next showing.
#[gpui_kit::test]
fn search_filters_by_name_and_full_path_and_the_clear_button_empties_the_field(cx: &mut TestAppContext) {
    let (guard, _root) = dir();
    let state = guard.path().join("state");
    let home = home();
    // Oldest first, so the rows read alpha, beta, gamma, delta.
    let mut entries = vec![(home.join("work/delta"), 1_000)];
    entries.extend(paths(&["gamma", "beta", "alpha"]).into_iter().enumerate().map(|(i, (p, _))| (p, 1_001 + i as u64)));
    seed(&state, &entries);
    let app = open_1280(cx, read_setup(&state));
    assert_eq!(app.project_names(cx), ["alpha", "beta", "gamma", "delta"]);
    assert_eq!(app.no_match_line(cx), None, "rows are shown");
    assert_eq!(app.projects(cx)[3].path, "~/work/delta", "the home folder is written ~");

    app.search_for("ET", cx);
    app.frame(cx);
    assert_eq!(app.search_text(cx), "ET");
    assert_eq!(app.project_names(cx), ["beta"], "letter case is ignored");
    assert_eq!(app.highlighted(cx), Some(0), "the first row that stays is highlighted");
    assert!(app.shows("project-row-0", cx) && !app.shows("project-row-1", cx), "drawn: one row");

    assert_eq!(app.clear_tooltip(cx).as_deref(), Some("Clear"), "the icon-only button has a tooltip");
    app.click("project-clear", cx);
    app.frame(cx);
    assert_eq!(app.clear_tooltip(cx), None, "no button with an empty field");
    assert!(!app.shows("project-clear", cx));
    assert!(app.field_focused(cx), "the click keeps the focus in the field");
    assert_eq!(app.search_text(cx), "", "the clear button empties the field");
    assert_eq!(app.project_names(cx).len(), 4, "and the whole list is back");

    // The home folder's own path is matched though the row shows `~`.
    app.type_text(home.to_str().unwrap(), cx);
    app.frame(cx);
    assert_eq!(app.project_names(cx), ["delta"], "the full path matches");

    app.click("project-clear", cx);
    app.type_text("zzz", cx);
    app.frame(cx);
    assert!(app.projects(cx).is_empty());
    assert_eq!(app.no_match_line(cx), Some("No recent project matches \"zzz\".".to_string()));
    let (_, top, _, bottom) = app.edges_of("project-list-box", cx);
    assert!((bottom - top - 45.).abs() <= 0.5, "the box is 45 high with the one line: {top}..{bottom}");

    // The next showing: a window of its own starts with an empty field.
    let next = open_1280(cx, read_setup(&state));
    assert_eq!(next.search_text(cx), "");
    assert_eq!(next.project_names(cx).len(), 4);
}
