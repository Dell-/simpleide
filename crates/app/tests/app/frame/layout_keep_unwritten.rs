//! When the kept layout is not written, what happens to a damaged one, the modes of the files and the place they are
//! kept.

use std::ffi::OsStr;
use std::io::Write as _;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;

use contract::Component;
use contract::points::ItemKind;

use super::layout_keep::ALL;
use super::layout_keep_labels::{RT, kept_file, kept_text, layouts, open_in, open_with_variables, seed};
use super::*;

const GKIND: Component = part("gone", |start| start.contribute::<ItemKind>(kind("gkind")));
const CANNOT_RUN: Component = Component {
    can_run: Some(|_| Err(contract::CannotRun { reason: "its helper is missing".into(), fix: "Install it.".into() })),
    ..GKIND
};
const WITH_GKIND: &[Component] = &[RKIND, GKIND];
const WITHOUT_GKIND: &[Component] = &[RKIND, CANNOT_RUN];
const TREE_AND_RKIND: &[Component] = &[file_tree_component::COMPONENT, RKIND];

const ONE: &str = "side 240\npanel rkind 0 0 1 1\ntab -\nlabel 0 one\n";

fn state() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

fn mode(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

fn set_mode(path: &Path, mode: u32) {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

// Breaks (bug): one launch in which a part cannot run writes the layout without its panels, or gives every label after a
// dropped panel to the tab before it.
#[gpui_kit::test]
fn a_launch_without_a_part_brings_back_the_rest_and_keeps_the_file(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (state(), dir());
    let text = "side 240\nsplit row 3\nshare 0.3\npanel gkind 0 0 0 1\ntab -\nshare 0.3\npanel rkind 0 0 0 1\ntab -\n\
                share 0.4\npanel rkind 0 0 1 1\ntab -\nlabel 0 gee\nlabel 1 one\nlabel 2 two\n";
    let file = seed(cx, state.path(), &folder, text.as_bytes());

    let without = open_in(cx, WITHOUT_GKIND, state.path(), &folder);
    assert_eq!(without.tabs_by_panel(cx), [["one"], ["two"]]);
    let panel = without.panels(cx)[0].id;
    without.click_in(panel, "new-rkind", cx);
    without.settle_layout(cx);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);

    let with = open_in(cx, WITH_GKIND, state.path(), &folder);
    let panels = with.tabs_by_panel(cx);
    assert_eq!(panels.len(), 3, "{panels:?}");
    assert_eq!(panels[1..], [["one"], ["two"]]);
}

// Breaks (bug): a layout of the missing part's panels alone is written empty.
#[gpui_kit::test]
fn a_launch_without_the_only_kept_kind_keeps_the_file(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (state(), dir());
    let text = "side 240\npanel gkind 0 0 1 1\ntab -\n";
    let file = seed(cx, state.path(), &folder, text.as_bytes());

    let without = open_in(cx, WITHOUT_GKIND, state.path(), &folder);
    without.add("rkind", cx);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
}

// Breaks (bug): a window that once failed to bring a folder back never keeps its layout again.
#[gpui_kit::test]
fn the_decision_holds_for_one_reading_of_the_file(cx: &mut TestAppContext) {
    let (state, (_guard, folder), (_other, other)) = (state(), dir(), dir());
    let file = seed(cx, state.path(), &folder, ONE.as_bytes());

    refuse_restore(&["one"]);
    let app = open_in(cx, TREE_AND_RKIND, state.path(), &folder);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), ONE);
    app.go_to(&other, cx);
    refuse_restore(&[]);
    app.go_to(&folder, cx);
    assert_eq!(app.tabs_by_panel(cx), [["one"]]);
    app.add("rkind", cx);
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("panel rkind 0 1 1 2\n"), "{text:?}");
}

// Breaks (bug): the panels of a kind no build has come back at every launch, because the file is never written again.
#[gpui_kit::test]
fn a_kind_this_build_does_not_know_is_dropped_from_the_file(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (state(), dir());
    let text = "side 240\nsplit row 2\nshare 0.5\npanel nokind 0 0 0 1\ntab -\nshare 0.5\npanel rkind 0 0 1 1\ntab -\n\
                label 1 one\n";
    seed(cx, state.path(), &folder, text.as_bytes());

    let app = open_in(cx, RT, state.path(), &folder);
    assert_eq!(app.tabs_by_panel(cx), [["one"]]);
    app.add("rkind", cx);
    let text = kept_text(state.path());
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
    assert_eq!(kept_text(state.path()).lines().count(), 1);

    plan_items(vec![ItemPlan::named("mine")]);
    let second = open_in(cx, RT, state.path(), &folder);
    second.add("rkind", cx);
    let third = open_in(cx, RT, state.path(), &folder);
    assert_eq!(third.tabs_by_panel(cx), [["mine"]]);
}

