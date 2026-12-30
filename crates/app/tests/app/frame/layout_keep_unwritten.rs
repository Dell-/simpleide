//! When the kept layout is not written and what happens to a damaged one.

use contract::{Component, Contributes, Point as _};
use contract::points::ItemKind;

use super::layout_keep::ALL;
use super::layout_keep_labels::{RT, kept_text, open_in, seed, seed_bytes};
use super::*;

const GKIND: Component = Component {
    contributes: &[Contributes { point: ItemKind::ID, what: "Work area: gone items" }],
    ..part("gone", |start| start.contribute::<ItemKind>(kind("gkind")))
};
const CANNOT_RUN: Component = Component {
    can_run: Some(|_| Err(contract::CannotRun { reason: "its helper is missing".into(), fix: "Install it.".into(), not_on_this_system: false, said_at_start: true })),
    ..GKIND
};
const NO_KIND: Component = Component {
    can_run: CANNOT_RUN.can_run,
    ..part("no-kind", |_| {})
};
const WITHOUT_A_KIND: &[Component] = &[RKIND, NO_KIND];
const NEEDS_NO_KIND: &[Component] = &[RKIND, NO_KIND, Component { requires: &["no-kind"], ..GKIND }];
const WITH_GKIND: &[Component] = &[RKIND, GKIND];
const WITHOUT_GKIND: &[Component] = &[RKIND, CANNOT_RUN];
const TREE_AND_RKIND: &[Component] = &[file_tree_component::COMPONENT, RKIND];

const ONE: &str = "side 240\npanel rkind 0 0 1 1\ntab -\nlabel 0 one\n";

fn state() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

// Breaks (bug): one launch in which a part cannot run writes the layout without its panels, or gives every label after a
// dropped panel to the tab before it.
#[gpui_kit::test]
fn a_launch_without_a_part_brings_back_the_rest_and_keeps_the_file(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (state(), dir());
    let text = "side 240\nsplit row 3\nshare 3000\npanel gkind 0 0 0 1\ntab -\nshare 3000\npanel rkind 0 0 0 1\ntab -\n\
                share 4000\npanel rkind 0 0 1 1\ntab -\nlabel 0 gee\nlabel 1 one\nlabel 2 two\n";
    seed(&folder, text);

    let without = open_in(cx, WITHOUT_GKIND, state.path(), &folder);
    assert_eq!(without.tabs_by_panel(cx), [["one"], ["two"]]);
    let panel = without.panels(cx)[0].id;
    without.click_in(panel, "new-rkind", cx);
    without.settle_layout(cx);
    assert_eq!(kept_text(&folder), text);

    let with = open_in(cx, WITH_GKIND, state.path(), &folder);
    let panels = with.tabs_by_panel(cx);
    assert_eq!(panels.len(), 3, "{panels:?}");
    assert_eq!(panels[1..], [["one"], ["two"]]);
}

// Breaks (bug): a part that gives no kind and cannot run stops the layout from being saved at every launch.
#[gpui_kit::test]
fn a_failed_part_without_a_kind_does_not_stop_the_keeping(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (state(), dir());
    seed(&folder, "side 240\nsplit row 2\nshare 5000\npanel gkind 0 0 0 1\ntab -\nshare 5000\npanel rkind 0 0 1 1\ntab -\n\
                   label 1 one\n");

    let app = open_in(cx, WITHOUT_A_KIND, state.path(), &folder);
    app.add("rkind", cx);
    app.settle_layout(cx);
    let text = kept_text(&folder);
    assert!(!text.contains("gkind") && text.contains("panel rkind 0 1 1 2\n"), "{text:?}");
}

// Breaks (bug): the panels of a kind whose part is off with a failed part it needs are dropped from the file.
#[gpui_kit::test]
fn a_kind_off_with_a_failed_part_it_needs_keeps_the_file(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (state(), dir());
    let text = "side 240\npanel gkind 0 0 1 1\ntab -\n";
    seed(&folder, text);

    let without = open_in(cx, NEEDS_NO_KIND, state.path(), &folder);
    without.add("rkind", cx);
    without.settle_layout(cx);
    assert_eq!(kept_text(&folder), text);
}

// Breaks (bug): a layout of the missing part's panels alone is written empty.
#[gpui_kit::test]
fn a_launch_without_the_only_kept_kind_keeps_the_file(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (state(), dir());
    let text = "side 240\npanel gkind 0 0 1 1\ntab -\n";
    seed(&folder, text);

    let without = open_in(cx, WITHOUT_GKIND, state.path(), &folder);
    without.add("rkind", cx);
    assert_eq!(kept_text(&folder), text);
}

// Breaks (bug): a window that once failed to bring a folder back never keeps its layout again.
#[gpui_kit::test]
fn the_decision_holds_for_one_reading_of_the_file(cx: &mut TestAppContext) {
    let (state, (_guard, folder), (_other, other)) = (state(), dir(), dir());
    seed(&folder, ONE);

    refuse_restore(&["one"]);
    let app = open_in(cx, TREE_AND_RKIND, state.path(), &folder);
    assert_eq!(kept_text(&folder), ONE);
    app.go_to(&other, cx);
    refuse_restore(&[]);
    app.go_to(&folder, cx);
    assert_eq!(app.tabs_by_panel(cx), [["one"]]);
    app.add("rkind", cx);
    let text = kept_text(&folder);
    assert!(text.contains("panel rkind 0 1 1 2\n"), "{text:?}");
}

