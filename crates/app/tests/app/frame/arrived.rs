//! The opening of a folder whose `.side` this installation may not know: what acts, what is written and what is
//! recorded. Each test has a home of its own; `open` accepts nothing for the test.

use ::frame::test_support::Origin;
use contract::Component;
use workbench::places::Places;
use workbench::recent::{self, Op};
use workbench::signed::Answer;

use super::layout_keep_labels::{kept_text, seed, seed_older};
use super::*;

pub(super) const PARTS: &[Component] = &[file_tree_component::COMPONENT, RKIND];
pub(super) const ONE: &str = "side 240\npanel rkind 0 0 1 1\ntab -\nlabel 0 one\n";
const TWO_PANELS: &str = "side 240\nsplit row 2\nshare 5000\npanel rkind 0 0 0 1\ntab -\nshare 5000\n\
                          panel rkind 0 0 1 1\ntab -\nlabel 0 one\nlabel 1 two\n";

pub(super) fn scratch_home() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

pub(super) fn places(home: &Path) -> Places {
    Places::at(&home.join(".simple-ide"))
}

pub(super) fn open(cx: &mut TestAppContext, home: &Path, folder: Option<&Path>) -> Fixture {
    let variables = [("HOME", home.as_os_str())];
    let setup = ProjectsSetup { places: Some(places(home)), ..ProjectsSetup::none() };
    let window = size(px(1280.), px(800.));
    let app = open_launched(cx, window, PARTS, &Choices::all_on(), &variables, "/bin/sh", setup, folder);
    app.settle_layout(cx);
    app
}

pub(super) fn listed(home: &Path) -> Vec<PathBuf> {
    let (list, _) = recent::load(&recent::list_file(&places(home)));
    list.entries().iter().map(|entry| entry.path.clone()).collect()
}

fn list(home: &Path, folder: &Path) {
    let opened = Op::Opened(folder.to_path_buf(), 1);
    recent::update(&places(home), opened, Instant::now() + Duration::from_secs(5)).unwrap();
}

// Breaks (bug): settings that came with a clone act, or are written over, before the user answered.
#[gpui_kit::test]
fn what_nobody_signed_waits(cx: &mut TestAppContext) {
    let (home, (_guard, folder)) = (scratch_home(), dir());
    let file = seed(&folder, ONE);
    let before = std::fs::read(&file).unwrap();

    let app = open(cx, home.path(), Some(&folder));

    assert!(app.shows("header-name", cx), "the side bar has its header");
    assert!(!app.has_tree(cx));
    assert!(app.tabs_by_panel(cx).is_empty());
    assert_eq!(std::fs::read(&file).unwrap(), before);
    assert_eq!(listed(home.path()), Vec::<PathBuf>::new());
}

// Breaks (bug): one project's settings come up in another, or a folder that was left at once is recorded.
#[gpui_kit::test]
fn an_opening_that_another_one_overtook_does_nothing(cx: &mut TestAppContext) {
    let (home, (_guard, first), (_other, second)) = (scratch_home(), dir(), dir());
    seed(&first, ONE);
    accept(home.path(), &first);
    let app = open(cx, home.path(), None);

    cx.update(|cx| {
        app.app.update(cx, |app, cx| {
            app.open_checked(first.clone(), Origin::ByUser, cx);
            app.open_checked(second.clone(), Origin::ByUser, cx);
        })
    });
    app.settle_layout(cx);

    assert_eq!(listed(home.path()), [second]);
    assert!(app.tabs_by_panel(cx).is_empty());
}

// Breaks (bug): the layout that an older build kept in the user's folder is shown once and then lost.
#[gpui_kit::test]
fn an_older_builds_layout_alone_comes_back_at_each_opening(cx: &mut TestAppContext) {
    let (home, (_guard, folder)) = (scratch_home(), dir());
    seed_older(home.path(), &folder, ONE);
    for _ in 0..2 {
        let app = open(cx, home.path(), Some(&folder));
        assert_eq!(app.tabs_by_panel(cx), [["one"]]);
    }
}

// Breaks (bug): a project that an older build opened loses its layout, or is asked about its own file.
#[gpui_kit::test]
fn a_project_known_before_the_signatures_keeps_its_layout(cx: &mut TestAppContext) {
    let (home, (_guard, folder)) = (scratch_home(), dir());
    seed(&folder, ONE);
    list(home.path(), &folder);
    for _ in 0..2 {
        let app = open(cx, home.path(), Some(&folder));
        assert_eq!(app.tabs_by_panel(cx), [["one"]]);
    }
}

// Breaks (bug): a refused layout is applied or written over, or the older build's one takes its place.
#[gpui_kit::test]
fn a_refused_layout_opens_the_built_in_one(cx: &mut TestAppContext) {
    let (home, (_guard, folder)) = (scratch_home(), dir());
    let file = seed(&folder, ONE);
    let before = std::fs::read(&file).unwrap();
    seed_older(home.path(), &folder, ONE);
    answer_side(&home.path().join(".simple-ide"), &folder, Answer::Defaults);

    let app = open(cx, home.path(), Some(&folder));

    assert!(app.has_tree(cx));
    assert!(app.tabs_by_panel(cx).is_empty());
    assert_eq!(std::fs::read(&file).unwrap(), before);
}

