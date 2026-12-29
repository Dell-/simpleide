//! A file of `.side` that was changed or deleted outside while the project is open.

use ::frame::test_support::Origin;
use contract::{Component, Tone};
use workbench::signed::Answer;

use super::arrived::{ONE, open, places, records, scratch_home};
use super::arrived_question::{project_name, write_side};
use super::close_support::{SCRIPT_ONLY, busy, script};
use super::layout_keep_labels::{kept_file, kept_text, seed};
use super::*;

const WITH_TERMINAL: &[Component] = &[file_tree_component::COMPONENT, terminal_component::COMPONENT];
const PULLED: &str = "side 240\npanel rkind 0 0 1 1\ntab -\nlabel 0 pulled\nforeign yes\n";
const PULLED_TREE: &str = "# tree\nformat = 1\nfolder = other\nforeign = yes\n";
const RESTORE: &str = "Restore Settings";
const USE: &str = "Use These Settings";
const STAY: &str = "Stay on Defaults";

/// A project with two folders whose `.side` this installation knows.
struct Project {
    home: tempfile::TempDir,
    _guard: tempfile::TempDir,
    folder: PathBuf,
}

impl Project {
    fn new() -> Self {
        let (home, (_guard, folder)) = (scratch_home(), dir());
        for name in ["sub", "other"] {
            std::fs::create_dir_all(folder.join(name)).unwrap();
            std::fs::write(folder.join(name).join(format!("in-{name}")), "").unwrap();
        }
        seed(&folder, ONE);
        write_side(&folder, "tree", "# tree\nformat = 1\n");
        accept(home.path(), &folder);
        Self { home, _guard, folder }
    }

    fn open(&self, cx: &mut TestAppContext) -> Fixture {
        let app = open(cx, self.home.path(), Some(&self.folder));
        app.wait_until("the folders", cx, |app, cx| app.tree_names(cx).iter().any(|name| name == "sub"));
        app
    }

    fn layout(&self) -> Vec<u8> {
        std::fs::read(kept_file(&self.folder)).unwrap()
    }

    fn tree_file(&self) -> PathBuf {
        self.folder.join(".side/tree")
    }

    fn tree(&self) -> String {
        std::fs::read_to_string(self.tree_file()).unwrap()
    }

    /// As git does under the open window.
    fn pull(&self) -> [Vec<u8>; 3] {
        let files = [
            seed(&self.folder, PULLED),
            write_side(&self.folder, "tree", PULLED_TREE),
            write_side(&self.folder, "notes", "mine\n"),
        ];
        files.map(|file| std::fs::read(file).unwrap())
    }

    fn files(&self) -> [Vec<u8>; 3] {
        ["layout", "tree", "notes"].map(|name| std::fs::read(self.folder.join(".side").join(name)).unwrap())
    }
}

fn expand(app: &Fixture, name: &str, cx: &mut TestAppContext) {
    let row = app.tree_names(cx).iter().position(|row| row == name).expect("the folder's row");
    app.tree_row(row, cx);
    let inside = format!("in-{name}");
    app.wait_until("the folder's file", cx, |app, cx| app.tree_names(cx).contains(&inside));
    app.settle_layout(cx);
}

fn tab_count(app: &Fixture, cx: &mut TestAppContext) -> usize {
    app.tabs_by_panel(cx).iter().map(Vec::len).sum()
}

fn answer(app: &Fixture, button: &'static str, cx: &mut TestAppContext) {
    app.press_button(button, cx);
    app.settle_layout(cx);
}

fn asks(app: &Fixture, cx: &mut TestAppContext) -> bool {
    app.arrived_lines(cx).is_some()
}

fn activate(app: &Fixture, cx: &mut TestAppContext) {
    gpui_kit::VisualTestContext::from_window(app.window.into(), cx).deactivate_window();
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.settle_layout(cx);
}

fn dismiss_all(app: &Fixture, cx: &mut TestAppContext) {
    let shown = cx.update(|cx| app.app.read(cx).shown_notices());
    cx.update(|cx| app.app.update(cx, |app, cx| shown.iter().for_each(|notice| app.dismiss_notice(notice.id, cx))));
}