// Breaks (bug): the panels of a kind no build has come back at every launch, because the file is never written again.
#[gpui_kit::test]
fn a_kind_this_build_does_not_know_is_dropped_from_the_file(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (state(), dir());
    let text = "side 240\nsplit row 2\nshare 5000\npanel nokind 0 0 0 1\ntab -\nshare 5000\npanel rkind 0 0 1 1\ntab -\n\
                label 1 one\n";
    seed(&folder, text);

    let app = open_in(cx, RT, state.path(), &folder);
    assert_eq!(app.tabs_by_panel(cx), [["one"]]);
    app.add("rkind", cx);
    let text = kept_text(&folder);
    assert!(!text.contains("nokind") && text.contains("panel rkind 0 1 1 2\n"), "{text:?}");
}

// Breaks (bug): closing the last tab ends the keeping of that folder's layout for good.
#[gpui_kit::test]
fn closing_every_tab_does_not_end_the_keeping(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (state(), dir());
    let first = open_in(cx, RT, state.path(), &folder);
    first.add("rkind", cx);
    first.close_tab("item 1", cx);
    first.settle_layout(cx);
    assert_eq!(kept_text(&folder).lines().count(), 1);

    plan_items(vec![ItemPlan::named("mine")]);
    let second = open_in(cx, RT, state.path(), &folder);
    second.add("rkind", cx);
    let third = open_in(cx, RT, state.path(), &folder);
    assert_eq!(third.tabs_by_panel(cx), [["mine"]]);
}

const DAMAGED: [&[u8]; 4] = [
    b"side 240\n",
    b"# a layout\nformat = 1\nside = 240\nsplit = row 2\nshare = 5000\npanel = rkind 0 0 0 1\ntab = -\n",
    b"# a layout\nformat = 1\n<<<<<<< ours\nside = 240\n",
    b"\xff\xfe side",
];

// Breaks (bug): a file with the marks of a merge conflict is overwritten by the opening alone, or stops the keeping for
// good, or the user is not told.
#[gpui_kit::test]
fn a_damaged_file_is_told_of_and_left_until_the_layout_is_changed(cx: &mut TestAppContext) {
    for bytes in DAMAGED {
        let (state, (_guard, folder)) = (state(), dir());
        let file = seed_bytes(&folder, bytes);

        plan_items(vec![ItemPlan::named("mine")]);
        let app = open_in(cx, RT, state.path(), &folder);
        assert!(app.tabs_by_panel(cx).is_empty());
        let notices = app.notices(cx);
        assert!(notices.len() == 1 && notices[0].starts_with("Cannot read the project settings "), "{notices:?}");
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
        app.add("rkind", cx);

        let next = open_in(cx, RT, state.path(), &folder);
        assert_eq!(next.tabs_by_panel(cx), [["mine"]], "{bytes:?}");
    }
}

// Breaks (bug): a project that cannot be written to says so at every change, or not at all.
#[gpui_kit::test]
fn a_layout_that_cannot_be_written_is_told_of_once(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (state(), dir());
    std::fs::write(folder.join(".side"), "a file in the way").unwrap();
    let app = open_in(cx, RT, state.path(), &folder);
    let told = |cx: &mut TestAppContext| {
        app.notices(cx).iter().filter(|title| title.starts_with("Cannot save the layout in ")).count()
    };
    assert_eq!(told(cx), 0);
    app.add("rkind", cx);
    app.add("rkind", cx);
    assert_eq!(told(cx), 1);
    assert_eq!(app.tabs_by_panel(cx)[0].len(), 2);
}

// Breaks (bug): the late end of a folder's restore ends the restoring of the next folder, whose half-built layout is then
// written over its kept one.
#[gpui_kit::test]
fn a_restore_that_ends_after_another_folder_was_opened_leaves_that_folders_file(cx: &mut TestAppContext) {
    let (state, (_guard, folder), (_other, other)) = (state(), dir(), dir());
    // A directory where a file was kept: it is asked for and no tab comes, so its restore waits.
    for folder in [&folder, &other] {
        std::fs::create_dir(folder.join("no.txt")).unwrap();
    }
    let unopenable = "panel editor 0 0 0 1\ntab no.txt\n";
    seed(&folder, &format!("side 240\n{unopenable}"));
    let text = format!(
        "side 240\nsplit row 2\nshare 5000\npanel terminal 0 0 1 1\ntab -\nshare 5000\n{unopenable}label 0 sh 1\n"
    );
    seed(&other, &text);

    // Each restore waits 5 s for its file that does not open: the first ends while the second still waits.
    let app = open_in(cx, ALL, state.path(), &folder);
    app.pass_time(2, cx);
    app.go_to(&other, cx);
    app.pass_time(4, cx);
    app.settle_layout(cx);
    assert_eq!(kept_text(&other), text);
}
