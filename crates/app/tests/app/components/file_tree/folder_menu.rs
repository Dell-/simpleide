//! The tree's folder-menu point (`file_tree_points::FolderMenu`), the secondary click and Shift+F10 on a folder
//! row. Test components of the tests' own contribute to the point and record what
//! the tree asks of them; the tree is the real one. Menu rows are read through the tree's
//! `test-support` queries (`menu_shown`, `menu_row`, `menu_at`); pointer positions are chosen here, in window pixels.

use std::cell::RefCell;

use contract::{App, Component, Contributes, Contributions, Point, Ports, Start, WindowParts};
use file_tree_points::{EntryState, FolderMenu, FolderMenuPart, MenuContent, MenuEntry, MenuKey};
use gpui_kit::component::IconName;
use gpui_kit::{AnyWindowHandle, Bounds, FocusHandle, Keystroke, Pixels, rgb};
use theme::menu::ShownRow;

use super::*;

/// The rows the tree itself puts above the contributions' in every menu.
pub(super) const OWN: [&str; 12] = [
    "New File...",
    "New Folder...",
    "Open in Terminal",
    "Open with Agent",
    "Copy",
    "Paste",
    "Copy Name",
    "Copy Path",
    "Copy Relative Path",
    "Hide",
    "Rename...",
    "Delete",
];

// --- the test components: recording parts, state in thread-locals (each test runs on its own thread) ---

#[derive(Clone, Debug, PartialEq)]
struct Used {
    part: usize,
    folder: PathBuf,
    key: MenuKey,
    /// The `Ports` given are the window's (the same contribution storage).
    own_ports: bool,
    /// When `used` ran the tree's menu was closed (and the tree was not being updated: reading it would panic).
    closed: bool,
    parts: usize,
}

#[derive(Default)]
struct Probe;

/// State a contribution holds in an entity (the menu's rows follow it).
struct Switch {
    on: bool,
}

thread_local! {
    static ENTRIES: RefCell<[Vec<MenuEntry>; 2]> = const { RefCell::new([Vec::new(), Vec::new()]) };
    static OPENED: RefCell<Vec<(usize, PathBuf, usize)>> = const { RefCell::new(Vec::new()) };
    static USED: RefCell<Vec<Used>> = const { RefCell::new(Vec::new()) };
    static TREE: RefCell<Option<Entity<TreeView>>> = const { RefCell::new(None) };
    static WINDOW: RefCell<Option<Contributions>> = const { RefCell::new(None) };
    static SWITCH: RefCell<Option<Entity<Switch>>> = const { RefCell::new(None) };
    /// A stand-in for what an act opens and focuses (such as a new terminal tab): `used` focuses it.
    static TAKES_FOCUS: RefCell<Option<(AnyWindowHandle, FocusHandle)>> = const { RefCell::new(None) };
}

fn parts_id(parts: &WindowParts) -> usize {
    Rc::as_ptr(&parts.get::<Probe>()) as usize
}

fn opened<const N: usize>(folder: &Path, parts: &WindowParts, _: &Ports, _: &mut App) {
    OPENED.with_borrow_mut(|log| log.push((N, folder.to_path_buf(), parts_id(parts))));
}

fn entries<const N: usize>(_: &Path, _: &WindowParts, _: &Ports, cx: &App) -> Vec<MenuEntry> {
    if N == 0
        && let Some(on) = SWITCH.with_borrow(|s| s.as_ref().map(|s| s.read(cx).on))
    {
        return vec![act(if on { "Pause" } else { "Resume" }, 1)];
    }
    ENTRIES.with_borrow(|plans| plans[N].clone())
}

fn used<const N: usize>(folder: &Path, key: MenuKey, parts: &WindowParts, ports: &Ports, cx: &mut App) {
    let closed = TREE.with_borrow(|tree| tree.as_ref().is_none_or(|tree| tree.read(cx).menu_shown(cx).is_empty()));
    let own_ports = WINDOW.with_borrow(|window| {
        window.as_ref().is_some_and(|window| window.shares_storage_with(&ports.contributions))
    });
    if let Some((window, target)) = TAKES_FOCUS.with_borrow(Clone::clone) {
        cx.update_window(window, |_, window, cx| window.focus(&target, cx)).unwrap();
    }
    USED.with_borrow_mut(|log| {
        log.push(Used { part: N, folder: folder.to_path_buf(), key, own_ports, closed, parts: parts_id(parts) })
    });
}

fn start<const N: usize>(start: &mut Start) {
    start.contribute::<FolderMenu>(FolderMenuPart { opened: opened::<N>, entries: entries::<N>, used: used::<N> });
}

const fn part<const N: usize>(id: &'static str) -> Component {
    Component {
        id,
        name: id,
        icon: IconName::FolderOpen,
        written_for: contract::VERSION,
        can_run: None,
        keeps: None,
        requires: &[],
        replaces: None,
        contributes: &[Contributes { point: FolderMenu::ID, what: "Folder menu: test entries" }],
        start: start::<N>,
    }
}

const PART_A: Component = part::<0>("a-menu");
const PART_B: Component = part::<1>("b-menu");
/// No contribution to the point.
const NONE: &[Component] = &[file_tree_component::COMPONENT, terminal_component::COMPONENT];
/// One contributing component.
const ONE: &[Component] = &[file_tree_component::COMPONENT, terminal_component::COMPONENT, PART_A];
/// Two, listed in the reverse of their id order.
const TWO: &[Component] = &[file_tree_component::COMPONENT, terminal_component::COMPONENT, PART_B, PART_A];

