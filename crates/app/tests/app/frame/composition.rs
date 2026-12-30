//! The composition seam: the window and the registry take a list of components; a test chooses its components by
//! handing a list, never by Cargo features. File tree absent means absent from the list.

use super::*;

use std::ffi::OsStr;
use component_set::Choices;
use contract::points::{ItemKind, NewItem};
use contract::{
    Component, Fault, ItemEnded, LaunchFacts, Notice, Point, PointId, Ports, RuntimeFault, RuntimeProblem, Start,
    WindowParts, WorkItem, check_composition,
};
use gpui_kit::component::IconName;
use ::frame::registry::{Launch, Registry, RegistryError};
use super::process_init::window_only;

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
    let facts = Arc::new(Helpers(helpers.path().to_path_buf()));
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

    let installed = tempfile::tempdir().unwrap();
    let helper = installed.path().join("render-helper");
    std::fs::write(&helper, "").unwrap();
    let executable = installed.path().join("ide");
    assert_ne!(executable.parent(), Some(std::env::current_dir().unwrap().as_path()));
    let facts = ExecutableLaunchFacts::new(Some(&executable));
    assert_eq!(facts.helper("render-helper"), helper);
    assert!(need_helper(&facts, "render-helper").is_ok());
}

// Break (bug): a helper is looked for without the ending its file has on this system, as `.exe` on Windows.
#[test]
fn launch_facts_look_for_the_helpers_file_with_the_systems_ending() {
    use ::frame::registry::ExecutableLaunchFacts;

    let installed = tempfile::tempdir().unwrap();
    let facts = ExecutableLaunchFacts::new(Some(&installed.path().join("ide")));
    for (ending, file) in [(".exe", "render-helper.exe"), ("", "render-helper")] {
        let named = |name: &str| format!("{name}{ending}");
        assert_eq!(facts.helper_file("render-helper", named), installed.path().join(file));
        assert_eq!(facts.helper_file("../render-helper", named), PathBuf::new());
    }
}

// Break (bug): the helper is looked for beside the link, where it is not, or beside a name that leads nowhere.
#[test]
fn launch_facts_of_a_linked_program_find_the_helper_beside_the_program() {
    use ::frame::registry::ExecutableLaunchFacts;

    let root = tempfile::tempdir().unwrap();
    let installed = root.path().canonicalize().unwrap().join("installed");
    std::fs::create_dir(&installed).unwrap();
    std::fs::write(installed.join("ide"), "").unwrap();
    let link = root.path().join("ide-link");
    std::os::unix::fs::symlink(installed.join("ide"), &link).unwrap();
    let facts = ExecutableLaunchFacts::resolved(Some(&link));
    assert_eq!(facts.helper("render-helper"), installed.join("render-helper"));

    let gone = root.path().join("gone/ide");
    assert_eq!(ExecutableLaunchFacts::resolved(Some(&gone)).helper("render-helper"), PathBuf::new());
}

// Break (bug): an open window that `brew upgrade` leaves without the folder of its version starts no terminal.
#[test]
fn launch_facts_through_homebrew_find_the_helper_after_an_upgrade() {
    use std::os::unix::fs::symlink;
    use ::frame::registry::ExecutableLaunchFacts;

    let root = tempfile::tempdir().unwrap();
    let prefix = root.path().canonicalize().unwrap();
    let opt = prefix.join("opt/simple-ide");
    std::fs::create_dir(prefix.join("opt")).unwrap();
    let install = |version: &str| {
        let version = prefix.join("Cellar/simple-ide").join(version);
        std::fs::create_dir_all(version.join("bin")).unwrap();
        for file in ["simple-ide", "render-helper"] {
            std::fs::write(version.join("bin").join(file), "").unwrap();
        }
        let _ = std::fs::remove_file(&opt);
        symlink(&version, &opt).unwrap();
        version
    };
    let old = install("0.9.0");
    let facts = ExecutableLaunchFacts::resolved(Some(&opt.join("bin/simple-ide")));
    install("0.9.1");
    std::fs::remove_dir_all(old).unwrap();
    assert!(need_helper(&facts, "render-helper").is_ok(), "{:?}", facts.helper("render-helper"));
}

