//! The conformance module against planted faults and the real components, the sample, the subset test and
//! the product list. The planted components are made here; the real ones are the test build's eight.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use component_set::Choices;
use contract::points::{ItemKind, NoFolderPhrase, SettingsPages, Shortcuts, SideView};
use contract::settings::{Levels, SettingsPageKind};
use contract::shortcuts::{self, Act, Keys, PerSystem, Row, ShortcutSet, WindowAct};
use contract::{Component, Contributes, Contributions, Lucide, Point, Start, VERSION};
use editor_points::Highlighter;
use file_tree_points::{FileIcon, FolderMenu};
use gpui_kit::TestAppContext;
use gpui_kit::component::IconName;
use terminal_points::ShellHost;

use super::check;
use crate::frame::assert_edges;
use crate::*;

const fn plant(
    id: &'static str,
    name: &'static str,
    requires: &'static [&'static str],
    replaces: Option<&'static str>,
    written_for: u32,
    contributes: &'static [Contributes],
    start: fn(&mut Start),
) -> Component {
    Component {
        id,
        name,
        icon: IconName::FolderOpen,
        written_for,
        can_run: None,
        keeps: None,
        requires,
        replaces,
        contributes,
        start,
    }
}

fn gives_nothing(_: &mut Start) {}

fn gives_phrase(start: &mut Start) {
    start.contribute::<NoFolderPhrase>("its zeta");
}

const PHRASE: &[Contributes] = &[Contributes { point: NoFolderPhrase::ID, what: "No-folder screen: a phrase" }];