const DAMAGED: [&[u8]; 3] = [
    b"side 240\nfuture 1\n",
    b"side 240\nsplit row 2\nshare 0.5\npanel rkind 0 0 0 1\ntab -\n",
    b"\xff\xfe side",
];

// Breaks (bug): a damaged file is found again at every launch and never replaced, or its bytes are lost, or left readable
// by other users.
#[gpui_kit::test]
fn a_damaged_file_is_set_aside_once_and_writing_goes_on(cx: &mut TestAppContext) {
    for bytes in DAMAGED {
        let (state, (_guard, folder)) = (state(), dir());
        let file = seed(cx, state.path(), &folder, bytes);
        set_mode(&file, 0o644);
        set_mode(&layouts(state.path()), 0o755);
        let aside = file.with_extension("damaged");
        std::fs::write(&aside, "older").unwrap();

        plan_items(vec![ItemPlan::named("mine")]);
        let app = open_in(cx, RT, state.path(), &folder);
        assert!(app.tabs_by_panel(cx).is_empty());
        assert_eq!(std::fs::read(&aside).unwrap(), bytes, "{bytes:?}");
        assert_eq!((mode(&layouts(state.path())), mode(&aside)), (0o700, 0o600));
        app.add("rkind", cx);

        let next = open_in(cx, RT, state.path(), &folder);
        assert_eq!(next.tabs_by_panel(cx), [["mine"]], "{bytes:?}");
    }
}

// Breaks (bug): the write after a failed rename destroys the bytes the rename was to save.
#[gpui_kit::test]
fn a_damaged_file_that_cannot_be_set_aside_is_not_written(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (state(), dir());
    let file = seed(cx, state.path(), &folder, DAMAGED[0]);
    std::fs::create_dir_all(file.with_extension("damaged").join("in-the-way")).unwrap();
    set_mode(&layouts(state.path()), 0o755);

    let app = open_in(cx, RT, state.path(), &folder);
    app.add("rkind", cx);
    assert_eq!(std::fs::read(&file).unwrap(), DAMAGED[0]);
    assert_eq!(mode(&layouts(state.path())), 0o700);
}

// Breaks (bug): a window sets aside the new layout that another window wrote after it read the damaged one.
#[gpui_kit::test]
fn a_file_replaced_after_it_was_read_is_not_set_aside(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (state(), dir());
    let file = seed(cx, state.path(), &folder, DAMAGED[0]);
    std::fs::remove_file(&file).unwrap();
    assert!(Command::new("mkfifo").arg(&file).status().unwrap().success());
    let new = file.with_extension("other");
    std::fs::write(&new, ONE).unwrap();
    // The window's read of a FIFO ends when the writer closes it: the new file is in place by then.
    let writer = std::thread::spawn({
        let file = file.clone();
        move || {
            let mut fifo = std::fs::OpenOptions::new().write(true).open(&file).unwrap();
            fifo.write_all(DAMAGED[0]).unwrap();
            std::fs::rename(&new, &file).unwrap();
        }
    });

    open_in(cx, RT, state.path(), &folder);
    writer.join().unwrap();
    assert!(!file.with_extension("damaged").exists());
}

// Breaks (bug): a file the user could have repaired is overwritten.
#[gpui_kit::test]
fn a_file_that_cannot_be_read_is_not_written(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (state(), dir());
    let file = seed(cx, state.path(), &folder, b"");
    std::fs::remove_file(&file).unwrap();
    // A link to itself cannot be read by any user, and a rename over it would replace it.
    std::os::unix::fs::symlink(&file, &file).unwrap();

    let app = open_in(cx, RT, state.path(), &folder);
    app.add("rkind", cx);
    assert!(std::fs::symlink_metadata(&file).unwrap().is_symlink());
}

// Breaks (bug): the user's tab labels are readable by other users of the machine.
#[gpui_kit::test]
fn the_folder_and_the_kept_file_are_private_after_a_write(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (state(), dir());
    let file = seed(cx, state.path(), &folder, ONE.as_bytes());
    set_mode(&file, 0o644);
    set_mode(&layouts(state.path()), 0o755);

    let app = open_in(cx, RT, state.path(), &folder);
    app.add("rkind", cx);
    assert_eq!((mode(&layouts(state.path())), mode(&file)), (0o700, 0o600));
}

// Breaks (bug): one window renames another's half-written file into place, which the next reading sets aside as damaged.
#[gpui_kit::test]
fn a_write_leaves_another_processes_half_written_file_alone(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (state(), dir());
    let app = open_in(cx, RT, state.path(), &folder);
    let others = kept_file(state.path()).with_extension("new");
    std::fs::write(&others, "another window's").unwrap();
    app.add("rkind", cx);
    assert_eq!(std::fs::read_to_string(&others).unwrap(), "another window's");
    assert!(kept_text(state.path()).contains("panel rkind "));
}

