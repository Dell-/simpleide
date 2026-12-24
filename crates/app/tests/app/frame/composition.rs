//! The composition seam: the window and the registry take a list of components; a test chooses its components by
//! handing a list, never by Cargo features. File tree absent means absent from the list.

use super::*;

use component_set::Choices;
use contract::{Component, Fault, Point, PointId, Start, check_composition};
use gpui_kit::component::IconName;
use ::frame::registry::{Registry, RegistryError};

/// A point of the tests' own: contributions are plain strings.
struct Tag;
impl Point for Tag {
    const ID: PointId = PointId { host: "test", name: "tag" };
    type Contribution = &'static str;
}

/// A second point, to see that contributions are kept per point.
struct Other;
impl Point for Other {
    const ID: PointId = PointId { host: "test", name: "other" };
    type Contribution = u32;
}

const fn component(id: &'static str, requires: &'static [&'static str], start: fn(&mut Start)) -> Component {
    Component {
        id,
        name: id,
        icon: IconName::FolderOpen,
        written_for: contract::VERSION,
        can_run: None,
        keeps: None,
        requires,
        replaces: None,
        contributes: &[],
        start,
    }
}

/// Terminal alone: "File tree absent".
const NO_TREE: &[Component] = &[terminal_component::COMPONENT];

const A: Component = component("a", &[], |start| {
    start.contribute::<Tag>("a");
    start.contribute::<Other>(1);
});
const B: Component = component("b", &[], |start| start.contribute::<Tag>("b"));
const C: Component = component("c", &[], |start| start.contribute::<Tag>("c"));
const D_NEEDS_A: Component = component("d", &["a"], |_| {});
const E_NEEDS_GHOST: Component = component("e", &["ghost"], |_| {});

// Breaks: the registry starts components in the list's order. A bug (contributions are in component-id
// order, the same at every launch). Also kills: a contribution filed under the wrong point (`of::<Tag>` must not hold
// `Other`'s value), and a registry that drops contributions.
#[test]
fn components_start_in_id_order_whatever_the_lists_order() {
    let shuffled = Registry::start(&[C, A, B], &Choices::all_on()).expect("a valid list starts");
    assert_eq!(shuffled.started(), ["a", "b", "c"]);
    assert_eq!(shuffled.of::<Tag>(), ["a", "b", "c"]);
    assert_eq!(shuffled.of::<Other>(), [1]);
    let sorted = Registry::start(&[A, B, C], &Choices::all_on()).expect("a valid list starts");
    assert_eq!(sorted.of::<Tag>(), shuffled.of::<Tag>());
}

// Breaks: the registry calls `start` for a part the choices turned off. A bug: an off part would
// contribute and run. Also kills: the choices read but the off part still listed in `started()`; the part's
// contribution filed anyway; a start order that changes when a part is off.
#[test]
fn a_part_the_choices_turned_off_is_not_started() {
    let registry = Registry::start(&[C, A, B], &Choices::off(&["b", "ghost"])).expect("a valid list starts");
    assert_eq!(registry.started(), ["a", "c"]);
    assert_eq!(registry.of::<Tag>(), ["a", "c"], "b's start never ran, so b gave nothing");
    assert_eq!(registry.of::<Other>(), [1]);
}

// Breaks: only the part the user switched off goes; the part that requires it still starts (and cannot work). A bug
// (off takes its dependents; `resolve` is the one authority, the registry does not re-derive it).
#[test]
fn a_part_that_requires_an_off_part_is_not_started_either() {
    let registry = Registry::start(&[A, D_NEEDS_A], &Choices::off(&["a"])).expect("a valid list starts");
    assert!(registry.started().is_empty(), "d needs a: {:?}", registry.started());
    assert!(registry.of::<Tag>().is_empty());
}

// A `const`: the composition check must be a `const fn` (the product asserts its list at build time). Breaks: the check
// is not `const`: this does not compile. A bug.
const GOOD_LIST: Result<(), Fault> = check_composition(&[A, B, D_NEEDS_A]);

// Breaks: the check passes a good list (also when `requires` names an id that is in the list), or a bad list is not
// found: a duplicate id, an unknown required id. A bug: a bad list would be found at run time only.
#[test]
fn the_composition_check_finds_a_duplicate_and_an_unknown_requirement_and_passes_a_good_list() {
    assert_eq!(GOOD_LIST, Ok(()));
    assert_eq!(check_composition(&[]), Ok(()));
    assert_eq!(check_composition(&[A, B, A]), Err(Fault::DuplicateId("a")));
    assert_eq!(
        check_composition(&[A, E_NEEDS_GHOST]),
        Err(Fault::UnknownRequired { component: "e", required: "ghost" })
    );
    // The requirement is on an id of the list, wherever it stands in the list.
    assert_eq!(check_composition(&[D_NEEDS_A, A]), Ok(()));
}

// Breaks: the no-folder screen needs the tree, or choosing a folder builds one anyway. A bug.
#[gpui_kit::test]
fn with_no_file_tree_the_no_folder_screen_opens_a_folder_without_a_side_bar(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, NO_TREE, None);
    assert!(app.shows("open-folder-primary", cx));
    assert!(!app.shows("header-name", cx));
    app.click("open-folder-primary", cx);
    app.choose(&folder, cx);
    assert_eq!(app.folder(cx), Some(folder));
    assert!(!app.shows("header-name", cx), "still no side bar");
}