// Breaks (bug): after a check that failed, the path gets into the recent list, and the next opening signs the clone's
// layout as an old project's; or the clone's layout acts or is written over.
#[gpui_kit::test]
fn a_failed_check_reads_and_records_nothing(cx: &mut TestAppContext) {
    let (home, (_guard, folder)) = (scratch_home(), dir());
    let file = seed(&folder, ONE);
    let before = std::fs::read(&file).unwrap();
    // A file where the records' folder belongs: nothing can be noted.
    let records = home.path().join(".simple-ide/signed");
    std::fs::create_dir_all(records.parent().unwrap()).unwrap();
    std::fs::write(&records, "").unwrap();

    let app = open(cx, home.path(), Some(&folder));
    assert!(app.has_tree(cx));
    assert!(app.tabs_by_panel(cx).is_empty());
    let notices = app.notices(cx);
    assert!(matches!(&notices[..], [one] if one.starts_with("Cannot read the list of known settings ")), "{notices:?}");
    assert_eq!(app.arrived_lines(cx), None);
    app.add("rkind", cx);
    assert_eq!(std::fs::read(&file).unwrap(), before);
    assert_eq!(listed(home.path()), Vec::<PathBuf>::new());

    std::fs::remove_file(&records).unwrap();
    let repaired = open(cx, home.path(), Some(&folder));
    assert!(repaired.tabs_by_panel(cx).is_empty(), "the clone's layout is still unknown");
    assert!(repaired.arrived_lines(cx).is_some(), "the clone's layout is asked about");
    assert_eq!(std::fs::read(&file).unwrap(), before);
}

/// Every record of known versions, as it stands on the disk.
pub(super) fn records(home: &Path) -> Vec<Vec<u8>> {
    let folder = std::fs::read_dir(home.join(".simple-ide/signed")).unwrap();
    let mut files: Vec<_> = folder.map(|entry| entry.unwrap().path()).collect();
    files.sort();
    files.iter().map(|file| std::fs::read(file).unwrap()).collect()
}

// Breaks (bug): after a check that failed, the tree still opens the kept folders and writes its file and the record.
#[gpui_kit::test]
fn after_a_failed_check_the_tree_keeps_nothing(cx: &mut TestAppContext) {
    let (home, (_guard, folder)) = (scratch_home(), dir());
    for name in ["sub", "other"] {
        std::fs::create_dir_all(folder.join(name)).unwrap();
        std::fs::write(folder.join(name).join(format!("in-{name}")), "").unwrap();
    }
    let layout = seed(&folder, ONE);
    let tree = folder.join(".side/tree");
    std::fs::write(&tree, "# tree\nformat = 1\nfolder = sub\n").unwrap();
    accept(home.path(), &folder);
    // The check has to note that the layout is gone, and cannot: another process holds the lock.
    std::fs::remove_file(layout).unwrap();
    let before = (std::fs::read(&tree).unwrap(), records(home.path()));
    let lock = std::fs::File::create(home.path().join(".simple-ide/signed.lock")).unwrap();
    lock.lock().unwrap();

    let app = open(cx, home.path(), Some(&folder));
    drop(lock);
    app.wait_until("the folders", cx, |app, cx| app.tree_names(cx).iter().any(|name| name == "other"));
    assert!(!app.tree_names(cx).iter().any(|name| name == "in-sub"), "a kept folder was opened");

    let row = app.tree_names(cx).iter().position(|name| name == "other").unwrap();
    app.tree_row(row, cx);
    app.wait_until("the folder's file", cx, |app, cx| app.tree_names(cx).iter().any(|name| name == "in-other"));
    app.settle_layout(cx);

    assert_eq!((std::fs::read(&tree).unwrap(), records(home.path())), before);
}

fn assert_a_drag_writes_at_its_end(grip: &'static str, divider: bool, cx: &mut TestAppContext) {
    let (home, (_guard, folder)) = (scratch_home(), dir());
    seed(&folder, TWO_PANELS);
    accept(home.path(), &folder);
    let app = open(cx, home.path(), Some(&folder));
    let before = kept_text(&folder);
    let from = if divider { app.drag_bounds(("divider", 0u32), cx) } else { app.drag_bounds(grip, cx) }.center();

    app.drag_press(from, cx);
    for step in 1..=4u8 {
        app.drag_move(point(from.x + px(20. * f32::from(step)), from.y), cx);
        app.settle_layout(cx);
        assert_eq!(kept_text(&folder), before, "{grip}: written during the drag");
    }
    app.drag_release(point(from.x + px(80.), from.y), cx);
    app.settle_layout(cx);

    assert_ne!(kept_text(&folder), before, "{grip}: not written after the drag");
}

// Breaks (bug): each move of a dragged divider is a version in the record, and they push out the user's own.
#[gpui_kit::test]
fn a_dragged_divider_is_written_when_it_is_let_go(cx: &mut TestAppContext) {
    assert_a_drag_writes_at_its_end("divider", true, cx);
}

// Breaks (bug): the same for the side bar's edge.
#[gpui_kit::test]
fn a_dragged_side_bar_edge_is_written_when_it_is_let_go(cx: &mut TestAppContext) {
    assert_a_drag_writes_at_its_end("side-divider", false, cx);
}
