//! The window without a side view or without any kind. The subset test
//! (`conformance`) holds what every set shows; these hold Open Project… and its popup without the tree.

use super::projects_popup::{Work, tree_off};
use super::*;
#[cfg(not(feature = "file-tree"))]
use ::frame::registry::Launch;
use component_set::Choices;

fn button_focused(w: &Work, cx: &mut TestAppContext) -> bool {
    w.app.button(cx).focused
}

// Breaks: File tree left out of the build still reaches the window. It runs only in a build without the feature.
#[cfg(not(feature = "file-tree"))]
#[gpui_kit::test]
fn a_build_without_file_tree_has_no_row_of_it_and_the_shape_without_a_side_view(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_chosen(cx, simple_ide::COMPONENTS, &Choices::all_on(), Some(&folder));
    let rows = cx.update(|cx| cx.global::<Launch>().rows(&Choices::all_on()));
    assert!(!rows.is_empty() && rows.iter().all(|row| row.id != "file-tree"), "no row of File tree");
    assert!(!app.has_tree(cx) && !app.shows("header-name", cx), "no side bar");
    assert_edges("the field", app.edges_of("field", cx), (0., 30., 1280., 770.));
    assert_eq!(app.all_edges("open-project", cx).len(), 1, "Open Project… stands in the title bar");
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
}

// Breaks: the sentence is cut or runs out of the smallest field.
#[gpui_kit::test]
fn the_sentence_of_no_kind_stays_inside_the_smallest_field(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let off = Choices::off(&["editor", "terminal"]);
    let small = size(px(640.), px(400.));
    let app = open_chosen_sized(cx, small, simple_ide::COMPONENTS, &off, Some(&folder));
    let field = app.edges_of("field", cx);
    let text = app.edges_of("empty-headline", cx);
    assert!(text.0 >= field.0 + 19.5 && text.2 <= field.2 - 19.5, "{text:?} in {field:?}");
    assert!(text.1 >= field.1 && text.3 <= field.3, "{text:?} in {field:?}");
    assert!(((text.0 + text.2) - (field.0 + field.2)).abs() <= 1., "centred: {text:?} in {field:?}");
}

// Breaks: after Escape or a choice the focus goes nowhere; a mouse dismissal leaves an unmarked focus on the button, so the next
// space typed for the shell presses it; a click outside reaches what is beneath it (here the Terminal icon, which would hide the panel).
#[gpui_kit::test]
fn closing_the_popup_without_the_tree_gives_the_focus_back(cx: &mut TestAppContext) {
    let w = tree_off(cx, (1280., 800.), &["own", "a", "b"]);
    assert!(w.app.terminal_focused(cx), "start: the terminal has the focus");
    w.app.open_popup(3, cx);
    w.app.keys("escape", cx);
    w.app.frame(cx);
    assert!(!w.app.popup_open(cx));
    assert!(button_focused(&w, cx), "Escape: the button");

    w.app.click("field", cx);
    assert!(w.app.terminal_focused(cx));
    w.app.open_popup(3, cx);
    w.app.click("open-project", cx);
    assert!(!w.app.popup_open(cx));
    assert!(w.app.terminal_focused(cx) && !button_focused(&w, cx), "a second click: back to the terminal");

    w.app.open_popup(3, cx);
    let icon = w.app.edges_of("kind-terminal", cx);
    w.app.press_at(((icon.0 + icon.2) / 2., (icon.1 + icon.3) / 2.), cx);
    assert!(!w.app.popup_open(cx));
    assert!(w.app.terminal_shown(cx), "the click outside reaches nothing beneath");
    assert!(w.app.terminal_focused(cx) && !button_focused(&w, cx), "a click outside: back to the terminal");

    w.app.open_popup(3, cx);
    w.app.click("project-row-1", cx);
    w.app.frame(cx);
    assert_eq!(*w.app.launched.borrow(), [w.paths[1].clone()]);
    assert!(button_focused(&w, cx), "a choice: the button");
}

// Breaks: without the tree the only way to another project is out of the keyboard's reach.
#[gpui_kit::test]
fn tab_reaches_open_project_without_the_tree(cx: &mut TestAppContext) {
    let w = tree_off(cx, (1280., 800.), &["own", "a"]);
    w.app.tab_to(cx, |a, cx| a.button(cx).focused);
    w.app.press_enter(cx);
    assert!(w.app.popup_open(cx), "Enter presses it");
    w.app.keys("escape", cx);
    w.app.frame(cx);
    w.app.press_key("space", cx);
    assert!(w.app.popup_open(cx), "and so does Space");

    let (_guard, folder) = dir();
    let off = Choices::off(&["editor", "file-tree", "terminal"]);
    let none = open_chosen(cx, simple_ide::COMPONENTS, &off, Some(&folder));
    // The first Tab reaches the gear, which stands before the button.
    none.keys("tab tab", cx);
    none.frame(cx);
    none.press_enter(cx);
    assert!(none.popup_open(cx), "with no kind at all Tab still reaches the button");
}