fn act(label: &'static str, key: u32) -> MenuEntry {
    MenuEntry { label, icon: None, state: EntryState::Enabled, content: MenuContent::Act(MenuKey(key)) }
}

fn off(label: &'static str, reason: &'static str, key: u32) -> MenuEntry {
    MenuEntry { label, icon: None, state: EntryState::Disabled(reason), content: MenuContent::Act(MenuKey(key)) }
}

fn group(label: &'static str, entries: Vec<MenuEntry>) -> MenuEntry {
    MenuEntry { label, icon: None, state: EntryState::Enabled, content: MenuContent::Group(entries) }
}

fn used_log() -> Vec<Used> {
    USED.with_borrow(|log| log.clone())
}

fn opened_log() -> Vec<(usize, PathBuf)> {
    OPENED.with_borrow(|log| log.iter().map(|(part, folder, _)| (*part, folder.clone())).collect())
}

// --- the window: src (with inner), tests, a link to tests, a broken link, a file ---

fn project() -> (tempfile::TempDir, PathBuf) {
    let (guard, folder) = dir();
    std::fs::create_dir_all(folder.join("src/inner")).unwrap();
    std::fs::create_dir(folder.join("tests")).unwrap();
    std::fs::write(folder.join("src/main.rs"), "").unwrap();
    std::fs::write(folder.join("a.txt"), "").unwrap();
    std::os::unix::fs::symlink("tests", folder.join("to_tests")).unwrap();
    std::os::unix::fs::symlink("gone", folder.join("broken")).unwrap();
    (guard, folder)
}

fn reset(plans: [Vec<MenuEntry>; 2]) {
    ENTRIES.set(plans);
    OPENED.take();
    USED.take();
    SWITCH.take();
    TAKES_FOCUS.take();
}

/// The window of `components` over `project()`, the test parts' plans set; the first part's plan is `plan`.
fn window(
    cx: &mut TestAppContext,
    components: &'static [Component],
    plans: [Vec<MenuEntry>; 2],
) -> (tempfile::TempDir, PathBuf, Fixture) {
    reset(plans);
    let (guard, folder) = project();
    let app = open_list(cx, components, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 5);
    app.frame(cx);
    let tree = cx.update(|cx| app.tree_view(cx));
    TREE.set(tree);
    WINDOW.set(Some(app.ports(cx).contributions));
    (guard, folder, app)
}

fn one_act() -> [Vec<MenuEntry>; 2] {
    [vec![act("Here", 1)], Vec::new()]
}

/// The middle of the first level's row `k`, for a menu which opened with its top-left at `at`.
pub(super) fn own_row_point(at: (f32, f32), k: usize) -> (f32, f32) {
    let lines = [2, 4, 6, 9, 10, OWN.len()].iter().filter(|first| **first <= k).count();
    (at.0 + 30., at.1 + 18. + 28. * k as f32 + 9. * lines as f32)
}

impl Fixture {
    pub(super) fn menu_row_of(&self, name: &str, cx: &mut TestAppContext) -> usize {
        self.tree(cx, TreeView::lines).iter().position(|line| line == name).unwrap_or_else(|| panic!("no row {name}"))
    }

    /// A point `dx` right of the row's left edge, in its middle.
    pub(super) fn row_point(&self, name: &str, dx: f32, cx: &mut TestAppContext) -> (f32, f32) {
        self.frame(cx);
        let bounds = self.bounds_of(("row", self.menu_row_of(name, cx)), cx);
        (f32::from(bounds.left()) + dx, f32::from(bounds.top()) + 17.)
    }

    pub(super) fn mouse_press_at(&self, button: MouseButton, at: (f32, f32), cx: &mut TestAppContext) {
        let at = point(px(at.0), px(at.1));
        let mut window = VisualTestContext::from_window(self.window.into(), cx);
        window.simulate_mouse_move(at, None, Modifiers::default());
        window.simulate_mouse_down(at, button, Modifiers::default());
        window.simulate_mouse_up(at, button, Modifiers::default());
        window.run_until_parked();
        self.frame(cx);
    }

    pub(crate) fn right_at(&self, at: (f32, f32), cx: &mut TestAppContext) {
        self.mouse_press_at(MouseButton::Right, at, cx);
    }

    pub(super) fn left_at(&self, at: (f32, f32), cx: &mut TestAppContext) {
        self.mouse_press_at(MouseButton::Left, at, cx);
    }

    /// A secondary click on the named row, 100 px in; returns the pointer.
    pub(crate) fn right_click_row(&self, name: &str, cx: &mut TestAppContext) -> (f32, f32) {
        let at = self.row_point(name, 100., cx);
        self.right_at(at, cx);
        at
    }

    pub(crate) fn menu_levels(&self, cx: &mut TestAppContext) -> Vec<Vec<ShownRow>> {
        cx.update(|cx| self.tree_view(cx).map_or_else(Vec::new, |tree| tree.read(cx).menu_shown(cx)))
    }

    pub(crate) fn menu_labels(&self, level: usize, cx: &mut TestAppContext) -> Vec<String> {
        self.menu_levels(cx).get(level).unwrap_or_else(|| panic!("menu level {level} is not open")).iter().map(|row| row.label.clone()).collect()
    }

    pub(super) fn menu_highlighted(&self, cx: &mut TestAppContext) -> Vec<(usize, usize)> {
        let mut found = Vec::new();
        for (level, rows) in self.menu_levels(cx).iter().enumerate() {
            found.extend(rows.iter().enumerate().filter(|(_, row)| row.highlighted).map(|(k, _)| (level, k)));
        }
        found
    }

