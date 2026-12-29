//! A file's row shows the icon a component gives for it (`file_tree_points::FileIcon`), in the twistie's box.

use contract::{Component, Contributes, Lucide, Point, Start};
use file_tree_points::FileIcon;
use gpui_kit::component::IconName;

use super::look::Rect;
use super::open_marks::files;
use super::*;

const WITH_SAMPLE: &[Component] = &[file_tree_component::COMPONENT, sample_component::COMPONENT];
const WITHOUT_SAMPLE: &[Component] = &[file_tree_component::COMPONENT];
const WITHOUT_TREE: &[Component] = &[sample_component::COMPONENT];

fn project() -> (tempfile::TempDir, PathBuf) {
    let (guard, folder) = files(&["a.sample", "b.none", "c.sample/f.txt", "d/e.sample"]);
    for (target, link) in [("b.none", "l.sample"), ("c.sample", "m.sample"), ("gone", "x.sample")] {
        std::os::unix::fs::symlink(target, folder.join(link)).unwrap();
    }
    (guard, folder)
}

fn window(cx: &mut TestAppContext, components: &'static [Component]) -> (tempfile::TempDir, Fixture) {
    let (guard, folder) = project();
    let app = open_list(cx, components, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 7);
    app.click_file("d", cx);
    app.wait_for_files("d", cx, |a, cx| a.tree_names(cx).len() == 8);
    app.frame(cx);
    (guard, app)
}

fn icon_rows(app: &Fixture, cx: &mut TestAppContext) -> Vec<String> {
    let names = app.tree_names(cx);
    names.into_iter().enumerate().filter(|(row, _)| app.shows(("file-icon", *row), cx)).map(|(_, name)| name).collect()
}

fn icon_rect(app: &Fixture, name: &str, cx: &mut TestAppContext) -> Rect {
    let row = app.row_index(name, cx);
    app.in_row(("file-icon", row), row, cx)
}

fn name_x(app: &Fixture, name: &str, cx: &mut TestAppContext) -> f32 {
    let row = app.row_index(name, cx);
    app.in_row(("name", row), row, cx).0
}

// Breaks (bug): a place is added before the name; every file gets an icon; a folder or a dead link gets one; the
// icon lies over the name.
#[gpui_kit::test]
fn only_a_file_and_a_link_to_a_file_the_contribution_names_show_its_icon(cx: &mut TestAppContext) {
    let (_guard, app) = window(cx, WITH_SAMPLE);
    assert_eq!(icon_rows(&app, cx), ["e.sample", "a.sample", "l.sample"]);
    assert_eq!(icon_rect(&app, "a.sample", cx), (38., 4., 16., 16.));
    assert_eq!(icon_rect(&app, "l.sample", cx), (38., 4., 16., 16.));
    assert_eq!(icon_rect(&app, "e.sample", cx), (57., 4., 16., 16.));
    assert_eq!(name_x(&app, "a.sample", cx), 58.);
    assert_eq!(name_x(&app, "b.none", cx), 58.);
    assert_eq!(name_x(&app, "e.sample", cx), 77.);
    assert!(app.shows(("folder-closed", app.row_index("c.sample", cx)), cx), "the folder keeps its icon");
    assert_eq!(app.tree(cx, |tree| tree.file_icon_of("a.sample")), Some(Lucide::File));
}

// Breaks (bug): a file of no known type gets the icon of some type with no contributor.
#[gpui_kit::test]
fn with_no_contributor_a_file_of_no_known_type_has_no_type_icon(cx: &mut TestAppContext) {
    let (_guard, app) = window(cx, WITHOUT_SAMPLE);
    assert_eq!(icon_rows(&app, cx), Vec::<String>::new());
    assert!(app.shows(("folder-closed", app.row_index("c.sample", cx)), cx), "the folder keeps its icon");
    assert_eq!(name_x(&app, "a.sample", cx), name_x(&app, "b.none", cx));
    assert_eq!(name_x(&app, "a.sample", cx), 58.);
}

fn gives_star(start: &mut Start) {
    start.contribute::<FileIcon>(FileIcon { names: &[], extensions: &["x", "y"], icon: Lucide::Star });
}