// Break (bug): the empty or relative executable path allows a lookup of a same-named file in CWD.
#[test]
fn launch_checks_refuse_unavailable_and_relative_executable_bases() {
    use ::frame::registry::ExecutableLaunchFacts;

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

// Break (bug): facts without variables fall back to the process's environment and make a folder of the tester's.
#[test]
fn launch_facts_without_variables_have_no_runtime_folder() {
    use ::frame::registry::ExecutableLaunchFacts;

    struct HelpersOnly;
    impl LaunchFacts for HelpersOnly {
        fn helper(&self, _: &str) -> PathBuf {
            PathBuf::new()
        }
    }

    let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let own: Vec<PathBuf> = [
        var("XDG_RUNTIME_DIR").map(|dir| dir.join("simple-ide")),
        var("XDG_STATE_HOME").map(|dir| dir.join("simple-ide/run")),
        var("HOME").map(|dir| dir.join(".local/state/simple-ide/run")),
    ].into_iter().flatten().collect();
    let there = || own.iter().map(|folder| folder.symlink_metadata().is_ok()).collect::<Vec<_>>();
    let before = there();
    let executable = tempfile::tempdir().unwrap().path().join("ide");
    for facts in [ExecutableLaunchFacts::new(None), ExecutableLaunchFacts::new(Some(&executable))] {
        assert_eq!(facts.runtime(), Err(RuntimeProblem::NoPlace));
    }
    assert_eq!(HelpersOnly.runtime(), Err(RuntimeProblem::NoPlace));
    assert_eq!(there(), before);
}

/// Injected facts whose runtime folder is `<root>/simple-ide`.
fn runtime_under(root: &Path) -> ::frame::registry::ExecutableLaunchFacts {
    let variables = [("XDG_RUNTIME_DIR", root.as_os_str()), ("HOME", root.as_os_str())];
    ::frame::registry::ExecutableLaunchFacts::injected(Path::new(""), &variables)
}

// Break (bug): the folder comes from the process, is open to others, or is made once and not again after its removal.
#[test]
fn the_runtime_folder_is_made_private_and_again_after_its_removal() {
    use std::os::unix::fs::PermissionsExt;

    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("simple-ide");
    let facts = runtime_under(root.path());
    for _ in 0..2 {
        assert_eq!(facts.runtime(), Ok(folder.clone()));
        assert_eq!(std::fs::metadata(&folder).unwrap().permissions().mode() & 0o777, 0o700);
        std::fs::remove_dir(&folder).unwrap();
    }
}

// Break (bug): a folder that cannot be used is reported as usable or without its name, a link is followed, or the
// system's error text carries the path.
#[test]
fn an_unusable_runtime_folder_is_named_with_its_fault() {
    use std::os::unix::fs::PermissionsExt;

    let unusable = |root: &Path, fault| Err(RuntimeProblem::Unusable { folder: root.join("simple-ide"), fault });

    let with_file = tempfile::tempdir().unwrap();
    std::fs::write(with_file.path().join("simple-ide"), "").unwrap();
    assert_eq!(runtime_under(with_file.path()).runtime(), unusable(with_file.path(), RuntimeFault::NotAFolder));

    let with_link = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(tempfile::tempdir().unwrap().keep(), with_link.path().join("simple-ide")).unwrap();
    assert_eq!(runtime_under(with_link.path()).runtime(), unusable(with_link.path(), RuntimeFault::NotAFolder));

    let closed = tempfile::tempdir().unwrap();
    std::fs::set_permissions(closed.path(), std::fs::Permissions::from_mode(0o500)).unwrap();
    if std::fs::create_dir(closed.path().join("probe")).is_ok() {
        eprintln!("SKIPPED the refused row: the user ignores file modes (root)");
        return;
    }
    let refused = RuntimeFault::Refused(std::io::Error::from_raw_os_error(13).to_string());
    assert_eq!(runtime_under(closed.path()).runtime(), unusable(closed.path(), refused));
}

thread_local! {
    static KEPT: std::cell::RefCell<Vec<Arc<dyn LaunchFacts>>> = const { std::cell::RefCell::new(Vec::new()) };
}

const KEEPER: Component = part("tkeeper", |start| {
    start.contribute::<ItemKind>(ItemKind { new_item: NewItem::Open(keep_launch), ..kind("tkeeper") });
});

fn keep_launch(
    folder: &Path,
    parts: &WindowParts,
    ports: Ports,
    ended: ItemEnded,
    cx: &mut gpui_kit::App,
) -> Result<Box<dyn WorkItem>, Notice> {
    KEPT.with_borrow_mut(|kept| kept.push(ports.launch.clone()));
    let NewItem::Open(open) = kind("tkeeper").new_item else { unreachable!("the test kind opens an item") };
    open(folder, parts, ports, ended, cx)
}

// Break (bug): a window's ports carry other facts than the launch's own (a second capture, or empty ones).
#[gpui_kit::test]
fn a_component_that_keeps_the_ports_launch_has_the_launchs_own_facts(cx: &mut TestAppContext) {
    let source: Arc<dyn LaunchFacts> = Arc::new(crate::frame::test_facts(&[]));
    let launch = Launch::prepare(&[KEEPER], &Choices::all_on(), source.clone()).unwrap();
    cx.executor().allow_parking();
    cx.update(|cx| ::frame::test_support::init_prepared(cx, None, &launch));
    let (_guard, folder) = dir();
    let app = window_only(cx, Some(&folder));
    app.click("kind-tkeeper", cx);
    let kept = KEPT.with_borrow_mut(std::mem::take);
    assert_eq!(kept.len(), 1, "the test kind opened one item");
    assert!(Arc::ptr_eq(&kept[0], &source));
}

// Breaks (bug): the question to the shell misses variables, or the process's own environment leaks into the facts of
// a test.
#[test]
fn facts_give_exactly_the_variables_they_were_made_of() {
    use ::frame::registry::ExecutableLaunchFacts;

    let variables = [("HOME", OsStr::new("/h")), ("SHELL", OsStr::new("/s")), ("TOKEN", OsStr::new("t"))];
    let mut given = ExecutableLaunchFacts::injected(Path::new(""), &variables).vars();
    given.sort();
    assert_eq!(given, variables.map(|(name, value)| (name.into(), value.to_os_string())));
    assert!(ExecutableLaunchFacts::new(None).vars().is_empty());
}