// Breaks (bug): the pulled file is written over, is looked at without a write, or each write asks again.
#[gpui_kit::test]
fn a_change_from_outside_asks_at_the_next_write(cx: &mut TestAppContext) {
    let project = Project::new();
    let app = project.open(cx);
    let pulled = project.pull();

    activate(&app, cx);
    assert!(!asks(&app, cx), "nothing was written or read");
    app.add("rkind", cx);

    let title = format!("Use the settings that arrived in {}?", project_name(&project.folder));
    assert_eq!(
        app.arrived_lines(cx).expect("a question"),
        [
            title.as_str(),
            "Simple IDE on this computer does not know them. They may have come from git or a copy, or been changed \
             outside it.",
            "Panels and tabs .side/layout",
            "Open folders of the file tree .side/tree",
            "Not used by this version .side/notes",
            "Restore Settings writes what this window has over these files. What arrived is then only in git, if it \
             was committed.",
            "Use These Settings: panels, tabs and open folders show the next time the project opens, and until then \
             this window does not save its own.",
            "Stay on Defaults: this window stays as it is. Your next change replaces the file.",
            "What this window has nothing for stays as it is, not used.",
            RESTORE,
            USE,
            STAY,
        ]
    );
    assert_eq!(project.files(), pulled);
    assert!(!app.shows("arrived-close", cx), "no x in an open project");

    answer(&app, "arrived-stay", cx);
    assert!(!asks(&app, cx));
    assert!(!app.shows("arrived-stay", cx), "a second question was under the first");
}

// Breaks (bug): a restore forgets the tree's file, signs a foreign line, or the window stops saving.
#[gpui_kit::test]
fn restore_writes_what_the_window_has(cx: &mut TestAppContext) {
    let project = Project::new();
    let app = project.open(cx);
    expand(&app, "sub", cx);
    let [_, _, notes] = project.pull();
    app.add("rkind", cx);

    answer(&app, "arrived-restore", cx);

    let layout = kept_text(&project.folder);
    assert_eq!(layout.matches("tab -\n").count(), tab_count(&app, cx), "{layout}");
    assert!(!layout.contains("foreign") && !layout.contains("pulled"), "{layout}");
    let tree = project.tree();
    assert!(tree.contains("folder = sub") && !tree.contains("other") && !tree.contains("foreign"), "{tree}");
    assert_eq!(project.files()[2], notes);

    app.add("rkind", cx);
    assert!(!asks(&app, cx));
    assert_eq!(kept_text(&project.folder).matches("tab -\n").count(), tab_count(&app, cx));
    let again = project.open(cx);
    assert!(!asks(&again, cx));
}

// Breaks (bug): the accepted layout is applied under the user's hands, written over, or lost.
#[gpui_kit::test]
fn accepted_in_an_open_project_shows_at_the_next_opening(cx: &mut TestAppContext) {
    let project = Project::new();
    let app = project.open(cx);
    let pulled = project.pull();
    app.add("rkind", cx);
    let tabs = app.tabs_by_panel(cx);

    answer(&app, "arrived-use", cx);
    assert_eq!(app.tabs_by_panel(cx), tabs);
    app.add("rkind", cx);
    expand(&app, "sub", cx);

    assert!(!asks(&app, cx));
    assert_eq!(project.files(), pulled);
    let again = project.open(cx);
    assert!(!asks(&again, cx));
    assert_eq!(again.tabs_by_panel(cx), [["pulled"]]);
    again.wait_until("the pulled folder", cx, |app, cx| app.tree_names(cx).iter().any(|name| name == "in-other"));
}