// Breaks (bug): a link left under the half-written file's name makes the write go into the file it points to.
#[gpui_kit::test]
fn a_write_does_not_follow_a_link_under_its_temporary_name(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (state(), dir());
    let app = open_in(cx, RT, state.path(), &folder);
    let file = kept_file(state.path());
    let target = state.path().join("target");
    std::fs::write(&target, "the user's").unwrap();
    std::os::unix::fs::symlink(&target, file.with_extension(format!("{}.new", std::process::id()))).unwrap();
    app.add("rkind", cx);

    assert_eq!(std::fs::read_to_string(&target).unwrap(), "the user's");
    assert!(!std::fs::symlink_metadata(&file).unwrap().is_symlink());
    assert!(kept_text(state.path()).contains("panel rkind "));
}

// Breaks (bug): the late end of a folder's restore ends the restoring of the next folder, whose half-built layout is then
// written over its kept one.
#[gpui_kit::test]
fn a_restore_that_ends_after_another_folder_was_opened_leaves_that_folders_file(cx: &mut TestAppContext) {
    let (state, (_guard, folder), (_other, other)) = (state(), dir(), dir());
    let file = seed(cx, state.path(), &folder, b"");
    // A directory where a file was kept: it is asked for and no tab comes, so its restore waits.
    let unopenable = |folder: &Path| {
        std::fs::create_dir(folder.join("no.txt")).unwrap();
        format!("panel editor 0 0 0 1\ntab {}\n", folder.join("no.txt").display())
    };
    std::fs::write(&file, format!("side 240\n{}", unopenable(&folder))).unwrap();
    open_in(cx, ALL, state.path(), &other);
    let others = std::fs::read_dir(layouts(state.path()))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| *path != file)
        .expect("the other folder's file");
    let text = format!(
        "side 240\nsplit row 2\nshare 0.5\npanel terminal 0 0 1 1\ntab -\nshare 0.5\n{}label 0 sh 1\n",
        unopenable(&other)
    );
    std::fs::write(&others, &text).unwrap();

    // Each restore waits 5 s for its file that does not open: the first ends while the second still waits.
    let app = open_in(cx, ALL, state.path(), &folder);
    app.pass_time(2, cx);
    app.go_to(&other, cx);
    app.pass_time(4, cx);
    app.settle_layout(cx);
    assert_eq!(std::fs::read_to_string(&others).unwrap(), text);
}

#[gpui_kit::test]
fn a_failed_write_leaves_no_half_written_file(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (state(), dir());
    let app = open_in(cx, RT, state.path(), &folder);
    let file = kept_file(state.path());
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir_all(file.join("in-the-way")).unwrap();
    app.add("rkind", cx);

    let left: Vec<PathBuf> =
        std::fs::read_dir(layouts(state.path())).unwrap().map(|entry| entry.unwrap().path()).collect();
    assert_eq!(left, [file]);
}

type Variables<'a> = &'a [(&'a str, &'a OsStr)];

// Breaks (bug): macOS and every Linux session without `XDG_STATE_HOME` lose their kept layouts; a window writes into the
// state folder of the process, or under the working folder.
#[gpui_kit::test]
fn the_layout_is_kept_where_the_launch_facts_say(cx: &mut TestAppContext) {
    let (home, own) = (state(), state());
    let under_home = home.path().join(".local/state");
    let cases: [(Variables, Option<&Path>); 6] = [
        (&[("HOME", home.path().as_os_str())], Some(&under_home)),
        (&[("HOME", home.path().as_os_str()), ("XDG_STATE_HOME", OsStr::new(""))], Some(&under_home)),
        (&[("HOME", home.path().as_os_str()), ("XDG_STATE_HOME", OsStr::new("state"))], Some(&under_home)),
        (&[("HOME", home.path().as_os_str()), ("XDG_STATE_HOME", own.path().as_os_str())], Some(own.path())),
        (&[("HOME", OsStr::new("relative-home"))], None),
        (&[], None),
    ];
    for (variables, place) in cases {
        let (_guard, folder) = dir();
        plan_items(vec![ItemPlan::named("mine")]);
        let first = open_with_variables(cx, RT, variables, "/bin/sh", &folder);
        first.add("rkind", cx);
        let second = open_with_variables(cx, RT, variables, "/bin/sh", &folder);
        match place {
            Some(place) => {
                assert_eq!(second.tabs_by_panel(cx), [["mine"]], "{variables:?}");
                let kept = std::fs::read_dir(layouts(place)).into_iter().flatten().flatten();
                let folders: Vec<String> =
                    kept.map(|entry| std::fs::read_to_string(entry.path()).unwrap()).collect();
                assert!(folders.iter().any(|text| text.contains("label 0 mine\n")), "{variables:?}");
            }
            None => assert!(second.tabs_by_panel(cx).is_empty(), "{variables:?}"),
        }
        assert!(!Path::new("relative-home").exists(), "{variables:?}");
    }
}
