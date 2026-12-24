//! What an open does and does not do: no work before it, off the UI thread, one tab, no half of one, and what
//! each file that cannot open says.

use std::process::Command;

use ::frame::test_support::{AppAssets, ShownNotice};
use contract::points::{FileOpener, ItemKind};
use contract::{AddMode, FileRequest, ItemKey, NoRoom, Placement, PlacementHost, WorkItem};
use editor_component::test_support::{Hold, Step};
use gpui_kit::component::Root;
use gpui_kit::{AssetSource as _, px, size};

use super::*;

const WITH_TERMINAL: &[contract::Component] =
    &[file_tree_component::COMPONENT, editor_component::COMPONENT, terminal_component::COMPONENT];
const TREE_ONLY: &[contract::Component] = &[file_tree_component::COMPONENT];
const NO_TREE: &[contract::Component] = &[editor_component::COMPONENT, terminal_component::COMPONENT];

impl Fixture {
    fn hold_step(&self, step: Step, cx: &mut TestAppContext) -> Hold {
        cx.update(|cx| Hold::new(step, cx))
    }

    fn set_home(&self, home: &Path, cx: &mut TestAppContext) {
        cx.update(|cx| self.app.update(cx, |window, cx| window.set_home(home.to_path_buf(), cx)));
    }

    pub(crate) fn editor_icon(&self, cx: &mut TestAppContext) -> KindState {
        cx.update_window(self.window.into(), |_, window, cx| self.app.read(cx).kind_icon("editor", window, cx)).unwrap()
    }

    fn hint_shown(&self, cx: &mut TestAppContext) -> Option<String> {
        cx.update(|cx| self.app.read(cx).hint_text(cx))
    }

    fn left_of(&self, id: &'static str, cx: &mut TestAppContext) -> f32 {
        cx.update_window(self.window.into(), |_, window, _| f32::from(window.find(id).bounds().origin.x)).unwrap()
    }

    fn double_click_row(&self, name: &str, cx: &mut TestAppContext) {
        let row = self.row_of_file(name, cx);
        cx.update_window(self.window.into(), |_, window, cx| window.double_click(("row", row), cx)).unwrap();
        cx.run_until_parked();
        self.frame(cx);
    }

    fn row_of_file(&self, name: &str, cx: &mut TestAppContext) -> usize {
        self.tree_names(cx).iter().position(|n| n == name).unwrap_or_else(|| panic!("no row {name}"))
    }

    /// The details of the newest toast, which is then closed.
    fn take_toast(&self, cx: &mut TestAppContext) -> (String, String) {
        self.wait_until("a toast", cx, |app, cx| !app.notices(cx).is_empty());
        let detail = cx.update(|cx| self.app.read(cx).notice_details());
        let shown: Vec<ShownNotice> = self.shown_notices(cx);
        assert_eq!(shown.len(), 1, "{shown:?}");
        self.click(("toast-close", shown[0].id as usize), cx);
        (shown[0].title.clone(), detail[0].clone())
    }
}

fn threads() -> usize {
    std::fs::read_dir("/proc/self/task").unwrap().count()
}

const CHILD: &str = "SIMPLE_IDE_TEST_EDITOR_THREADS";

/// Runs this test alone in a new process, where no other test makes threads, and answers the threads of a window with
/// a listed folder and nothing opened.
fn threads_of_a_window(with: &str) -> usize {
    let test = concat!(module_path!(), "::no_editor_work_is_done_before_the_first_open");
    let test = test.split_once("::").unwrap().1;
    let out = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, "--test-threads=1", "--nocapture"])
        .env(CHILD, with)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{text}");
    let count = text.split("THREADS ").nth(1).and_then(|rest| rest.split_whitespace().next());
    count.unwrap_or_else(|| panic!("no count in {text}")).parse().unwrap()
}