// Breaks: the body is chosen by the side view, so with File tree absent and a folder open the window draws the no-folder
// screen and hides the terminals. A bug: no side bar means the tab strip and terminals from x 0.
// Asserts what is drawn: a tab element in the frame, the no-folder screen's button gone.
#[gpui_kit::test]
fn with_no_file_tree_an_open_folder_draws_the_terminal_not_the_no_folder_screen(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, NO_TREE, Some(&folder));
    app.frame(cx);
    assert_eq!(app.folder(cx), Some(folder));
    assert!(!app.shows("header-name", cx), "no side bar");
    assert!(!app.shows("open-folder-primary", cx), "the no-folder screen is drawn over an open folder");
    let tabs = app.tabs(cx);
    let first = tabs.first().expect("a terminal tab exists");
    assert!(app.shows(app.numbered("tab", first, cx), cx), "the tab {first:?} is not drawn");
}

// Break (bug): preparation calls a descriptor before it discovers malformed composition or catalogue data.
#[test]
fn launch_checks_wait_for_composition_and_catalogue_validation() {
    use std::cell::Cell;
    use ::frame::registry::Launch;

    thread_local! {
        static CALLS: Cell<usize> = const { Cell::new(0) };
    }

    const CHECKED: Component = Component {
        keeps: None,
        can_run: Some(|_| { CALLS.with(|calls| calls.set(calls.get() + 1)); Ok(()) }),
        ..A
    };
    const BROKEN: Component = Component { replaces: Some("not-in-build"), ..B };
    let helpers = tempfile::tempdir().unwrap();
    let facts = std::rc::Rc::new(Helpers(helpers.path().to_path_buf()));
    let choices = Choices::all_on();

    let catalogue_fault = Launch::prepare(&[CHECKED, BROKEN], &choices, facts.clone());
    let composition_fault = Launch::prepare(&[CHECKED, CHECKED], &choices, facts.clone());
    let bad_input_calls = CALLS.with(Cell::get);
    assert!(Launch::prepare(&[CHECKED, B], &choices, facts).is_ok());
    let valid_input_calls = CALLS.with(Cell::get) - bad_input_calls;
    assert!(matches!(catalogue_fault, Err(RegistryError::Catalogue(_))));
    assert!(matches!(composition_fault, Err(RegistryError::Composition(Fault::DuplicateId("a")))));
    assert_eq!(bad_input_calls, 0, "invalid inputs must never call a descriptor");
    assert_eq!(valid_input_calls, 1, "the valid control has a real callback");
}

// Break (bug): use CWD, the path of the executable itself, or another directory as the helper's base.
#[test]
fn launch_checks_find_an_ordinary_helper_beside_the_captured_executable() {
    use ::frame::registry::ExecutableLaunchFacts;
    use contract::LaunchFacts;

    let installed = tempfile::tempdir().unwrap();
    let helper = installed.path().join("render-helper");
    std::fs::write(&helper, "").unwrap();
    let executable = installed.path().join("ide");
    assert_ne!(executable.parent(), Some(std::env::current_dir().unwrap().as_path()));
    let facts = ExecutableLaunchFacts::new(Some(&executable));
    assert_eq!(facts.helper("render-helper"), helper);
    assert!(need_helper(&facts, "render-helper").is_ok());
}

// Break (bug): the empty or relative executable path allows a lookup of a same-named file in CWD.
#[test]
fn launch_checks_refuse_unavailable_and_relative_executable_bases() {
    use ::frame::registry::ExecutableLaunchFacts;
    use contract::LaunchFacts;

    // Cargo runs the test from its package directory. The manifest is a real same-named decoy file.
    assert!(Path::new("Cargo.toml").is_file());
    let cwd = std::env::current_dir().unwrap();
    for executable in [None, Some(Path::new("")), Some(Path::new("ide")), Some(Path::new("subdir/ide"))] {
        let facts = ExecutableLaunchFacts::new(executable);
        assert_eq!(facts.helper("Cargo.toml"), PathBuf::new(), "{executable:?}");
        assert!(need_helper(&facts, "Cargo.toml").is_err(), "{executable:?}");
    }
    assert_eq!(std::env::current_dir().unwrap(), cwd);
}

// Break (bug): joining a name with separators, a special component or an absolute path escapes the helper-name contract.
#[test]
fn launch_checks_refuse_paths_in_place_of_an_ordinary_helper_name() {
    use ::frame::registry::ExecutableLaunchFacts;
    use contract::LaunchFacts;

    let installed = tempfile::tempdir().unwrap();
    let executable = installed.path().join("ide");
    let facts = ExecutableLaunchFacts::new(Some(&executable));
    let absolute = installed.path().join("render-helper");
    for name in [
        "", ".", "..", "dir/render-helper", "../render-helper", "render-helper/", absolute.to_str().unwrap(), "a\\b",
        "helper:stream", "helper\0name",
    ] {
        assert_eq!(facts.helper(name), PathBuf::new(), "{name:?}");
    }
    assert_eq!(ExecutableLaunchFacts::new(executable.ancestors().last()).helper("render-helper"), PathBuf::new());
}