    pub(super) fn menu_row(&self, cx: &mut TestAppContext) -> Option<String> {
        cx.update(|cx| self.tree_view(cx).and_then(|tree| tree.read(cx).menu_row()))
    }

    pub(super) fn menu_at(&self, cx: &mut TestAppContext) -> Option<(f32, f32)> {
        cx.update(|cx| self.tree_view(cx).expect("a tree").read(cx).menu_at())
    }

    pub(super) fn menu_is_open(&self, cx: &mut TestAppContext) -> bool {
        !self.menu_levels(cx).is_empty()
    }

    /// A click on row `k` of the menu's first level, which opened with its top-left at `at` (rows are 28 px, a line between
    /// two groups takes 9).
    pub(super) fn click_own_row(&self, at: (f32, f32), k: usize, cx: &mut TestAppContext) {
        self.left_at(own_row_point(at, k), cx);
    }

    /// Moves the pointer, with no button down.
    pub(super) fn point_at(&self, at: (f32, f32), cx: &mut TestAppContext) {
        let mut window = VisualTestContext::from_window(self.window.into(), cx);
        window.simulate_mouse_move(point(px(at.0), px(at.1)), None, Modifiers::default());
        window.run_until_parked();
        self.frame(cx);
    }

    /// The names of the tree rows painted with the hover fill.
    pub(super) fn lit_rows(&self, cx: &mut TestAppContext) -> Vec<String> {
        let lines = self.tree(cx, TreeView::lines);
        let rows: Vec<_> = (0..lines.len()).map(|index| self.bounds_of(("row", index), cx)).collect();
        cx.update_window(self.window.into(), |_, window, _| {
            let scale = window.scale_factor();
            let quads = window.painted_quads();
            let lit = |row: &Bounds<Pixels>| {
                quads.iter().any(|quad| quad.background == rgb(theme::LIST_HOVER).into() && quad.bounds == row.scale(scale))
            };
            lines.into_iter().zip(&rows).filter(|(_, row)| lit(row)).map(|(name, _)| name).collect()
        })
        .unwrap()
    }

    /// A click on the `k`th row of the contributions, which come after the tree's own rows.
    fn click_menu_row(&self, at: (f32, f32), k: usize, cx: &mut TestAppContext) {
        self.click_own_row(at, OWN.len() + k, cx);
    }

    /// The first level's labels after the tree's own rows: what the contributions gave.
    pub(super) fn contributed(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.menu_labels(0, cx).split_off(OWN.len())
    }

    /// Down presses that bring the highlight from the keyboard's first row (the tree's own first) to the contributions'.
    pub(super) fn down_to_contributions(&self, cx: &mut TestAppContext) {
        for _ in 0..OWN.len() {
            self.tap("down", cx);
        }
    }

    pub(super) fn lines(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.tree(cx, TreeView::lines)
    }

    pub(super) fn tap(&self, key: &'static str, cx: &mut TestAppContext) {
        self.press_key(key, cx);
        self.frame(cx);
    }