// Breaks (bug): a watch or a thread started when the Editor starts, or a file read before one is asked for.
#[gpui_kit::test]
fn no_editor_work_is_done_before_the_first_open(cx: &mut TestAppContext) {
    let Ok(with) = std::env::var(CHILD) else {
        assert_eq!(threads_of_a_window("editor"), threads_of_a_window("none"));
        return;
    };
    let (_guard, folder) = two_files();
    let holds = cx.update(|cx| [Step::Identity, Step::Open, Step::Look].map(|step| Hold::new(step, cx)));
    let list = if with == "editor" { TREE_AND_EDITOR } else { TREE_ONLY };
    let app = open_list(cx, list, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| !a.tree_names(cx).is_empty());
    assert_eq!(holds.map(|hold| hold.arrived()), [0, 0, 0]);
    assert_eq!(live_documents(), 0);
    println!("THREADS {}", threads());
}

// Breaks (bug): a link resolved or a file read on the UI thread; a second request during the read makes a
// second read or a second tab.
#[gpui_kit::test]
fn a_file_is_resolved_and_read_off_the_ui_thread_and_once(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    std::os::unix::fs::symlink("a.txt", folder.join("la")).unwrap();
    let app = opened(cx, &folder);
    let identity = app.hold_step(Step::Identity, cx);
    let read = app.hold_step(Step::Open, cx);
    app.open_file(folder.join("a.txt").to_str().unwrap(), Opening::Keep, cx);
    // Its position shows below that the second request got as far as the read.
    app.reveal(&folder.join("la"), (2, 1), Opening::Reveal, cx);
    assert_eq!(identity.arrived(), 2);
    assert!(!identity.ran_on_ui_thread());
    // One after the other: both together, either could be first and name the tab.
    identity.release_one();
    app.wait_until("the read to be held", cx, |_, _| read.arrived() > 0);
    identity.release_one();
    cx.run_until_parked();
    assert_eq!(read.arrived(), 1, "one read for one file");
    assert!(!read.ran_on_ui_thread());
    assert!(app.tabs(cx).is_empty(), "the tab comes with the text");
    drop(read);
    app.wait_for_editor_text("hello\nworld\n", cx);
    app.wait_for_cursor((1, 0), cx);
    assert_eq!(app.tabs(cx), ["a.txt"]);
}

// Breaks (bug): the whole text put into the editor again at a later draw or activation; a file of mixed line
// endings shown otherwise than it was decoded.
#[gpui_kit::test]
fn the_text_is_set_once_per_open_and_mixed_endings_stay_as_read(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    std::fs::write(folder.join("m.txt"), "one\r\ntwo\n").unwrap();
    let app = opened(cx, &folder);
    app.keep_open(&folder.join("m.txt"), "one\r\ntwo\n", cx);
    let view = app.view(cx);
    app.keep_open(&folder.join("a.txt"), "hello\nworld\n", cx);
    app.select_tab("m.txt", cx);
    app.frame(cx);
    assert_eq!(cx.update(|cx| view.read(cx).texts_set()), 1);
}

// Breaks (bug): a click or Space takes the focus from the tree; a double click or Enter leaves the text
// without it.
#[gpui_kit::test]
fn a_preview_leaves_the_focus_in_the_tree_and_a_kept_open_puts_it_in_the_text(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let app = opened(cx, &folder);
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.tree_row(app.row_of_file("a.txt", cx), cx);
    app.wait_for_editor_text("hello\nworld\n", cx);
    assert!(app.tree_has_focus(cx), "a click");
    app.press_key("space", cx);
    app.frame(cx);
    assert!(app.tree_has_focus(cx), "Space");

    app.press_key("enter", cx);
    app.wait_until("Enter to focus the text", cx, |app, cx| app.editor_icon(cx) == KindState::Focused);
    app.type_key("x", Some("x"), cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("xhello\nworld\n"), "Enter");

    app.double_click_row("b.txt", cx);
    app.wait_for_editor_text("second\n", cx);
    app.type_key("y", Some("y"), cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("ysecond\n"), "a double click");
}