fn gives_heart(start: &mut Start) {
    start.contribute::<FileIcon>(FileIcon { names: &[], extensions: &["x"], icon: Lucide::Heart });
}

fn gives_heart_by_name(start: &mut Start) {
    start.contribute::<FileIcon>(FileIcon { names: &["f.x"], extensions: &[], icon: Lucide::Heart });
}

const fn planted(id: &'static str, start: fn(&mut Start)) -> Component {
    Component {
        id,
        name: id,
        icon: IconName::FolderOpen,
        written_for: contract::VERSION,
        can_run: None,
        keeps: None,
        requires: &[],
        replaces: None,
        contributes: &[Contributes { point: FileIcon::ID, what: "File tree: a test icon" }],
        start,
    }
}

const ALPHA: Component = planted("alpha", gives_star);
const BETA: Component = planted("beta", gives_heart);
const BETA_BY_NAME: Component = planted("beta", gives_heart_by_name);

// Breaks (bug): the icon depends on the list's order or on the other file types of a contribution; an exact name loses
// to an extension.
#[gpui_kit::test]
fn the_lower_component_id_wins_a_tie_and_an_exact_name_beats_an_extension(cx: &mut TestAppContext) {
    const LISTS: [(&[Component], Lucide); 4] = [
        (&[file_tree_component::COMPONENT, ALPHA, BETA], Lucide::Star),
        (&[file_tree_component::COMPONENT, BETA, ALPHA], Lucide::Star),
        (&[file_tree_component::COMPONENT, ALPHA, BETA_BY_NAME], Lucide::Heart),
        (&[file_tree_component::COMPONENT, BETA_BY_NAME, ALPHA], Lucide::Heart),
    ];
    let (_guard, folder) = files(&["f.x"]);
    for (place, (components, icon)) in LISTS.into_iter().enumerate() {
        let app = open_list(cx, components, Some(&folder));
        app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 1);
        app.frame(cx);
        assert_eq!(icon_rows(&app, cx), ["f.x"], "list {place}");
        assert_eq!(app.tree(cx, |tree| tree.file_icon_of("f.x")), Some(icon), "list {place}");
    }
}

// Breaks (bug): a contributor to an absent host fails to start, or goes off whole.
#[gpui_kit::test]
fn the_sample_works_in_a_window_without_the_file_tree(cx: &mut TestAppContext) {
    let (_guard, folder) = files(&["a.sample"]);
    let app = open_list(cx, WITHOUT_TREE, Some(&folder));
    app.frame(cx);
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
    app.click("kind-sample", cx);
    app.frame(cx);
    assert!(app.tabs(cx).iter().any(|tab| tab == "Sample"), "{:?}", app.tabs(cx));
}

fn gives_html(start: &mut Start) {
    start.contribute::<FileIcon>(FileIcon { names: &[], extensions: &["html"], icon: Lucide::Star });
}

const HTML: Component = planted("html", gives_html);

// Breaks (bug): a known file type has no icon or another type's, a folder of that name gets one, or a component cannot
// give its own icon for it.
#[gpui_kit::test]
fn a_known_file_type_has_its_icon_unless_a_component_gives_one(cx: &mut TestAppContext) {
    let (_guard, folder) = files(&["b.rs/f.none", "Cargo.toml", "a.html", "c.none"]);
    let app = open_list(cx, WITHOUT_SAMPLE, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 4);
    app.frame(cx);
    assert_eq!(icon_rows(&app, cx), ["a.html", "Cargo.toml"]);
    assert_eq!(icon_rect(&app, "a.html", cx), (38., 4., 16., 16.));
    assert_eq!(app.tree(cx, |tree| tree.known_icon_of("a.html")), Some("html"));
    assert_eq!(app.tree(cx, |tree| tree.known_icon_of("Cargo.toml")), Some("toml"));

    let app = open_list(cx, &[file_tree_component::COMPONENT, HTML], Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 4);
    assert_eq!(app.tree(cx, |tree| tree.file_icon_of("a.html")), Some(Lucide::Star));
}
