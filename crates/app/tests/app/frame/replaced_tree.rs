//! A part that replaces File tree: it hosts `file-tree-points` from the File tree's points crate, without
//! naming the File tree's crate.

use component_set::{Catalogue, Choices, Failures, Part, State, resolve};
use contract::points::{SideView, SideViewMade};
use contract::{Component, Contributes, Point, Ports, Start, WindowParts};
use file_tree_points::{FileIcon, FolderMenu};
use gpui_kit::component::IconName;
use gpui_kit::{
    App, Context, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _,
    TestSupportExt as _, Window, div,
};

use super::*;
use crate::conformance::check;

const SWAP: Component = Component {
    id: "swap-tree",
    name: "Swap tree",
    icon: IconName::FolderOpen,
    written_for: contract::VERSION,
    can_run: None,
    keeps: None,
    requires: &[],
    replaces: Some("file-tree"),
    contributes: &[Contributes { point: SideView::ID, what: "Side bar: the folder's files, plainly" }],
    start: |start: &mut Start| start.contribute::<SideView>(side_view),
};

const BUILD: &[Component] = &[file_tree_component::COMPONENT, sample_component::COMPONENT, SWAP];

fn side_view(folder: &Path, parts: &WindowParts, ports: Ports, cx: &mut App) -> SideViewMade {
    let mut files: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    files.sort();
    let view = cx.new(|cx| SwapView {
        folder: folder.to_path_buf(),
        files,
        parts: parts.clone(),
        ports,
        focus: cx.focus_handle(),
    });
    let focus = view.read(cx).focus.clone();
    SideViewMade { view: view.into(), focus }
}

struct SwapView {
    folder: PathBuf,
    files: Vec<String>,
    parts: WindowParts,
    ports: Ports,
    focus: FocusHandle,
}

impl Render for SwapView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let icons = self.ports.contributions.of::<FileIcon>();
        let marked = self.files.iter().filter_map(|file| {
            let (_, extension) = file.rsplit_once('.')?;
            let given = icons.iter().find(|icon| icon.extensions.contains(&extension))?;
            let mark = div().id(format!("swap-icon-{file}")).size_4().child(gpui_kit::component::Icon::new(given.icon));
            Some(mark.test_support())
        });
        let menus = self.ports.contributions.of::<FolderMenu>();
        let entries = menus.iter().flat_map(|part| (part.entries)(&self.folder, &self.parts, &self.ports, cx));
        let rows = entries.map(|entry| div().id(format!("swap-menu-{}", entry.label)).child(entry.label).test_support());
        div().track_focus(&self.focus).size_full().children(marked).children(rows)
    }
}

fn state_of(id: &str, choices: &Choices) -> State {
    let parts = BUILD.iter().map(|c| Part::new(c.id, c.name).requires(c.requires).replaces(c.replaces.as_slice()));
    let resolution = resolve(&Catalogue::new(parts.collect()), choices, &Failures::new());
    resolution.state(id).unwrap().clone()
}

fn window(cx: &mut TestAppContext, choices: &Choices) -> (tempfile::TempDir, Fixture) {
    let (guard, folder) = dir();
    std::fs::write(folder.join("a.sample"), "").unwrap();
    std::fs::write(folder.join("b.none"), "").unwrap();
    let app = open_chosen(cx, BUILD, choices, Some(&folder));
    app.frame(cx);
    (guard, app)
}

// Breaks (bug): File tree runs beside its replacement; a contribution to the replaced id does not reach the
// replacement's points.
#[gpui_kit::test]
fn the_replacement_takes_file_trees_place_and_hosts_its_points(cx: &mut TestAppContext) {
    let all_on = Choices::all_on();
    assert_eq!(state_of("file-tree", &all_on), State::OffConflict("swap-tree".into()));
    let (_guard, app) = window(cx, &all_on);
    assert!(app.has_tree(cx), "no side view");
    assert!(cx.update(|cx| app.tree_view(cx)).is_none(), "File tree's view is drawn");
    assert!(app.shows("swap-icon-a.sample", cx), "the sample's file icon is not shown");
    assert!(!app.shows("swap-icon-b.none", cx));
    assert!(app.shows("swap-menu-Sample", cx), "the sample's folder menu entry is not shown");
    for component in BUILD {
        assert_eq!(check(component, BUILD), Ok(()));
    }
}

// Breaks (bug): a replacement that is off still keeps File tree off.
#[gpui_kit::test]
fn with_the_replacement_off_file_tree_runs(cx: &mut TestAppContext) {
    let without = Choices::off(&["swap-tree"]);
    assert_eq!(state_of("file-tree", &without), State::On);
    let (_guard, app) = window(cx, &without);
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 2);
    assert!(!app.shows("swap-menu-Sample", cx));
}

// Breaks (bug): what an off contributor gave stays on the replacement's points.
#[gpui_kit::test]
fn with_the_contributor_off_the_replacement_has_nothing_of_it(cx: &mut TestAppContext) {
    let (_guard, app) = window(cx, &Choices::off(&["sample"]));
    assert!(cx.update(|cx| app.tree_view(cx)).is_none(), "File tree's view is drawn");
    assert!(!app.shows("swap-icon-a.sample", cx));
    assert!(!app.shows("swap-menu-Sample", cx));
}