// Breaks (bug): after "defaults" the screen moves, or the user's next changes are not saved.
#[gpui_kit::test]
fn on_the_defaults_the_next_change_replaces_the_file(cx: &mut TestAppContext) {
    let project = Project::new();
    let app = project.open(cx);
    let pulled = project.pull();
    app.add("rkind", cx);
    let tabs = app.tabs_by_panel(cx);

    answer(&app, "arrived-stay", cx);
    assert_eq!(app.tabs_by_panel(cx), tabs);
    assert_eq!(project.files(), pulled);

    app.add("rkind", cx);
    assert!(!asks(&app, cx));
    let layout = kept_text(&project.folder);
    assert_eq!(layout.matches("tab -\n").count(), tab_count(&app, cx), "{layout}");
    assert!(!layout.contains("foreign"), "{layout}");
    assert_eq!(project.files()[1], pulled[1]);
}

// Breaks (bug): Restore Settings empties a pulled file of keys that this window has nothing for, though the question says
// that it stays as it is.
#[gpui_kit::test]
fn restore_leaves_pulled_keys_that_the_window_has_nothing_for(cx: &mut TestAppContext) {
    let project = Project::new();
    let app = project.open(cx);
    project.pull();
    let keys = write_side(&project.folder, "keys", "# keys\nformat = 1\nlinux.save = ctrl+alt+s\n");
    let pulled = std::fs::read(&keys).unwrap();
    app.add("rkind", cx);

    answer(&app, "arrived-restore", cx);

    assert!(!asks(&app, cx));
    assert!(!kept_text(&project.folder).contains("foreign"), "the layout is written over");
    assert_eq!(std::fs::read(&keys).unwrap(), pulled);
}

// Breaks (bug): a version that nobody was asked about is written over.
#[gpui_kit::test]
fn a_file_that_changes_while_it_is_asked_about_is_asked_about_again(cx: &mut TestAppContext) {
    let project = Project::new();
    let app = project.open(cx);
    project.pull();
    app.add("rkind", cx);
    seed(&project.folder, "side 240\npanel rkind 0 0 1 1\ntab -\nlabel 0 later\n");
    let later = project.layout();

    answer(&app, "arrived-restore", cx);

    assert_eq!(project.layout(), later);
    assert!(asks(&app, cx), "the new version is asked about");
    answer(&app, "arrived-restore", cx);
    assert!(!asks(&app, cx));
    assert!(!kept_text(&project.folder).contains("later"));
}

// Breaks (bug): a part's file that changed is never asked about.
#[gpui_kit::test]
fn the_trees_file_alone_is_asked_about(cx: &mut TestAppContext) {
    let project = Project::new();
    let app = project.open(cx);
    write_side(&project.folder, "tree", PULLED_TREE);

    expand(&app, "sub", cx);

    let lines = app.arrived_lines(cx).expect("a question");
    assert_eq!(lines[2], "Open folders of the file tree .side/tree");
    assert_eq!(lines[lines.len() - 3..], [RESTORE, USE, STAY]);
    assert!(!lines.iter().any(|line| line.contains(".side/layout")), "{lines:?}");
    assert_eq!(project.tree(), PULLED_TREE);
}

// Breaks (bug): a window that closes is taken as an answer.
#[gpui_kit::test]
fn without_a_choice_the_next_opening_asks(cx: &mut TestAppContext) {
    let project = Project::new();
    let app = project.open(cx);
    let pulled = project.pull();
    app.add("rkind", cx);

    app.system_close(cx);
    app.wait_closed(cx);

    assert_eq!(project.files(), pulled);
    let again = open(cx, project.home.path(), Some(&project.folder));
    let lines = again.arrived_lines(cx).expect("a question");
    assert_eq!(lines[lines.len() - 2..], [USE, STAY]);
    assert!(!lines.iter().any(|line| line == RESTORE));
}

// Breaks (bug): saving stays off after the known version came back.
#[gpui_kit::test]
fn a_known_version_that_comes_back_is_saved_over(cx: &mut TestAppContext) {
    let project = Project::new();
    let app = project.open(cx);
    let known = project.layout();
    project.pull();
    std::fs::write(kept_file(&project.folder), known).unwrap();

    app.add("rkind", cx);

    assert!(!asks(&app, cx));
    assert_eq!(kept_text(&project.folder).matches("tab -\n").count(), tab_count(&app, cx));
}