const fn keyed(id: &'static str, key: &'static [&'static str]) -> Row {
    Row {
        id,
        section: shortcuts::WINDOW_KEYS,
        place: shortcuts::WINDOW,
        name: "Zeta",
        note: PerSystem::same(""),
        keys: Keys::Changeable { defaults: PerSystem::same(key), acts: &[Act::Window(WindowAct::FocusSideView)] },
    }
}

fn gives_a_bare_letter(start: &mut Start) {
    start.contribute::<Shortcuts>(ShortcutSet { rows: const { &[keyed("zeta", &["a"])] }, ..ShortcutSet::NONE });
}

fn gives_a_chord(start: &mut Start) {
    start.contribute::<Shortcuts>(ShortcutSet { rows: const { &[keyed("zeta", &["ctrl-alt-j"])] }, ..ShortcutSet::NONE });
}

const KEYS: &[Contributes] = &[Contributes { point: Shortcuts::ID, what: "Settings: a row" }];

/// The component the faults are planted in: `name` is unique in every list below, `id` is "zeta".
const ZETA: Component = plant("zeta", "Zeta Part", &[], None, VERSION, &[], gives_nothing);
/// Two bystanders, valid and unrelated.
const ETA: Component = plant("eta", "Eta Part", &[], None, VERSION, &[], gives_nothing);
const THETA: Component = plant("theta", "Theta Part", &[], None, VERSION, &[], gives_nothing);

/// Runs `check` on the component planted with a fault and on its repaired twin: the fault must fail the check and name
/// the author's component (by its name, and by its id when it has one); the repaired twin, in the same list shape, passes.
/// The twin proves the check is not simply failing everything.
fn assert_fault_found(what: &str, bad: &Component, bad_list: &[Component], fixed: &Component, fixed_list: &[Component]) {
    let message = check(bad, bad_list).expect_err(&format!("{what}: the planted fault passed the conformance check"));
    assert!(message.contains(bad.name), "{what}: the message does not name the component {:?}: {message:?}", bad.name);
    if !bad.id.is_empty() {
        assert!(message.contains(bad.id), "{what}: the message does not name the id {:?}: {message:?}", bad.id);
    }
    if let Err(message) = check(fixed, fixed_list) {
        panic!("{what}: the repaired component fails: {message}");
    }
}

// Breaks, per row (all bugs):
// - ids: the check is missing, run on the first of the twins only, or names no component; only an empty id or only
//   capitals are refused, or digits and hyphens are (the product's own "file-tree"): ids are the keys of the settings
//   file and of the registry.
// - version: `written_for` not compared, or only a lower value refused.
// - ids named: `requires` or `replaces` not looked up in the build's list, or a listed id refused.
// - cycles: none checked, only a self-requirement or a pair found (the chain is of three), or only `requires` followed
//   so that a pair replacing each other reaches the registry at start.
// - contributions: `start` gives one that `contributes` does not declare (who reads the declaration is
//   misled), or a declared one is never given.
#[test]
fn every_planted_fault_fails_and_names_the_component_and_its_repair_passes() {
    const TWIN: Component = plant("zeta", "Zeta Twin", &[], None, VERSION, &[], gives_nothing);
    const EMPTY: Component = plant("", "Zeta Part", &[], None, VERSION, &[], gives_nothing);
    const SPACED: Component = plant("zeta part", "Zeta Part", &[], None, VERSION, &[], gives_nothing);
    const CAPITALS: Component = plant("Zeta", "Zeta Part", &[], None, VERSION, &[], gives_nothing);
    const HYPHENATED: Component = plant("zeta-2", "Zeta Part", &[], None, VERSION, &[], gives_nothing);
    const ZERO: Component = plant("zeta", "Zeta Part", &[], None, 0, &[], gives_nothing);
    const LATER: Component = plant("zeta", "Zeta Part", &[], None, VERSION + 1, &[], gives_nothing);
    const NEEDS_GHOST: Component = plant("zeta", "Zeta Part", &["ghost"], None, VERSION, &[], gives_nothing);
    const NEEDS_ETA: Component = plant("zeta", "Zeta Part", &["eta"], None, VERSION, &[], gives_nothing);
    const ETA_NEEDS_THETA: Component = plant("eta", "Eta Part", &["theta"], None, VERSION, &[], gives_nothing);
    const THETA_NEEDS_ZETA: Component = plant("theta", "Theta Part", &["zeta"], None, VERSION, &[], gives_nothing);
    const REPLACES_GHOST: Component = plant("zeta", "Zeta Part", &[], Some("ghost"), VERSION, &[], gives_nothing);
    const REPLACES_ETA: Component = plant("zeta", "Zeta Part", &[], Some("eta"), VERSION, &[], gives_nothing);
    const ETA_REPLACES_ZETA: Component = plant("eta", "Eta Part", &[], Some("zeta"), VERSION, &[], gives_nothing);
    const REPLACES_ITSELF: Component = plant("zeta", "Zeta Part", &[], Some("zeta"), VERSION, &[], gives_nothing);
    const UNDECLARED: Component = plant("zeta", "Zeta Part", &[], None, VERSION, &[], gives_phrase);
    const DECLARED: Component = plant("zeta", "Zeta Part", &[], None, VERSION, PHRASE, gives_phrase);
    const NOT_GIVEN: Component = plant("zeta", "Zeta Part", &[], None, VERSION, PHRASE, gives_nothing);

    const BARE_LETTER: Component = plant("zeta", "Zeta Part", &[], None, VERSION, KEYS, gives_a_bare_letter);
    const CHORD: Component = plant("zeta", "Zeta Part", &[], None, VERSION, KEYS, gives_a_chord);

    type Planted = (&'static str, Component, &'static [Component], Component, &'static [Component]);
    let faults: &[Planted] = &[
        ("duplicate id", ZETA, &[ETA, ZETA, TWIN], ZETA, &[ETA, ZETA]),
        ("empty id", EMPTY, &[ETA, EMPTY], HYPHENATED, &[ETA, HYPHENATED]),
        ("id with a space", SPACED, &[ETA, SPACED], HYPHENATED, &[ETA, HYPHENATED]),
        ("id with capitals", CAPITALS, &[ETA, CAPITALS], HYPHENATED, &[ETA, HYPHENATED]),
        ("written_for 0", ZERO, &[ETA, ZERO], ZETA, &[ETA, ZETA]),
        ("written_for VERSION + 1", LATER, &[ETA, LATER], ZETA, &[ETA, ZETA]),
        ("unknown required id", NEEDS_GHOST, &[ETA, NEEDS_GHOST], NEEDS_ETA, &[ETA, NEEDS_ETA]),
        ("unknown replaced id", REPLACES_GHOST, &[ETA, REPLACES_GHOST], REPLACES_ETA, &[ETA, REPLACES_ETA]),
        ("requires cycle", NEEDS_ETA, &[NEEDS_ETA, ETA_NEEDS_THETA, THETA_NEEDS_ZETA], NEEDS_ETA, &[NEEDS_ETA, ETA_NEEDS_THETA, THETA]),
        ("replaces cycle", REPLACES_ETA, &[REPLACES_ETA, ETA_REPLACES_ZETA], REPLACES_ETA, &[REPLACES_ETA, ETA]),
        ("replaces itself", REPLACES_ITSELF, &[ETA, REPLACES_ITSELF], REPLACES_ETA, &[ETA, REPLACES_ETA]),
        ("undeclared contribution", UNDECLARED, &[ETA, UNDECLARED], DECLARED, &[ETA, DECLARED]),
        ("declared contribution not given", NOT_GIVEN, &[ETA, NOT_GIVEN], DECLARED, &[ETA, DECLARED]),
        ("a shortcut that stops typing", BARE_LETTER, &[ETA, BARE_LETTER], CHORD, &[ETA, CHORD]),
    ];
    for (what, bad, bad_list, fixed, fixed_list) in faults {
        assert_fault_found(what, bad, bad_list, fixed, fixed_list);
    }
    let message = check(&TWIN, &[ETA, ZETA, TWIN]).expect_err("the twin is as duplicate as the first");
    assert!(message.contains("Zeta Twin"), "{message:?}");
}

/// The test build's nine components: the product's eight and the sample.
const BUILD: &[Component] = &[
    editor_component::COMPONENT,
    file_tree_component::COMPONENT,
    terminal_component::COMPONENT,
    terminal_host_component::COMPONENT,
    updates_component::COMPONENT,
    sample_component::COMPONENT,
    claude_ide_component::COMPONENT,
    agent_tools_component::COMPONENT,
    git_component::COMPONENT,
];

// Breaks: a real component fails its own rules: a malformed id, `written_for` behind the contract, a contribution
// declared and not given (or given and not declared), or a check so strict (digits, hyphens, several declared points)
// that it refuses what the product ships. A bug in the component, or in the check. Names the failing component.
#[test]
fn all_nine_components_of_the_test_build_pass_the_module() {
    let failures: Vec<String> =
        BUILD.iter().filter_map(|component| check(component, BUILD).err().map(|message| format!("{}: {message}", component.id))).collect();
    assert!(failures.is_empty(), "{failures:#?}");
}

// Breaks: the sample gives nothing, or an item kind under another id, or declares it without giving it. A bug: the
// sample is the author's model of one item kind, one folder menu part, one highlighter, one file icon, one
// shortcut set and one Settings page.
#[test]
fn the_sample_declares_and_gives_one_contribution_to_each_of_its_six_points() {
    let declared: Vec<_> = sample_component::COMPONENT.contributes.iter().map(|c| c.point).collect();
    assert_eq!(declared, [ItemKind::ID, FolderMenu::ID, Highlighter::ID, FileIcon::ID, Shortcuts::ID, SettingsPages::ID]);
    let registry = ::frame::registry::Registry::start(&[sample_component::COMPONENT], &Choices::all_on()).expect("the sample starts alone");
    let kinds: Vec<&str> = registry.of::<ItemKind>().iter().map(|kind| kind.id).collect();
    assert_eq!(kinds, ["sample"]);
    assert_eq!(registry.of::<FolderMenu>().len(), 1);
    assert_eq!(registry.of::<Highlighter>().len(), 1);
    assert_eq!(registry.of::<FileIcon>().len(), 1);
    assert_eq!(registry.of::<Shortcuts>().len(), 1);
    let pages: Vec<_> = registry.of::<SettingsPages>().iter().map(|page| (page.id, page.title)).collect();
    assert_eq!(pages, [("sample", "Sample")]);
}

// Break (bug): two parts give one id or one key, or a row names a section or a place nobody gives, so a row is silently
// missing from Settings and does nothing.
#[test]
fn the_shortcuts_of_the_whole_build_have_no_fault_and_leave_no_row_out() {
    let registry = ::frame::registry::Registry::start(BUILD, &Choices::all_on()).expect("the build starts");
    assert_eq!(::frame::test_support::shortcut_faults(registry.of::<Shortcuts>()), Vec::<String>::new());
    let launch = ::frame::registry::Launch::prepare(BUILD, &Choices::all_on(), Arc::new(::frame::registry::ExecutableLaunchFacts::new(None)))
        .expect("the build passes its check");
    assert_eq!(::frame::test_support::shortcuts_left_out(&launch), Vec::<&str>::new());
    let sample = ::frame::test_support::shortcut_sections(&launch).into_iter().find(|(id, _)| *id == "sample");
    assert_eq!(sample, Some(("sample", vec!["new-sample"])));
}

// The nine of the product and the sample, counted: the same descriptors with a `start` that counts its calls and then runs the real one. The
// order is `IDS`.
const IDS: [&str; 9] =
    ["editor", "file-tree", "terminal", "updates", "sample", "claude-ide", "agent-tools", "git", "terminal-host"];
static STARTS: [AtomicUsize; 9] = [const { AtomicUsize::new(0) }; 9];

fn counted_editor(start: &mut Start) {
    STARTS[0].fetch_add(1, Ordering::SeqCst);
    (editor_component::COMPONENT.start)(start);
}
fn counted_tree(start: &mut Start) {
    STARTS[1].fetch_add(1, Ordering::SeqCst);
    (file_tree_component::COMPONENT.start)(start);
}
fn counted_terminal(start: &mut Start) {
    STARTS[2].fetch_add(1, Ordering::SeqCst);
    (terminal_component::COMPONENT.start)(start);
}
fn counted_updates(start: &mut Start) {
    STARTS[3].fetch_add(1, Ordering::SeqCst);
    (updates_component::COMPONENT.start)(start);
}
fn counted_sample(start: &mut Start) {
    STARTS[4].fetch_add(1, Ordering::SeqCst);
    (sample_component::COMPONENT.start)(start);
}
fn counted_claude_ide(start: &mut Start) {
    STARTS[5].fetch_add(1, Ordering::SeqCst);
    (claude_ide_component::COMPONENT.start)(start);
}
fn counted_agent_tools(start: &mut Start) {
    STARTS[6].fetch_add(1, Ordering::SeqCst);
    (agent_tools_component::COMPONENT.start)(start);
}
fn counted_git(start: &mut Start) {
    STARTS[7].fetch_add(1, Ordering::SeqCst);
    (git_component::COMPONENT.start)(start);
}
fn counted_terminal_host(start: &mut Start) {
    STARTS[8].fetch_add(1, Ordering::SeqCst);
    (terminal_host_component::COMPONENT.start)(start);
}

const COUNTED: &[Component] = &[
    Component { start: counted_editor, ..editor_component::COMPONENT },
    Component { start: counted_tree, ..file_tree_component::COMPONENT },
    Component { start: counted_terminal, ..terminal_component::COMPONENT },
    Component { start: counted_updates, ..updates_component::COMPONENT },
    Component { start: counted_sample, ..sample_component::COMPONENT },
    Component { start: counted_claude_ide, ..claude_ide_component::COMPONENT },
    Component { start: counted_agent_tools, ..agent_tools_component::COMPONENT },
    Component { start: counted_git, ..git_component::COMPONENT },
    Component { start: counted_terminal_host, ..terminal_host_component::COMPONENT },
];

// Breaks: a part assumes another is on. In one of the 256 sets the window has no first frame (a panic, no
// folder), posts a notice, calls `start` of a part the choices turned off (or twice for one that is on), draws an
// icon, a side bar or a terminal tab of an off part, or offers "New Terminal" with Terminal off. A bug. The sets with
// one part on are "the component alone", the sets with one off are "the component absent". The window is
// opened with a folder, so the work area, the strip and the side bar are all in play. Also caught: a
// window without the tree that cannot open another project, two Open Project… buttons, the field pushed right by a side
// bar that is not there, or "Nothing is open." and a hint to icons where no part can open anything.
// The host doubles the sets, so it is on in a few chosen ones only: all on, without the Editor and the tree, with
// Terminal alone, and without the Terminal it needs.
#[gpui_kit::test]
fn every_subset_of_the_eight_starts_in_the_test_frame(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let with_the_host = [0b1_1111_1111, 0b1_1111_1100, 0b1_0000_0100, 0b1_1111_1011];
    for set in (0..256u32).chain(with_the_host) {
        let chosen = |part: usize| set & (1 << part) != 0;
        let on = |part: usize| chosen(part) && (IDS[part] != "terminal-host" || chosen(2));
        let off: Vec<&str> = (0..IDS.len()).filter(|&part| !chosen(part)).map(|part| IDS[part]).collect();
        let which = format!("set {set}: off {off:?}");
        for counter in &STARTS {
            counter.store(0, Ordering::SeqCst);
        }
        let app = open_chosen(cx, COUNTED, &Choices::off(&off), Some(&folder));
        // A first frame: the window exists with the folder, whatever the set.
        assert!(!app.is_gone(cx), "{which}: the window is gone");
        assert_eq!(app.folder(cx), Some(folder.clone()), "{which}: the folder is not open");
        assert!(!app.title_bar(cx).is_empty(), "{which}: the title bar is empty");
        // No notice: nothing failed to start, nothing is missing.
        assert!(app.notices(cx).is_empty(), "{which}: a notice was posted: {:?}", app.notices(cx));
        // `start` once in the init and once in the window for a part that is on, never for one that is off.
        for part in 0..IDS.len() {
            let calls = STARTS[part].load(Ordering::SeqCst);
            // The process init builds the registry a window builds (one call), and the window builds its own (one call).
            assert_eq!(calls, 2 * usize::from(on(part)), "{which}: `start` of {} was called {calls} times", IDS[part]);
        }
        // What an off part shows or offers is absent; what an on part shows is there.
        assert_eq!(app.shows("kind-editor", cx), on(0), "{which}: the Editor icon in the strip");
        assert_eq!(app.has_tree(cx), on(1), "{which}: the side bar");
        assert_eq!(app.shows("header-name", cx), on(1), "{which}: the side bar's header");
        assert_eq!(app.shows("kind-terminal", cx), on(2), "{which}: the Terminal icon in the strip");
        assert_eq!(app.tabs(cx).iter().any(|tab| tab.starts_with("sh ")), on(2), "{which}: a terminal tab: {:?}", app.tabs(cx));
        assert_eq!(app.shows("kind-sample", cx), on(4), "{which}: the Sample icon in the strip");
        // This launch has no app home, so the button has nothing to switch: `components::agent_tools` looks at it.
        assert!(!app.shows("agent-tools", cx), "{which}: the agents' button in the title bar");
        if !on(2) {
            assert!(!app.shows("new-terminal-empty", cx), "{which}: New Terminal is offered");
            let lines = app.empty_lines(cx);
            assert!(lines.iter().all(|line| !line.to_lowercase().contains("terminal")), "{which}: the empty state names Terminal: {lines:?}");
        }
        let declares = |point: contract::PointId| (0..COUNTED.len()).any(|part| on(part) && COUNTED[part].contributes.iter().any(|c| c.point == point));
        let buttons = app.all_edges("open-project", cx);
        assert_eq!(buttons.len(), 1, "{which}: Open Project… buttons: {buttons:?}");
        // The gear stands before it.
        let left = if cfg!(target_os = "macos") { 112. } else { 44. };
        assert_edges(&format!("{which}: the title bar's button"), buttons[0], (left, 3.5, left + 28., 25.5));
        if !declares(SideView::ID) {
            assert_edges(&format!("{which}: the field"), app.edges_of("field", cx), (0., 30., 1280., 770.));
            if let Some(tab) = app.tabs(cx).first() {
                assert_eq!(app.edges_of(app.numbered("tab", tab, cx), cx).0, 6., "{which}: the first tab's left edge");
            }
        }
        let lines = app.empty_lines(cx);
        let nothing = "Nothing can open here: every part that opens in this area is off.";
        if declares(ItemKind::ID) {
            assert!(lines.iter().all(|line| line != nothing), "{which}: {lines:?}");
        } else {
            assert_eq!(lines, [nothing], "{which}");
        }
        // The files and shells of 256 windows are more than one process may have open.
        cx.update_window(app.window.into(), |_, window, _| window.remove_window()).unwrap();
        cx.run_until_parked();
    }
}

// Breaks: a component is added to the product's list and not to the hand-copied `BUILD`, so the conformance tests never
// see it. A bug in the test build's list. Green when the lists agree.
#[test]
fn every_component_of_the_product_list_is_in_the_conformance_build() {
    let build: Vec<&str> = BUILD.iter().map(|component| component.id).collect();
    for component in simple_ide::COMPONENTS {
        assert!(build.contains(&component.id), "{:?} is in the product's COMPONENTS but not in the conformance BUILD {build:?}", component.id);
    }
}

// Breaks: a component's feature leaves `default`, so the released program silently comes without it. A bug.
#[test]
fn the_default_build_has_the_eight_components() {
    let ids: Vec<&str> = simple_ide::COMPONENTS.iter().map(|component| component.id).collect();
    assert_eq!(ids, ["agent-tools", "claude-ide", "editor", "file-tree", "git", "terminal", "terminal-host", "updates"]);
}

// Breaks (bug): every restart ends the shells, because the host's row is looked for under another name; or a second
// part takes the point in silence.
#[test]
fn one_part_of_the_product_gives_the_shell_host_and_under_its_own_id() {
    let declaring: Vec<&Component> = simple_ide::COMPONENTS
        .iter()
        .filter(|component| component.contributes.iter().any(|contributes| contributes.point == ShellHost::ID))
        .collect();
    let [component] = declaring.as_slice() else { panic!("{} parts declare the point", declaring.len()) };
    let mut given = Start::new();
    (component.start)(&mut given);
    let given = Contributions::new(given.into_contributions());
    let named: Vec<&str> = given.of::<ShellHost>().iter().map(|program| program.component).collect();
    assert_eq!(named, [component.id]);
}

// Breaks (bug): a build that ships the host's part without Terminal.
#[test]
fn a_list_with_the_terminals_host_and_without_terminal_is_refused() {
    assert_eq!(
        contract::check_composition(&[terminal_host_component::COMPONENT]),
        Err(contract::Fault::UnknownRequired { component: "terminal-host", required: "terminal" })
    );
}

// Break (bug): conformance ignores the prerequisite, calls start before checking, or checks again before returning.
#[test]
fn launch_checks_in_conformance_report_the_fault_before_starting() {
    use std::cell::RefCell;
    use super::check_with_facts;

    thread_local! {
        static EVENTS: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    }
    const CHECKED: Component = Component {
        keeps: None,
        can_run: Some(|facts| {
            EVENTS.with_borrow_mut(|events| events.push("check"));
            need_helper(facts, "render-helper")
        }),
        start: |_| EVENTS.with_borrow_mut(|events| events.push("start")),
        ..ZETA
    };

    let helpers = tempfile::tempdir().unwrap();
    let facts = Helpers(helpers.path().to_path_buf());
    let diagnostic = check_with_facts(&CHECKED, &[ETA, CHECKED], &facts).expect_err("the helper is absent");
    assert!(diagnostic.contains("Zeta Part"), "{diagnostic}");
    assert!(diagnostic.contains("its helper is missing"), "{diagnostic}");
    assert_eq!(EVENTS.with_borrow_mut(std::mem::take), ["check"]);

    std::fs::write(helpers.path().join("render-helper"), "").unwrap();
    check_with_facts(&CHECKED, &[ETA, CHECKED], &facts).expect("the same descriptor works with its helper");
    assert_eq!(EVENTS.with_borrow_mut(std::mem::take), ["check", "start"]);
}

// Break (bug): migrating either default opts an ordinary sample item into a single-panel or icon-only kind.
#[gpui_kit::test]
fn a_sample_item_keeps_its_ordinary_text_tab(cx: &mut TestAppContext) {
    let registry = ::frame::registry::Registry::start(&[sample_component::COMPONENT], &Choices::all_on()).unwrap();
    let kind = &registry.of::<ItemKind>()[0];
    assert!(!kind.single_panel, "existing sample still permits split panels");
    let contract::points::NewItem::Open(open) = kind.new_item else {
        panic!("sample opens a work item");
    };
    let scratch = tempfile::tempdir().unwrap();
    cx.update(|cx| {
        let item = open(
            scratch.path(),
            &contract::WindowParts::new(),
            crate::frame::bare_ports(cx),
            contract::ItemEnded::new(|_| {}),
            cx,
        ).expect("sample work item");
        let look = item.tab(cx);
        assert_eq!(look.label, "Sample");
        assert_eq!(look.icon_only, None);
        assert_eq!(look.lead, None);
    });
}

fn gives_a_page_of_the_frame(start: &mut Start) {
    start.contribute::<SettingsPages>(SettingsPageKind {
        id: "shortcuts",
        title: "Zeta",
        icon: Lucide::File,
        order: 900,
        levels: Levels::Global,
        make: |_, _, _| unreachable!("no window is made"),
    });
}

// Break (bug): a component's page takes the id of the frame's own, and what the frame tells that page is lost.
#[test]
fn a_settings_page_with_the_id_of_the_frames_own_is_refused() {
    const PAGE: &[Contributes] = &[Contributes { point: SettingsPages::ID, what: "Settings: the Zeta page" }];
    let build = [plant("zeta", "Zeta", &[], None, VERSION, PAGE, gives_a_page_of_the_frame)];
    let told = check(&build[0], &build).expect_err("the id is taken");
    assert!(told.contains("Settings page is not unique"), "{told}");
}