// Breaks (bug): a Reveal of a file in a hidden panel leaves it hidden, puts the panel elsewhere, shows another
// tab, leaves a preview a preview, or leaves the focus outside the text.
#[gpui_kit::test]
fn a_reveal_shows_the_hidden_panel_where_it_was_with_the_focus_in_the_text(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let (a, b) = (folder.join("a.txt"), folder.join("b.txt"));
    let app = open_list(cx, WITH_TERMINAL, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| !a.tree_names(cx).is_empty());
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.keep_open(&a, "hello\nworld\n", cx);
    app.open_file(b.to_str().unwrap(), Opening::Preview, cx);
    app.wait_for_editor_text("second\n", cx);
    let before = app.panel_with("a.txt", cx);
    for (name, path, text) in [("a.txt", &a, "hello\nworld\n"), ("b.txt", &b, "second\n")] {
        app.click("kind-editor", cx);
        app.frame(cx);
        if app.editor_icon(cx) != KindState::Hidden {
            app.click("kind-editor", cx);
            app.frame(cx);
        }
        assert_eq!(app.editor_icon(cx), KindState::Hidden, "precondition");

        app.open_file(path.to_str().unwrap(), Opening::Reveal, cx);
        app.wait_until("the panel", cx, |app, cx| app.editor_icon(cx) == KindState::Focused);
        assert_eq!(app.panel_with("a.txt", cx).id, before.id);
        assert_eq!(app.active_tab(cx).as_deref(), Some(name));
        app.type_key("x", Some("x"), cx);
        assert_eq!(app.editor_text(cx), Some(format!("x{text}")));
        app.type_key("ctrl-z", None, cx);
    }
    assert!(app.preview_labels(cx).is_empty());
}

// Breaks (bug): with no room the file makes half a tab (an item that lives on, or keeps its folder watched), or
// says nothing.
#[gpui_kit::test]
fn with_no_room_a_file_gives_one_toast_and_leaves_nothing(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let app = open_list(cx, WITH_TERMINAL, Some(&folder));
    app.resize(640., 400., cx);
    let upper = app.panel_with("sh 1", cx).id;
    app.split_down(upper, cx);
    app.frame(cx);
    let before = app.panels(cx);
    let path = folder.join("a.txt");
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    assert_eq!(
        app.take_toast(cx),
        (
            "Cannot open a.txt: not enough room.".to_string(),
            "Hide or close a panel, then open the file again.".to_string()
        )
    );
    assert_eq!(app.panels(cx), before);
    app.wait_until("the item to be dropped", cx, |_, _| live_documents() == 0);
}

// Breaks (bug): a tab for a file that cannot open, a toast with another reason or in another window, the tree's row
// losing the selection, a pipe that stops the window.
#[gpui_kit::test]
fn each_file_that_cannot_open_says_why_in_its_own_window_only(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    std::fs::write(folder.join("zero.txt"), b"a\0b").unwrap();
    std::fs::write(folder.join("utf16.txt"), b"a\0b\0").unwrap();
    std::fs::write(folder.join("fake.png"), "text").unwrap();
    std::fs::create_dir(folder.join("sub")).unwrap();
    assert!(Command::new("mkfifo").arg(folder.join("pipe")).status().unwrap().success());
    std::fs::write(folder.join("locked.txt"), "x").unwrap();
    std::fs::set_permissions(folder.join("locked.txt"), std::fs::Permissions::from_mode(0o000)).unwrap();
    std::fs::create_dir(folder.join("deep")).unwrap();
    std::fs::write(folder.join("deep").join("blob.bin"), b"\x89BIN\x00\x01").unwrap();
    let other = opened(cx, &folder);
    let app = opened(cx, &folder);
    let zero = "It holds a zero byte. Text files and images open here.";
    let not_regular = "Folders, pipes and devices do not open in the editor.";
    // The file asked for and the two lines' own words.
    let mut cases = vec![
        ("zero.txt", "not a text file", zero),
        ("deep/blob.bin", "not a text file", zero),
        ("utf16.txt", "not a text file", "It looks like UTF-16 without a byte-order mark, which is not read here."),
        ("fake.png", "not an image", "The file is damaged or not in a format simple-ide reads."),
        ("sub", "not a regular file", not_regular),
        ("pipe", "not a regular file", not_regular),
        ("deep/gone.txt", "it no longer exists", "It was deleted or renamed outside simple-ide."),
    ];
    if std::fs::read(folder.join("locked.txt")).is_ok() {
        eprintln!("SKIPPED the permission row: root reads a 0000 file");
    } else {
        cases.push(("locked.txt", "permission denied", "Check the file's permissions, then open it again."));
    }
    for (name, reason, detail) in cases {
        app.open_file(folder.join(name).to_str().unwrap(), Opening::Keep, cx);
        assert_eq!(app.take_toast(cx), (format!("Cannot open {name}: {reason}."), detail.to_string()), "{name}");
        assert!(app.tabs(cx).is_empty(), "{name}: {:?}", app.tabs(cx));
    }
    assert!(other.notices(cx).is_empty(), "{:?}", other.notices(cx));

    app.tree_row(app.row_of_file("zero.txt", cx), cx);
    app.take_toast(cx);
    assert_eq!(app.selected(cx).as_deref(), Some("zero.txt"));
    app.keep_open(&folder.join("a.txt"), "hello\nworld\n", cx);
}