    pub(super) fn press_all(&self, keys: &[&'static str], cx: &mut TestAppContext) {
        for key in keys {
            self.tap(key, cx);
        }
    }
}

// Breaks (bug): the menu is one unbroken list, or a line is drawn inside a group.
#[gpui_kit::test]
fn a_line_parts_the_groups_of_the_menu_and_nothing_parts_the_rows_of_one(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = window(cx, ONE, one_act());
    app.right_click_row("src", cx);
    let mut gap = |above: &'static str, below: &'static str| {
        f32::from(app.bounds_of(below, cx).top()) - f32::from(app.bounds_of(above, cx).bottom())
    };
    for (above, below) in [("new-folder", "open-in-terminal"), ("open-with-agent", "copy"), ("paste", "copy-name"), ("copy-relative-path", "hide"), ("hide", "rename")] {
        assert_eq!(gap(above, below), 9., "{above} | {below}");
    }
    for (above, below) in [("new-file", "new-folder"), ("open-in-terminal", "open-with-agent"), ("copy", "paste"), ("rename", "delete")] {
        assert_eq!(gap(above, below), 0., "{above}, {below}");
    }
}

// --- a secondary press does not do what the left press does ---

// Breaks (bug): the right press reaches the left path: the tree takes the focus, the row is selected or the folder
// toggles (a menu click moving the user's focus or opening the folder). GPUI delivers the press to the
// row; the tree's own `on_click` must not run for it.
#[gpui_kit::test]
fn a_secondary_press_on_a_folder_row_neither_focuses_nor_selects_nor_toggles(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = window(cx, ONE, one_act());
    let before = app.lines(cx);
    assert!(!app.tree_has_focus(cx), "the terminal has the focus");
    app.right_click_row("src", cx);
    app.tap("escape", cx);
    assert_eq!(app.lines(cx), before, "src did not open");
    assert_eq!(app.selected(cx), None);
    assert!(!app.tree_has_focus(cx), "the menu gave the focus back to the terminal's side");
    // With the tree focused and a file selected, a secondary press on a folder leaves all three as they were.
    app.tree_row(app.menu_row_of("a.txt", cx), cx);
    assert_eq!(app.selected(cx).as_deref(), Some("a.txt"));
    app.right_click_row("src", cx);
    app.tap("escape", cx);
    assert_eq!(app.selected(cx).as_deref(), Some("a.txt"));
    assert_eq!(app.lines(cx), before);
    assert!(app.tree_has_focus(cx), "the focus is back where it was");
}

// --- where the menu opens ---

// Breaks (bug): a menu on an unreadable folder's message row or the header; a menu not at the pointer (the row's corner,
// the view's corner); the contributions' rows on a file or a broken link (they are for folders); a menu below the rows
// that is not the open folder's.
// Menus are not for folder rows only: a file, a broken link and the empty area below the rows open the tree's own rows
// too.
#[gpui_kit::test]
fn a_secondary_click_opens_the_menu_at_the_pointer_and_only_folders_get_the_contributions(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt;
    let (_guard, folder, app) = window(cx, ONE, one_act());
    for name in ["src", "to_tests"] {
        let at = app.right_click_row(name, cx);
        assert_eq!(app.menu_at(cx), Some(at), "{name}: the menu's top-left is at the pointer");
        assert_eq!(app.contributed(cx), ["Here"], "{name}: the contribution's entries");
        assert_eq!(app.menu_labels(0, cx)[..OWN.len()], OWN, "{name}: the tree's own rows come first");
        app.tap("escape", cx);
        assert!(!app.menu_is_open(cx));
    }
    let locked = folder.join("locked");
    std::fs::create_dir(&locked).unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    let unreadable = std::fs::read_dir(&locked).is_err();
    app.wait_for_files("locked listed", cx, |a, cx| a.tree_names(cx).len() == 6);
    let mut message = None;
    if unreadable {
        app.tree_row(app.menu_row_of("locked", cx), cx);
        app.wait_for_files("message", cx, |a, cx| a.lines(cx).iter().any(|l| l.starts_with("Cannot read")));
        message = app.lines(cx).into_iter().find(|l| l.starts_with("Cannot read"));
    } else {
        eprintln!("SKIPPED the message row: the user ignores file modes (root)");
    }
    let before = app.selected(cx);
    // A file and a broken link: the tree's own rows only, no `opened` call (the contributions are for folders).
    let opened_before = opened_log().len();
    for name in ["a.txt", "broken"] {
        let at = app.row_point(name, 100., cx);
        app.right_at(at, cx);
        assert_eq!(app.menu_labels(0, cx), OWN, "{name}: the tree's own rows and nothing else");
        assert_eq!(app.menu_row(cx).as_deref(), Some(name));
        assert_eq!(app.selected(cx), before, "{name}: the press selects nothing");
        app.tap("escape", cx);
    }
    assert_eq!(opened_log().len(), opened_before, "a file's menu asks no contribution");
    // The empty area below the rows: the open folder's own menu.
    let tree = app.bounds_of("tree", cx);
    let last = app.bounds_of(("row", app.lines(cx).len() - 1), cx);
    let below = (f32::from(tree.left()) + 100., f32::from(last.bottom()) + 30.);
    app.right_at(below, cx);
    assert_eq!(app.contributed(cx), ["Here"], "the open folder's menu holds the contributions");
    assert_eq!(app.menu_at(cx), Some(below));
    app.tap("escape", cx);
    // Where there is still no menu: a message row (its text is not an item) and the header above the tree.
    let mut nothing = vec![];
    nothing.extend(message.map(|message| app.row_point(&message, 100., cx)));
    let header = app.bounds_of("header-name", cx);
    nothing.push((f32::from(header.left()) + 5., f32::from(header.top()) + 5.));
    for at in nothing {
        app.right_at(at, cx);
        assert!(!app.menu_is_open(cx), "no menu at {at:?}");
        assert_eq!(app.menu_row(cx), None);
        assert_eq!(app.selected(cx), before);
    }
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
}

// --- the row says which folder the menu is for ---

// Breaks (bug): the open menu does not mark its row (nothing shows which folder it acts on); the mark stays after the
// menu closed; the mark moves the selection.
#[gpui_kit::test]
fn the_row_the_menu_is_for_is_marked_until_the_menu_closes_and_the_selection_stays(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = window(cx, ONE, one_act());
    app.tree_row(app.menu_row_of("a.txt", cx), cx);
    assert_eq!(app.menu_row(cx), None);
    app.right_click_row("src", cx);
    assert_eq!(app.menu_row(cx).as_deref(), Some("src"));
    assert_eq!(app.selected(cx).as_deref(), Some("a.txt"), "the marked row is not the selected one");
    // Left of the open menu, which covers the rest of this row.
    app.right_at(app.row_point("a.txt", 40., cx), cx);
    assert_eq!(app.menu_row(cx).as_deref(), Some("a.txt"), "a file row has its own menu now: the old one is replaced");
    app.right_click_row("src", cx);
    app.tap("escape", cx);
    assert_eq!(app.menu_row(cx), None, "the mark goes with the menu");
}

// --- no contribution, `opened` once, `entries` at every draw ---

// Breaks (bug): a menu with no row, or an empty menu body; the secondary click doing something else.
#[gpui_kit::test]
fn with_no_contribution_or_only_empty_groups_a_secondary_click_does_nothing(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = window(cx, NONE, [Vec::new(), Vec::new()]);
    let before = app.lines(cx);
    app.right_click_row("src", cx);
    // The menu always opens, with the tree's own rows; no part adds a row.
    assert_eq!(app.menu_labels(0, cx), OWN, "no part contributes");
    assert_eq!(app.lines(cx), before);
    let (_guard, _folder, app) = window(cx, ONE, [Vec::new(), Vec::new()]);
    app.right_click_row("src", cx);
    assert_eq!(app.menu_labels(0, cx), OWN, "a part that gives no entries");
    app.tap("escape", cx);
    ENTRIES.with_borrow_mut(|plans| plans[0] = vec![group("Empty", vec![]), group("Also", vec![])]);
    app.right_click_row("src", cx);
    assert_eq!(app.menu_labels(0, cx), OWN, "only empty groups add no row");
}

// Breaks (bug): `opened` runs at every draw (a look-up per frame) or at every query; a menu that keeps the rows it
// had at the opening (a stale menu); the highlight lost when the rows change.
#[gpui_kit::test]
fn opened_runs_once_per_opening_and_a_state_held_in_an_entity_changes_the_open_menu_in_place(cx: &mut TestAppContext) {
    let (_guard, folder, app) = window(cx, ONE, one_act());
    let switch = cx.update(|cx| cx.new(|_| Switch { on: false }));
    SWITCH.set(Some(switch.clone()));
    app.tree_row(app.menu_row_of("src", cx), cx);
    app.tap("shift-f10", cx);
    assert_eq!(app.contributed(cx), ["Resume"]);
    assert_eq!(app.menu_highlighted(cx), [(0, 0)], "the keyboard opens on the first row, the tree's Copy");
    assert!(app.is_filled_with("new-file".into(), theme::PRIMARY_BUTTON, cx), "white text is readable on the row");
    app.down_to_contributions(cx);
    assert_eq!(app.menu_highlighted(cx), [(0, OWN.len())]);
    for _ in 0..3 {
        app.frame(cx);
        app.menu_levels(cx);
    }
    assert_eq!(opened_log(), [(0, folder.join("src"))], "once for the opening, however often it is drawn or read");
    cx.update(|cx| switch.update(cx, |s, cx| {
        s.on = true;
        cx.notify();
    }));
    app.frame(cx);
    assert_eq!(app.contributed(cx), ["Pause"], "the open menu follows the contribution's state");
    assert_eq!(app.menu_highlighted(cx), [(0, OWN.len())], "the highlight stays");
    assert_eq!(opened_log().len(), 1);
    app.tap("escape", cx);
    app.tree_row(app.menu_row_of("src", cx), cx);
    app.tap("shift-f10", cx);
    assert_eq!(opened_log().len(), 2, "a second opening is a second call");
}

// --- order, depth, disabled ---

// Breaks (bug): the order follows the registration order (here the reverse of the ids); a level 4 entry is drawn (a
// deeper level crashes the view or shows) or kept as an empty group; a group of a part drops the other's.
#[gpui_kit::test]
fn entries_come_in_component_id_order_and_three_levels_show_but_no_fourth(cx: &mut TestAppContext) {
    let deep = group("One", vec![group("Two", vec![act("Three", 7), group("Four", vec![act("Five", 8)])])]);
    let (_guard, _folder, app) = window(cx, TWO, [vec![act("A1", 1), act("A2", 2)], vec![deep]]);
    app.right_click_row("src", cx);
    // Breaks (bug): a key the open menu took (Down, Right) also reaches the tree: its selection moves or
    // `src` opens, so rows appear or a row is selected (selection, expansion and focus stay as they were).
    let (lines, selected) = (app.lines(cx), app.selected(cx));
    assert_eq!(selected, None);
    assert_eq!(app.contributed(cx), ["A1", "A2", "One"], "a-menu's entries, then b-menu's, each in its own order");
    // A pointer opening highlights nothing: the first Down takes the tree's first row, three more reach `One`.
    for _ in 0..OWN.len() + 3 {
        app.tap("down", cx);
    }
    app.press_all(&["right"], cx);
    app.frame(cx);
    assert_eq!(app.menu_labels(1, cx), ["Two"]);
    app.press_all(&["right"], cx);
    app.frame(cx);
    assert_eq!(app.menu_levels(cx).len(), 3, "three levels");
    assert_eq!(app.menu_labels(2, cx), ["Three"], "`Four` (a group whose entries are a fourth level) is dropped");
    app.press_all(&["right"], cx);
    app.frame(cx);
    assert_eq!(app.menu_levels(cx).len(), 3, "no fourth level");
    assert_eq!((app.lines(cx), app.selected(cx)), (lines, selected), "the menu's keys never reached the tree");
}

// Breaks (bug): a disabled entry without its reason, or one that can be used (click or Enter), or one that closes
// the menu; the keyboard stopping on it.
#[gpui_kit::test]
fn a_disabled_entry_shows_its_reason_and_its_use_does_nothing(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = window(cx, ONE, [vec![off("Gated", "no program here", 3), act("Open", 4)], Vec::new()]);
    let at = app.right_click_row("src", cx);
    let rows = app.menu_levels(cx).remove(0).split_off(OWN.len());
    assert_eq!((rows[0].label.as_str(), rows[0].reason.as_deref(), rows[0].enabled), ("Gated", Some("no program here"), false));
    assert!(rows[1].enabled && rows[1].reason.is_none());
    app.click_menu_row(at, 0, cx);
    assert!(app.menu_is_open(cx), "a disabled entry does not close the menu");
    assert!(used_log().is_empty());
    app.tap("escape", cx);
    app.right_click_row("src", cx);
    for _ in 0..OWN.len() + 1 {
        app.tap("down", cx);
    }
    assert_eq!(app.menu_highlighted(cx), [(0, OWN.len() + 1)], "the keyboard skips it");
    app.tap("enter", cx);
    cx.run_until_parked();
    let log = used_log();
    assert_eq!(log.iter().map(|u| u.key).collect::<Vec<_>>(), [MenuKey(4)], "only the enabled entry was used, once");
    assert!(!app.menu_is_open(cx));
}

// --- what `used` is given, reopening, outside presses, the other menu ---

// Breaks (bug): the act on the wrong folder (the open folder, the row's name only, a link's resolved target); `used`
// run inside the tree's update (the menu still open); another window's ports; parts that are not the window's.
#[gpui_kit::test]
fn used_gets_the_rows_folder_joined_to_the_open_folder_deferred_and_the_windows_ports(cx: &mut TestAppContext) {
    let (_guard, folder, app) = window(cx, ONE, one_act());
    app.tree_row(app.menu_row_of("src", cx), cx);
    app.wait_for_files("src listed", cx, |a, cx| a.lines(cx).contains(&"inner".to_string()));
    app.frame(cx);
    for (name, expected) in [
        ("src", folder.join("src")),
        ("inner", folder.join("src/inner")),
        ("to_tests", folder.join("to_tests")),
    ] {
        USED.take();
        let at = app.right_click_row(name, cx);
        app.click_menu_row(at, 0, cx);
        cx.run_until_parked();
        let log = used_log();
        assert_eq!(log.len(), 1, "{name}: used once");
        assert_eq!(
            (log[0].part, log[0].folder.clone(), log[0].key, log[0].own_ports, log[0].closed),
            (0, expected.clone(), MenuKey(1), true, true),
            "{name}"
        );
        let (_, opened_folder, opened_parts) = OPENED.with_borrow(|o| o.last().cloned().unwrap());
        assert_eq!(opened_folder, expected, "{name}: `opened` was told the same folder");
        assert_eq!(log[0].parts, opened_parts, "{name}: the same window parts");
    }
}

// Breaks (bug): a deferred action runs after its contributor disables the group it belongs to.
#[gpui_kit::test]
fn a_folder_menu_action_is_discarded_if_its_group_becomes_disabled_before_dispatch(cx: &mut TestAppContext) {
    let plan = group("Tools", vec![act("Open", 1)]);
    let (_guard, _folder, app) = window(cx, ONE, [vec![plan], Vec::new()]);
    app.tree_row(app.menu_row_of("src", cx), cx);
    app.tap("shift-f10", cx);
    app.down_to_contributions(cx);
    app.tap("right", cx);
    assert_eq!(app.menu_labels(1, cx), ["Open"]);
    assert_eq!(app.menu_highlighted(cx), [(1, 0)]);
    let tree = cx.update(|cx| app.tree_view(cx).expect("a tree"));

    cx.update_window(app.window.into(), |_, window, cx| {
        window.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
        // The menu selection is already queued. Its handler closes the menu and queues the action after this update.
        cx.defer(move |cx| {
            assert!(tree.read(cx).menu_row().is_none(), "the selection has closed the menu");
            assert!(used_log().is_empty(), "the action is still pending");
            ENTRIES.with_borrow_mut(|plans| plans[0][0].state = EntryState::Disabled("tools unavailable"));
        });
    })
    .unwrap();
    cx.run_until_parked();

    assert!(used_log().is_empty(), "an action in a disabled group must not run");
}

// Breaks (bug): a second secondary click on another folder row does not reopen there (the old menu stays, or none
// opens); a primary press outside runs the row's click (selects, toggles) or an act; a closed menu still runs one;
// the strip's menu and the tree's both open.
#[gpui_kit::test]
fn a_second_secondary_click_reopens_a_primary_outside_only_closes_and_the_strips_menu_replaces_it(
    cx: &mut TestAppContext,
) {
    let (_guard, folder, app) = window(cx, ONE, one_act());
    app.right_click_row("src", cx);
    let second = app.row_point("tests", 5., cx);
    app.right_at(second, cx);
    assert_eq!(app.menu_row(cx).as_deref(), Some("tests"), "the menu opens on the other folder");
    assert_eq!(app.menu_at(cx), Some(second));
    assert_eq!(opened_log(), [(0, folder.join("src")), (0, folder.join("tests"))]);
    let before = app.lines(cx);
    let outside = app.row_point("a.txt", 1., cx);
    app.left_at(outside, cx);
    assert!(!app.menu_is_open(cx), "a primary press outside closes it");
    assert_eq!((app.selected(cx), app.lines(cx)), (None, before), "and does nothing else");
    cx.run_until_parked();
    assert!(used_log().is_empty(), "nothing was used");
    app.right_click_row("src", cx);
    let panel = app.panels(cx)[0].id;
    app.right_click_in(panel, "strip-empty", cx);
    assert!(app.split_menu(cx).is_some(), "the strip's menu opened");
    assert!(!app.menu_is_open(cx), "and the tree's closed");
    assert!(used_log().is_empty());
}

// --- Shift+F10 ---

// Breaks (bug): the menu opens at the kit's corner of the whole view (ShowContextMenu without a context) or at the
// row's corner; the first enabled row not highlighted; the act of the wrong part or the wrong key; Escape not giving
// the focus back to the tree.
#[gpui_kit::test]
fn shift_f10_on_the_selected_folder_opens_the_menu_at_its_label_and_the_keys_use_the_right_part(
    cx: &mut TestAppContext,
) {
    let a = group("Alpha", vec![act("a1", 1), act("a2", 2)]);
    let b = group("Beta", vec![act("b1", 1), group("Deep", vec![act("deep", 5)])]);
    let (_guard, folder, app) = window(cx, TWO, [vec![a], vec![b]]);
    assert_eq!(app.menu_row_of("src", cx), 0);
    let row = app.bounds_of(("row", 0usize), cx);
    app.tree_row(0, cx);
    let (lines, selected) = (app.lines(cx), app.selected(cx));
    assert!(selected.is_some());
    app.tap("shift-f10", cx);
    // The menu opens at the label's left edge, one pixel above the row's bottom.
    let label = app.bounds_of(("name", 0usize), cx);
    let expected = (f32::from(label.left()), f32::from(row.bottom()) - 1.);
    assert_eq!(app.menu_at(cx), Some(expected), "the label's x and the row's bottom - 1");
    assert_eq!(app.contributed(cx), ["Alpha", "Beta"]);
    assert_eq!(app.menu_highlighted(cx), [(0, 0)], "the first enabled row");
    app.down_to_contributions(cx);
    app.press_all(&["down", "right", "down", "right"], cx);
    app.frame(cx);
    assert_eq!(app.menu_labels(2, cx), ["deep"]);
    app.tap("enter", cx);
    cx.run_until_parked();
    let log = used_log();
    assert_eq!(log.len(), 1);
    assert_eq!((log[0].part, log[0].folder.clone(), log[0].key), (1, folder.join("src"), MenuKey(5)));
    assert!(!app.menu_is_open(cx));
    // Breaks (bug): Down / Right / Enter taken by the open menu also drive the tree (the selection steps,
    // `src` toggles open, Enter toggles it again), though the menu owns the keys while it is open.
    assert_eq!((app.lines(cx), app.selected(cx)), (lines, selected), "the menu's keys never reached the tree");
    app.tree_row(0, cx);
    app.tap("shift-f10", cx);
    assert!(app.menu_is_open(cx));
    app.tap("escape", cx);
    assert!(!app.menu_is_open(cx));
    assert!(app.tree_has_focus(cx), "the tree has the focus after Escape");
    assert_eq!(used_log().len(), 1);
}

// Breaks (bug): Shift+F10 opening no menu on a file or a broken link, or one on a message row or with no row selected; the
// tree's own shifted keys changing (they return at once).
#[gpui_kit::test]
fn shift_f10_opens_the_menu_on_a_file_and_a_broken_link_but_not_on_a_message_row_or_no_row(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt;
    let (_guard, folder, app) = window(cx, ONE, one_act());
    app.tab_to(cx, |a, cx| a.tree_has_focus(cx));
    assert_eq!(app.selected(cx), None);
    app.tap("shift-f10", cx);
    assert!(!app.menu_is_open(cx), "no row selected");
    for name in ["a.txt", "broken"] {
        app.tree_row(app.menu_row_of(name, cx), cx);
        app.tap("shift-f10", cx);
        assert!(app.menu_is_open(cx), "{name}");
        app.tap("escape", cx);
    }
    let locked = folder.join("locked");
    std::fs::create_dir(&locked).unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read_dir(&locked).is_err() {
        app.wait_for_files("locked listed", cx, |a, cx| a.tree_names(cx).len() == 6);
        app.tree_row(app.menu_row_of("locked", cx), cx);
        app.wait_for_files("message", cx, |a, cx| a.lines(cx).iter().any(|l| l.starts_with("Cannot read")));
        app.press_key("down", cx);
        app.frame(cx);
        assert!(app.selected(cx).unwrap().starts_with("Cannot read"));
        app.tap("shift-f10", cx);
        assert!(!app.menu_is_open(cx), "a message row");
    } else {
        eprintln!("SKIPPED the message row: the user ignores file modes (root)");
    }
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
}

// Breaks (bug): the menu opens at a row that is scrolled out of view (a point outside the list), without scrolling the
// selected folder in first.
#[gpui_kit::test]
fn shift_f10_on_a_folder_scrolled_out_of_view_scrolls_it_in_first(cx: &mut TestAppContext) {
    reset(one_act());
    let (_guard, folder) = dir();
    for i in 0..60 {
        std::fs::create_dir(folder.join(format!("f{i:02}"))).unwrap();
    }
    let app = open_list(cx, ONE, Some(&folder));
    app.wait_for_files("many", cx, |a, cx| a.tree_names(cx).len() == 60);
    app.frame(cx);
    TREE.set(cx.update(|cx| app.tree_view(cx)));
    app.tree_row(0, cx);
    app.tap("end", cx);
    assert_eq!(app.selected(cx).as_deref(), Some("f59"));
    let wheel = |delta: f32, cx: &mut TestAppContext| {
        let mut window = VisualTestContext::from_window(app.window.into(), cx);
        window.simulate_event(ScrollEvent {
            position: point(px(100.), px(300.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(delta))),
            ..Default::default()
        });
        app.frame(cx);
    };
    wheel(100_000., cx);
    assert!(app.shows(("row", 0usize), cx) && !app.shows(("row", 59usize), cx), "the list shows its top, f59 is out");
    cx.update_window(app.window.into(), |_, window, cx| {
        window.dispatch_keystroke(Keystroke::parse("shift-f10").unwrap(), cx);
    })
    .unwrap();
    // The platform delivers scheduled frame callbacks before laying out and drawing the window.
    for _ in 0..2 {
        cx.update_window(app.window.into(), |_, window, cx| {
            window.simulate_next_frame(cx);
            window.render_frame(cx);
        })
        .unwrap();
    }
    assert!(app.shows(("row", 59usize), cx), "the selected folder is scrolled into view");
    let row = app.bounds_of(("row", 59usize), cx);
    assert_eq!(app.menu_at(cx), Some((f32::from(row.left()) + 58., f32::from(row.bottom()) - 1.)), "at the row, now in view");
    assert_eq!(app.menu_row(cx).as_deref(), Some("f59"));
}

// --- the focus an act sets is kept ---

// Breaks (bug): after a use the tree gives back the focus it saved at the opening, at its next draw, over the focus
// the act set (a new terminal tab takes the focus; the user would type into the wrong place).
#[gpui_kit::test]
fn the_focus_an_act_sets_is_not_taken_back_by_the_tree_after_the_use(cx: &mut TestAppContext) {
    let (_guard, folder, app) = window(cx, ONE, one_act());
    // The terminal has the focus; its handle is the stand-in for the target an act opens and focuses.
    let target = cx.update_window(app.window.into(), |_, window, cx| window.focused(cx)).unwrap().expect("a focus");
    app.tree_row(app.menu_row_of("src", cx), cx);
    assert!(app.tree_has_focus(cx), "the tree has the focus before the menu");
    TAKES_FOCUS.set(Some((app.window.into(), target.clone())));
    app.tap("shift-f10", cx);
    app.down_to_contributions(cx);
    app.tap("enter", cx);
    cx.run_until_parked();
    app.frame(cx);
    app.frame(cx);
    assert_eq!(used_log().iter().map(|u| u.folder.clone()).collect::<Vec<_>>(), [folder.join("src")], "it was used");
    assert!(!app.menu_is_open(cx));
    assert!(!app.tree_has_focus(cx), "the tree did not take the focus back at its draw");
    let focused = cx.update_window(app.window.into(), |_, window, cx| window.focused(cx)).unwrap();
    assert_eq!(focused, Some(target), "the act's focus target keeps the focus");
}

// --- the menu's folder goes, or the window loses its activation ---

// Breaks (bug): an act on a vanished folder: the menu stays after its row's folder was deleted, after the open folder
// was moved, or after the window lost its activation; a toast for it.
#[gpui_kit::test]
fn the_menu_closes_and_nothing_is_used_when_its_folder_goes_or_the_window_loses_activation(cx: &mut TestAppContext) {
    let (_guard, folder, app) = window(cx, ONE, one_act());
    let notices = app.notices(cx);
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.right_click_row("tests", cx);
    assert_eq!(app.menu_row(cx).as_deref(), Some("tests"));
    std::fs::remove_dir(folder.join("tests")).unwrap();
    app.wait_undrawn("the menu to go", cx, |a, cx| !a.menu_is_open(cx));
    // Breaks (bug): the focus handed back while the tree is drawn leaves the parts drawn before it as they were.
    assert!(app.drawn_with_focus(cx));
    app.wait_for_files("tests gone", cx, |a, cx| !a.lines(cx).contains(&"tests".to_string()));
    app.frame(cx);
    assert!(!app.menu_is_open(cx), "the row's folder was deleted");
    assert_eq!(app.menu_row(cx), None);
    app.right_click_row("src", cx);
    assert!(app.menu_is_open(cx));
    VisualTestContext::from_window(app.window.into(), cx).deactivate_window();
    app.frame(cx);
    assert!(!app.menu_is_open(cx), "the window lost its activation");
    assert_eq!(app.menu_row(cx), None, "the row's mark went with it");
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.right_click_row("src", cx);
    std::fs::rename(folder.join("src"), folder.join("moved")).unwrap();
    app.wait_for_files("src renamed", cx, |a, cx| !a.lines(cx).contains(&"src".to_string()));
    app.frame(cx);
    assert!(!app.menu_is_open(cx), "the row's folder was renamed");
    cx.run_until_parked();
    assert!(used_log().is_empty(), "nothing was used");
    assert_eq!(app.notices(cx), notices, "no toast");
}

// Breaks (bug): the open folder moved away under an open menu: the menu stays or an act runs on the vanished folder.
#[gpui_kit::test]
fn the_menu_closes_and_nothing_is_used_when_the_open_folder_goes(cx: &mut TestAppContext) {
    let (guard, outer) = dir();
    let inner = outer.join("proj");
    std::fs::create_dir_all(inner.join("src")).unwrap();
    reset(one_act());
    let app = open_list(cx, ONE, Some(&inner));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx) == ["src"]);
    app.frame(cx);
    TREE.set(cx.update(|cx| app.tree_view(cx)));
    app.right_click_row("src", cx);
    assert!(app.menu_is_open(cx));
    std::fs::rename(&inner, outer.join("elsewhere")).unwrap();
    app.wait_for_files("folder gone", cx, |a, cx| a.is_gone(cx));
    app.frame(cx);
    assert!(!app.menu_is_open(cx), "the open folder went");
    cx.run_until_parked();
    assert!(used_log().is_empty());
    drop(guard);
}

// --- the sample's contribution ---

// Breaks (bug): the sample holds no `FolderMenu` contribution (the author's model of a part that contributes to a
// hosted point), declares none, is written for an older contract, or its entry is not shown by the tree.
#[gpui_kit::test]
fn the_sample_contributes_one_enabled_act_to_the_folder_menu_and_declares_it(cx: &mut TestAppContext) {
    const SAMPLE_WITH_TREE: &[Component] =
        &[file_tree_component::COMPONENT, terminal_component::COMPONENT, sample_component::COMPONENT];
    assert!(sample_component::COMPONENT.contributes.iter().any(|c| c.point == FolderMenu::ID), "declared");
    assert_eq!(sample_component::COMPONENT.written_for, contract::VERSION);
    reset([Vec::new(), Vec::new()]);
    let (_guard, folder) = project();
    let app = open_list(cx, SAMPLE_WITH_TREE, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 5);
    app.frame(cx);
    app.right_click_row("src", cx);
    let rows = app.menu_levels(cx);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].len(), OWN.len() + 1, "the tree's own rows and one entry");
    assert!(rows[0][OWN.len()].enabled && !rows[0][OWN.len()].has_children, "an enabled act");
}