// Breaks (bug): two windows on one project ask about each other's writes, or the answer of the one that was asked
// first signs a foreign line after the other one restored.
#[gpui_kit::test]
fn two_windows_on_one_project(cx: &mut TestAppContext) {
    let project = Project::new();
    let (first, second) = (project.open(cx), project.open(cx));
    for app in [&first, &second, &first] {
        app.add("rkind", cx);
        assert!(!asks(app, cx), "a write of our own");
    }
    project.pull();
    first.add("rkind", cx);
    second.add("rkind", cx);
    assert!(asks(&first, cx) && asks(&second, cx));

    answer(&second, "arrived-restore", cx);
    answer(&first, "arrived-restore", cx);

    assert!(!asks(&first, cx) && !asks(&second, cx));
    let layout = kept_text(&project.folder);
    assert!(!layout.contains("foreign") && !project.tree().contains("foreign"), "{layout}");
}

// Breaks (bug): a file that the user refused in another window is written over with what this one holds, unasked.
#[gpui_kit::test]
fn a_file_refused_in_another_window_waits_for_a_change(cx: &mut TestAppContext) {
    let project = Project::new();
    let app = project.open(cx);
    expand(&app, "sub", cx);
    let pulled = project.pull();
    answer_side(&project.home.path().join(".simple-ide"), &project.folder, Answer::Defaults);

    let ports = app.ports(cx);
    cx.update(|cx| ports.side_files.arrived(cx));
    app.settle_layout(cx);

    assert!(!asks(&app, cx));
    assert_eq!(project.files(), pulled);
    app.add("rkind", cx);
    assert_eq!(kept_text(&project.folder).matches("tab -\n").count(), tab_count(&app, cx));
}

// Breaks (bug): a file that the user accepted in another window is replaced by what this one holds, unasked.
#[gpui_kit::test]
fn a_file_used_in_another_window_waits_for_a_change(cx: &mut TestAppContext) {
    let project = Project::new();
    let app = project.open(cx);
    expand(&app, "sub", cx);
    let pulled = project.pull();
    answer_side(&project.home.path().join(".simple-ide"), &project.folder, Answer::Accept);

    let ports = app.ports(cx);
    cx.update(|cx| ports.side_files.arrived(cx));
    app.settle_layout(cx);

    assert!(!asks(&app, cx));
    assert_eq!(project.files(), pulled);
    app.add("rkind", cx);
    assert_eq!(kept_text(&project.folder).matches("tab -\n").count(), tab_count(&app, cx));
}

// Breaks (bug): the toast about the known settings waits for something else to draw the window.
#[gpui_kit::test]
fn settings_that_cannot_be_used_in_an_open_project_are_drawn(cx: &mut TestAppContext) {
    let project = Project::new();
    let app = project.open(cx);
    app.settle_layout(cx);
    // A file where the records' folder belongs: nothing can be read.
    let records = project.home.path().join(".simple-ide/signed");
    std::fs::remove_dir_all(&records).unwrap();
    std::fs::write(&records, "").unwrap();
    let drawn = std::rc::Rc::new(std::cell::Cell::new(false));
    let into = drawn.clone();
    let _observed = cx.update(|cx| cx.observe(&app.app, move |_, _| into.set(true)));

    let ports = app.ports(cx);
    cx.update(|cx| ports.side_files.arrived(cx));
    cx.run_until_parked();

    let notices = app.notices(cx);
    assert!(notices.iter().any(|notice| notice.contains("the list of known settings ")), "{notices:?}");
    assert!(drawn.get(), "no draw was asked for");
}