// Breaks (bug): a window closed during a read panics when the read ends, or keeps the file's item alive.
#[gpui_kit::test]
fn a_window_closed_during_a_read_takes_nothing_from_it(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let app = opened(cx, &folder);
    let read = app.hold_step(Step::Open, cx);
    app.open_file(folder.join("a.txt").to_str().unwrap(), Opening::Keep, cx);
    assert_eq!(read.arrived(), 1);
    let Fixture { window, app, _home, .. } = app;
    drop(app);
    cx.update_window(window.into(), |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();
    drop(read);
    cx.run_until_parked();
    assert_eq!(live_documents(), 0);
}

// Breaks (bug): the badge counts something else than the open files; the last closed tab leaves its panel or
// takes the icon; a closed tab or window keeps its item alive.
#[gpui_kit::test]
fn an_open_file_lives_as_long_as_its_tab_or_window(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let app = open_list(cx, WITH_TERMINAL, Some(&folder));
    let without = app.panels(cx).len();
    app.keep_open(&folder.join("a.txt"), "hello\nworld\n", cx);
    app.keep_open(&folder.join("b.txt"), "second\n", cx);
    assert_eq!(cx.update(|cx| app.app.read(cx).kind_badge_label("editor", cx)).as_deref(), Some("2"));
    assert_eq!(live_documents(), 2);
    app.close_tab("a.txt", cx);
    app.close_tab("b.txt", cx);
    app.wait_until("both items to be dropped", cx, |_, _| live_documents() == 0);
    assert_eq!(app.panels(cx).len(), without);
    assert!(app.shows("kind-editor", cx));

    app.keep_open(&folder.join("a.txt"), "hello\nworld\n", cx);
    let Fixture { window, app, _home, .. } = app;
    drop(app);
    cx.update_window(window.into(), |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();
    assert_eq!(live_documents(), 0);
}

// Breaks (bug): the Editor's icon out of its place; a click with no file open makes a tab or a file
// (a "New Editor"), leaves the tree without the focus, or shows the other phrase.
#[gpui_kit::test]
fn the_editor_icon_with_no_file_open_points_at_the_tree(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let app = open_list(cx, WITH_TERMINAL, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| !a.tree_names(cx).is_empty());
    assert_eq!((app.left_of("kind-editor", cx), app.left_of("kind-terminal", cx)), (288., 328.));
    let before = (app.panels(cx), std::fs::read_dir(&folder).unwrap().count());
    app.click("kind-editor", cx);
    app.frame(cx);
    assert_eq!((app.panels(cx), std::fs::read_dir(&folder).unwrap().count()), before);
    assert!(app.tree_has_focus(cx));
    assert_eq!(app.hint_shown(cx).as_deref(), Some("No file is open. Click a file in the tree to open it here."));
    app.click("title-app", cx);
    app.frame(cx);
    assert_eq!(app.hint_shown(cx), None);

    let (_other, two) = two_files();
    let no_tree = open_list(cx, NO_TREE, Some(&two));
    no_tree.click("kind-editor", cx);
    no_tree.frame(cx);
    assert_eq!(
        no_tree.hint_shown(cx).as_deref(),
        Some("No file is open. Files open here when another part opens one.")
    );
}

// Breaks (bug): a tooltip or a toast with the absolute path of a file of the open
// folder or of the home folder; a tooltip gone because the short path reads like the label; a mono range left over from
// the long path; a tab that asks the disk while it is drawn.
#[gpui_kit::test]
fn a_tab_and_a_toast_name_a_file_below_the_folder_or_the_home_and_the_look_waits(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let (_home, home) = two_files();
    let (_outside, outside) = two_files();
    std::fs::create_dir(folder.join("deep")).unwrap();
    std::fs::write(folder.join("deep").join("c.txt"), "third\n").unwrap();
    std::fs::write(home.join("d.txt"), "fourth\n").unwrap();
    let path = folder.join("a.txt");
    let app = opened(cx, &folder);
    app.set_home(&home, cx);
    app.keep_open(&path, "hello\nworld\n", cx);
    app.keep_open(&folder.join("deep").join("c.txt"), "third\n", cx);
    app.keep_open(&home.join("d.txt"), "fourth\n", cx);
    app.keep_open(&outside.join("b.txt"), "second\n", cx);
    let tooltips: Vec<String> = app.first_strip(cx).tabs.into_iter().map(|tab| tab.tooltip.0.to_string()).collect();
    assert_eq!(tooltips, ["a.txt", "deep/c.txt", "~/d.txt", &outside.join("b.txt").display().to_string()]);

    for (missing, shown) in [
        (folder.join("gone.txt"), "gone.txt".to_string()),
        (folder.join("deep").join("gone.txt"), "deep/gone.txt".to_string()),
        (home.join("gone.txt"), "~/gone.txt".to_string()),
        (outside.join("gone.txt"), outside.join("gone.txt").display().to_string()),
    ] {
        app.open_file(missing.to_str().unwrap(), Opening::Keep, cx);
        app.wait_until("a toast", cx, |app, cx| !app.notices(cx).is_empty());
        assert_eq!(app.drawn(cx)[0].title.mono, Some(12..12 + shown.len()), "{shown}: the path in the mono font");
        assert_eq!(app.take_toast(cx).0, format!("Cannot open {shown}: it no longer exists."));
    }

    let look = app.hold_step(Step::Look, cx);
    std::fs::remove_file(&path).unwrap();
    app.wait_for_files("the look", cx, |_, _| look.arrived() > 0);
    app.select_tab("a.txt", cx);
    app.frame(cx);
    assert!(!app.first_strip(cx).tabs[0].strike, "not known until the look answers");
    drop(look);
    app.wait_until("the deleted mark", cx, |app, cx| app.first_strip(cx).tabs[0].strike);
}

/// A `Placement` that keeps the item it is given and counts the calls to keep it.
#[derive(Default)]
struct Recorder {
    item: RefCell<Option<Box<dyn WorkItem>>>,
    keeps: std::cell::Cell<usize>,
}

impl PlacementHost for Recorder {
    fn add(&self, item: Box<dyn WorkItem>, _: AddMode, _: &mut gpui_kit::App) -> Result<ItemKey, NoRoom> {
        *self.item.borrow_mut() = Some(item);
        Ok(ItemKey(1))
    }
    fn show(&self, _: ItemKey, _: bool, _: &mut gpui_kit::App) {}
    fn keep(&self, _: ItemKey, _: &mut gpui_kit::App) {
        self.keeps.set(self.keeps.get() + 1);
    }
    fn close(&self, _: ItemKey, _: &mut gpui_kit::App) {}
    fn exists(&self, _: ItemKey, _: &gpui_kit::App) -> bool {
        true
    }
}

// Breaks (bug): a preview tab's `keep` asked at every later edit, or not at the first.
#[gpui_kit::test]
fn only_the_first_edit_of_a_preview_keeps_its_tab(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let app = opened(cx, &folder);
    let ports = app.ports(cx);
    let recorder = Rc::new(Recorder::default());
    cx.update(|cx| {
        let parts = app.app.read(cx).parts().clone();
        let open = ports.contributions.of::<FileOpener>()[0].open;
        let request = FileRequest { path: folder.join("a.txt"), at: None, opening: Opening::Preview };
        open(request, &parts, ports.clone(), Placement::new(recorder.clone()), cx);
    });
    app.wait_until("the item", cx, |_, _| recorder.item.borrow().is_some());
    let view = cx.update(|_| recorder.item.borrow().as_ref().unwrap().view());
    let window = cx.open_window(size(px(400.), px(300.)), |window, cx| Root::new(view.clone(), window, cx));
    cx.run_until_parked();
    cx.update_window(window.into(), |_, window, cx| window.render_frame(cx)).unwrap();
    let view = view.downcast::<TextView>().unwrap();
    assert_eq!(recorder.keeps.get(), 0);
    for letter in ["x", "y", "z"] {
        cx.update_window(window.into(), |_, window, cx| view.update(cx, |view, cx| view.insert(letter, window, cx)))
            .unwrap();
        cx.run_until_parked();
    }
    assert_eq!(cx.update(|cx| view.read(cx).text(cx)).as_deref(), Some("xyzhello\nworld\n"));
    assert_eq!(recorder.keeps.get(), 1);
}

// Breaks: the empty work area takes its buttons from the Editor, the first kind in the strip,
// which has none, so New Terminal is gone and Enter after the last terminal's exit does nothing; a hidden Editor takes
// the place of Terminal's button.
#[gpui_kit::test]
fn with_the_editor_on_the_empty_work_area_still_makes_a_terminal(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let app = open_list(cx, WITH_TERMINAL, Some(&folder));
    let exit = |app: &Fixture, cx: &mut TestAppContext| {
        app.run("exit", cx);
        app.wait_until("the panel to leave", cx, |app, cx| app.shows_empty_state(cx));
    };
    exit(&app, cx);
    let tree_line = "Open a file from the tree, or use the icons in the strip below.";
    assert_eq!(app.empty_lines(cx), ["Nothing is open.", "New Terminal", tree_line]);
    assert!(app.empty_button_has_focus(cx));
    app.press_enter(cx);
    assert_eq!(app.tabs(cx), ["sh 1"]);

    exit(&app, cx);
    app.click("new-terminal-empty", cx);
    app.frame(cx);
    assert_eq!(app.tabs(cx), ["sh 1"]);

    app.keep_open(&folder.join("a.txt"), "hello\nworld\n", cx);
    app.click("kind-editor", cx);
    app.frame(cx);
    app.select_tab("sh 1", cx);
    exit(&app, cx);
    let hint = "Or use the icons in the strip below.";
    assert_eq!(app.empty_lines(cx), ["All panels are hidden.", "Show Editor", "1 open", "New Terminal", hint]);
    app.click("new-terminal-empty", cx);
    app.frame(cx);
    assert_eq!(app.tabs(cx), ["sh 1"], "the Editor's panel stays hidden");

    exit(&app, cx);
    app.press_enter(cx);
    assert_eq!(app.tabs(cx), ["a.txt"], "Enter is the first button's");
}

// Breaks: the strip draws the plain file for the Editor, or nothing: the build embeds only the icons it names.
#[test]
fn the_editors_icon_in_the_strip_is_file_code() {
    let mut start = contract::Start::new();
    (editor_component::COMPONENT.start)(&mut start);
    let given = contract::Contributions::new(start.into_contributions());
    let icon = given.of::<ItemKind>()[0].icon;
    assert_eq!(icon, gpui_kit::assets::IconName::FileCode);
    assert!(AppAssets.load(&icon.path()).unwrap().is_some());
}