// Breaks (bug): after "Use These Settings" once, "Stay on Defaults" leaves the layout unsaved for good.
#[gpui_kit::test]
fn stay_after_an_earlier_use_saves_the_next_change(cx: &mut TestAppContext) {
    let project = Project::new();
    let app = project.open(cx);
    seed(&project.folder, PULLED);
    app.add("rkind", cx);
    answer(&app, "arrived-use", cx);
    app.add("rkind", cx);
    seed(&project.folder, "side 240\npanel rkind 0 0 1 1\ntab -\nlabel 0 later\n");
    write_side(&project.folder, "tree", PULLED_TREE);
    let later = project.layout();
    expand(&app, "sub", cx);

    answer(&app, "arrived-stay", cx);
    assert_eq!(project.layout(), later, "only a change of the user replaces the file");

    app.add("rkind", cx);
    assert_eq!(kept_text(&project.folder).matches("tab -\n").count(), tab_count(&app, cx));
}

// Breaks (bug): a layout that changed between the check and its read is neither shown nor asked about.
#[gpui_kit::test]
fn a_layout_that_changes_before_it_is_read_is_asked_about(cx: &mut TestAppContext) {
    let (home, (_guard, folder)) = (scratch_home(), dir());
    let app = open(cx, home.path(), None);
    let records = home.path().join(".simple-ide/signed");
    let noted = || std::fs::read_dir(&records).is_ok_and(|mut files| files.next().is_some());
    assert!(!noted());

    cx.update(|cx| app.app.update(cx, |app, cx| app.open_checked(folder.clone(), Origin::ByUser, cx)));
    // The check notes a new folder; the read comes after it.
    while !noted() {
        assert!(cx.executor().tick(), "the folder was never checked");
    }
    let file = seed(&folder, PULLED);
    let pulled = std::fs::read(&file).unwrap();
    app.settle_layout(cx);

    assert!(asks(&app, cx));
    assert_eq!(std::fs::read(&file).unwrap(), pulled);
}

// Breaks (bug): when another window answered meanwhile, what this one holds stays unwritten.
#[gpui_kit::test]
fn a_look_that_finds_nothing_writes_what_the_window_holds(cx: &mut TestAppContext) {
    let project = Project::new();
    let app = project.open(cx);
    expand(&app, "sub", cx);
    std::fs::remove_file(kept_file(&project.folder)).unwrap();
    std::fs::remove_file(project.tree_file()).unwrap();

    let ports = app.ports(cx);
    cx.update(|cx| ports.side_files.arrived(cx));
    app.settle_layout(cx);

    assert!(!asks(&app, cx));
    assert!(kept_file(&project.folder).exists());
    assert!(project.tree().contains("folder = sub"));
}

fn restored(project: &Project, concern: &str) -> String {
    let name = project_name(&project.folder);
    format!("Settings of {name} were restored: .side/{concern} was deleted.")
}

// Breaks (bug): a deleted file is taken for a pull, comes back without a word, or is told at every change.
#[gpui_kit::test]
fn a_deleted_file_is_written_again_and_told_of_once(cx: &mut TestAppContext) {
    let project = Project::new();
    let app = project.open(cx);
    for _ in 0..2 {
        std::fs::remove_file(kept_file(&project.folder)).unwrap();
        app.add("rkind", cx);
        assert!(!asks(&app, cx));
        assert_eq!(kept_text(&project.folder).matches("tab -\n").count(), tab_count(&app, cx));
        let notices = cx.update(|cx| app.app.read(cx).shown_notices());
        let shown: Vec<_> = notices.iter().map(|notice| (notice.title.clone(), notice.tone)).collect();
        assert_eq!(shown, [(restored(&project, "layout"), Tone::Warning)]);
        dismiss_all(&app, cx);
        app.add("rkind", cx);
        assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
    }

    std::fs::remove_file(project.tree_file()).unwrap();
    expand(&app, "sub", cx);
    assert!(project.tree().contains("folder = sub"));
    assert_eq!(app.notices(cx), [restored(&project, "tree")]);
}

// Breaks (bug): a write that ends after the window left its folder says that the new folder's settings were restored.
#[gpui_kit::test]
fn a_restored_layout_of_a_folder_that_was_left_is_not_told_of_the_next_one(cx: &mut TestAppContext) {
    let (project, other) = (Project::new(), Project::new());
    let app = project.open(cx);
    app.add("rkind", cx);
    std::fs::remove_file(kept_file(&project.folder)).unwrap();

    // Not `add`, which would end the write before the window leaves.
    cx.update_window(app.window.into(), |_, window, cx| window.click("new-rkind", cx)).unwrap();
    cx.update(|cx| app.app.update(cx, |app, cx| app.open_checked(other.folder.clone(), Origin::ByUser, cx)));
    app.settle_layout(cx);

    assert!(kept_file(&project.folder).exists(), "the write was on its way");
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
}

// Breaks (bug): a first layout ever, or a file whose deletion was told of or that was refused, reads as restored.
#[gpui_kit::test]
fn nothing_is_told_of_a_file_that_was_not_in_use(cx: &mut TestAppContext) {
    let (home, (_guard, fresh)) = (scratch_home(), dir());
    let app = open(cx, home.path(), Some(&fresh));
    app.add("rkind", cx);
    assert!(kept_file(&fresh).exists());
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));

    let (home, (_guard, refused)) = (scratch_home(), dir());
    let file = seed(&refused, ONE);
    answer_side(&home.path().join(".simple-ide"), &refused, Answer::Defaults);
    let app = open(cx, home.path(), Some(&refused));
    std::fs::remove_file(&file).unwrap();
    app.add("rkind", cx);
    assert!(file.exists());
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));

    let project = Project::new();
    std::fs::remove_file(kept_file(&project.folder)).unwrap();
    let app = project.open(cx);
    dismiss_all(&app, cx);
    app.add("rkind", cx);
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
}

fn terminal_window(cx: &mut TestAppContext, home: &Path, folder: &Path) -> Fixture {
    let variables = [("HOME", home.as_os_str())];
    let setup = ProjectsSetup { places: Some(places(home)), ..ProjectsSetup::none() };
    let window = size(px(1280.), px(800.));
    let app = open_launched(cx, window, WITH_TERMINAL, &Choices::all_on(), &variables, "/bin/sh", setup, Some(folder));
    app.settle_layout(cx);
    app.wait_until("the terminal", cx, |app, cx| app.terminal_focused(cx));
    app
}

/// A layout arrives, and a new terminal writes the window's own.
fn pull_under_a_terminal(app: &Fixture, folder: &Path, label: &str, cx: &mut TestAppContext) {
    seed(folder, &format!("side 240\npanel terminal 0 0 1 1\ntab -\nlabel 0 {label}\n"));
    app.add("terminal", cx);
    app.wait_until("the question", cx, asks);
}

// Breaks (bug): the keys are lost after an answer.
#[gpui_kit::test]
fn the_terminal_has_the_focus_again_after_each_answer(cx: &mut TestAppContext) {
    let (home, (_guard, folder)) = (scratch_home(), dir());
    let app = terminal_window(cx, home.path(), &folder);
    for (number, button) in ["arrived-restore", "arrived-stay", "arrived-use"].into_iter().enumerate() {
        pull_under_a_terminal(&app, &folder, &format!("pulled {number}"), cx);
        answer(&app, button, cx);
        app.wait_until("the terminal", cx, |app, cx| app.terminal_focused(cx));
    }
}

// Breaks (bug): the question of a folder that went, or was left, stays.
#[gpui_kit::test]
fn the_question_goes_with_its_folder(cx: &mut TestAppContext) {
    let project = Project::new();
    let app = project.open(cx);
    project.pull();
    app.add("rkind", cx);
    let ports = app.ports(cx);
    cx.update(|cx| ports.folder_gone.report(cx));
    app.settle_layout(cx);
    assert!(!asks(&app, cx) && !app.shows("arrived-use", cx));

    let (project, other) = (Project::new(), Project::new());
    let app = project.open(cx);
    project.pull();
    app.add("rkind", cx);
    assert!(asks(&app, cx));
    cx.update(|cx| app.app.update(cx, |app, cx| app.open_checked(other.folder.clone(), Origin::ByUser, cx)));
    app.settle_layout(cx);
    assert!(!asks(&app, cx) && !app.shows("arrived-use", cx));
}

// Breaks (bug): an answer that cannot be kept is asked for again at every change, or the file is written over.
#[gpui_kit::test]
fn an_answer_that_cannot_be_kept_ends_the_asking(cx: &mut TestAppContext) {
    let project = Project::new();
    let app = project.open(cx);
    let pulled = project.pull();
    app.add("rkind", cx);
    // A file where the records' folder belongs: nothing can be noted.
    let records = project.home.path().join(".simple-ide/signed");
    std::fs::remove_dir_all(&records).unwrap();
    std::fs::write(&records, "").unwrap();

    answer(&app, "arrived-restore", cx);
    app.add("rkind", cx);

    assert!(!asks(&app, cx));
    assert_eq!(project.files(), pulled);
    let notices = app.notices(cx);
    // The layout that cannot be saved afterwards has its own notice.
    let told = notices.iter().filter(|notice| notice.contains("the list of known settings ")).count();
    assert_eq!(told, 1, "{notices:?}");
}

// Breaks (bug): the modal question holds the app open.
#[gpui_kit::test]
fn quit_works_while_it_is_asked(cx: &mut TestAppContext) {
    let (home, (_guard, folder)) = (scratch_home(), dir());
    seed(&folder, ONE);
    let at_the_opening = open(cx, home.path(), Some(&folder));
    assert!(asks(&at_the_opening, cx));
    at_the_opening.window_action("window::Quit", cx);
    at_the_opening.wait_closed(cx);

    let project = Project::new();
    let in_the_project = project.open(cx);
    let pulled = project.pull();
    in_the_project.add("rkind", cx);
    assert!(asks(&in_the_project, cx));
    in_the_project.window_action("window::Quit", cx);
    in_the_project.wait_closed(cx);
    assert_eq!(project.files(), pulled);
}

// Breaks (bug): a change made while the answer is being kept replaces the settings that were just accepted.
#[gpui_kit::test]
fn a_change_made_right_after_use_these_settings_writes_nothing(cx: &mut TestAppContext) {
    let project = Project::new();
    let app = project.open(cx);
    let pulled = project.pull();
    app.add("rkind", cx);
    app.wait_for_buttons(cx);

    let before = records(project.home.path());
    cx.update_window(app.window.into(), |_, window, cx| window.click("arrived-use", cx)).unwrap();
    // One task at a time: the answer is on the disk, and the window has not heard of it yet.
    while records(project.home.path()) == before {
        assert!(cx.executor().tick(), "the answer was never kept");
    }
    cx.update_window(app.window.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("new-rkind", cx);
        window.render_frame(cx);
    })
    .unwrap();
    app.settle_layout(cx);

    assert_eq!(project.files(), pulled);
}

// Breaks (bug): the question lies over the window's own close question, which then closes the wrong one of the two.
#[gpui_kit::test]
fn a_close_that_asks_meanwhile_is_not_covered(cx: &mut TestAppContext) {
    let (home, (_guard, folder)) = (scratch_home(), dir());
    write_side(&folder, "tree", "# tree\nformat = 1\n");
    accept(home.path(), &folder);
    let variables = [("HOME", home.path().as_os_str())];
    let setup = ProjectsSetup { places: Some(places(home.path())), ..ProjectsSetup::none() };
    let window = size(px(1280.), px(800.));
    let app = open_launched(cx, window, SCRIPT_ONLY, &Choices::all_on(), &variables, "/bin/sh", setup, Some(&folder));
    app.settle_layout(cx);
    script(1).answer(busy("sleep"));
    write_side(&folder, "notes", "mine\n");

    let side_files = app.ports(cx).side_files;
    // The disk has not been looked at when the close comes.
    cx.update(|cx| side_files.arrived(cx));
    app.system_close(cx);
    app.settle_layout(cx);

    app.wait_window_question(cx);
    assert!(!asks(&app, cx));
}
