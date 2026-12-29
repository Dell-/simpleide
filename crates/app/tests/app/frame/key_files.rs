//! The user's keys file and a running window: what is read, what is written, and when.

use std::fs;
use std::thread::{self, JoinHandle};

use ::frame::test_support::{Origin, shortcut_undo};
use workbench::shortcuts::{Edit, Key, Level, System};

use gpui_kit::Action as _;

use super::process_init::{init_on_once, window_with};
use super::projects_support::setup;
use super::shortcuts::changes::{change, given};
use super::shortcuts::{InTree, InWindow, TEXTS, WITH_PROBE, bound, done, press};
use super::*;

const HEAD: &str = "# simple-ide: keyboard shortcuts\nformat = 1\n";
const CANNOT_READ: &str = "Cannot read the keyboard shortcuts";
const CANNOT_SAVE: &str = "Cannot save the keyboard shortcuts";

/// A state folder that does not exist yet, and an open project beside it.
struct Disk {
    _guard: tempfile::TempDir,
    state: PathBuf,
    folder: PathBuf,
}

impl Disk {
    fn new() -> Self {
        let (guard, root) = dir();
        let (state, folder) = (root.join("state"), root.join("project"));
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("a.txt"), "one").unwrap();
        Disk { _guard: guard, state, folder }
    }

    fn keys_file(&self) -> PathBuf {
        self.state.join("keys")
    }

    fn write(&self, lines: &str) {
        fs::create_dir_all(&self.state).unwrap();
        fs::write(self.keys_file(), format!("{HEAD}{lines}")).unwrap();
    }

    fn lines(&self) -> Vec<String> {
        let text = fs::read_to_string(self.keys_file()).unwrap_or_default();
        text.strip_prefix(HEAD).unwrap_or(&text).lines().map(str::to_string).collect()
    }

    fn window(&self, cx: &mut TestAppContext) -> Fixture {
        let app = window_with(cx, Some(&self.folder), setup(&self.state, Origin::ByUser));
        cx.run_until_parked();
        done();
        app
    }

    /// Takes the lock of the keys file, as another window does, and lets it go after `time`.
    fn hold_lock(&self, time: Duration) -> JoinHandle<()> {
        fs::create_dir_all(&self.state).unwrap();
        let file = fs::File::create(self.state.join("keys.lock")).unwrap();
        file.lock().unwrap();
        thread::spawn(move || {
            thread::sleep(time);
            drop(file);
        })
    }
}

fn in_window(cx: &mut TestAppContext) -> Vec<String> {
    bound(&[InWindow.name()], cx).into_iter().map(|(_, key, _)| key).collect()
}

fn activate(app: &Fixture, cx: &mut TestAppContext) {
    gpui_kit::VisualTestContext::from_window(app.window.into(), cx).deactivate_window();
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    cx.run_until_parked();
}

fn dismiss_all(app: &Fixture, cx: &mut TestAppContext) {
    let shown = cx.update(|cx| app.app.read(cx).shown_notices());
    cx.update(|cx| app.app.update(cx, |app, cx| shown.iter().for_each(|notice| app.dismiss_notice(notice.id, cx))));
}

// Break (bug): the file is not read, or the lines of another system are used.
#[gpui_kit::test]
fn a_window_starts_with_the_keys_of_its_system_in_the_file(cx: &mut TestAppContext) {
    let disk = Disk::new();
    disk.write("linux.probe-window = f9\nmacos.probe-tree-row = f10\n");
    let _home = init_on_once(cx, WITH_PROBE, System::Linux);
    let app = disk.window(cx);

    assert_eq!(press(&app, "f9", cx), ["window"]);
    assert!(press(&app, "f8", cx).is_empty(), "the old key is still bound");
    assert_eq!(bound(&[InTree.name()], cx)[0].1, "f8", "a line of macOS is used on Linux");
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
}

// Break (bug): another window's change waits for a restart.
#[gpui_kit::test]
fn a_file_changed_behind_the_window_acts_after_its_next_activation(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = init_on_once(cx, WITH_PROBE, System::Linux);
    let app = disk.window(cx);
    activate(&app, cx);
    disk.write("linux.probe-window = f9\n");
    assert!(press(&app, "f9", cx).is_empty());

    activate(&app, cx);
    assert_eq!(press(&app, "f9", cx), ["window"]);

    fs::remove_file(disk.keys_file()).unwrap();
    activate(&app, cx);
    assert_eq!(press(&app, "f8", cx), ["window"]);
}

// Break (bug): a change is lost at the next launch, or its undo leaves the line behind.
#[gpui_kit::test]
fn a_change_is_written_to_the_file_and_its_undo_takes_the_line_out(cx: &mut TestAppContext) {
    let disk = Disk::new();
    disk.write("linux.next-tab = f6\nmacos.quit = cmd-q\n");
    let _home = init_on_once(cx, TEXTS, System::Linux);
    let app = disk.window(cx);

    let undo = change(Level::Global, given("close-tab", "f9"), cx);
    cx.run_until_parked();
    assert_eq!(disk.lines(), ["linux.next-tab = f6", "macos.quit = cmd-q", "linux.close-tab = f9"]);

    change(Level::Global, undo, cx);
    cx.run_until_parked();
    assert_eq!(disk.lines(), ["linux.next-tab = f6", "macos.quit = cmd-q"]);
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
}

// Break (bug): the answer of a read that started before a change brings back the old keys.
#[gpui_kit::test]
fn a_read_that_started_before_a_change_does_not_undo_it(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = init_on_once(cx, WITH_PROBE, System::Linux);
    let app = disk.window(cx);

    for ticks in 0..40 {
        disk.write("");
        activate(&app, cx);
        gpui_kit::VisualTestContext::from_window(app.window.into(), cx).deactivate_window();
        cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
        for _ in 0..ticks {
            cx.executor().tick();
        }
        change(Level::Global, given("probe-window", "f9"), cx);
        loop {
            assert_eq!(in_window(cx), ["f9"], "after {ticks} ticks of the read");
            if !cx.executor().tick() {
                break;
            }
        }
    }
}

// Break (bug): an activation while a write waits reads the file as it was and puts the old keys back.
// Many runs: which of a write and a read goes first is the scheduler's choice.
#[gpui_kit::test(iterations = 20)]
fn an_activation_while_a_write_waits_keeps_the_new_key(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = init_on_once(cx, WITH_PROBE, System::Linux);
    let app = disk.window(cx);
    gpui_kit::VisualTestContext::from_window(app.window.into(), cx).deactivate_window();
    let held = disk.hold_lock(Duration::from_millis(20));

    change(Level::Global, given("probe-window", "f9"), cx);
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    loop {
        assert_eq!(in_window(cx), ["f9"]);
        if !cx.executor().tick() {
            break;
        }
    }
    held.join().unwrap();
    assert_eq!(disk.lines(), ["linux.probe-window = f9"]);
}

// Break (bug): a file that cannot be used ends the start, is overwritten, or is told at every activation.
#[gpui_kit::test]
fn a_file_that_cannot_be_used_is_told_once_and_left_as_it_is(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = init_on_once(cx, WITH_PROBE, System::Linux);
    let app = disk.window(cx);
    let file = disk.keys_file().display().to_string();
    let cases = [
        ("this is no line\n", "line 3 is not valid"),
        ("linux.probe-window = nonsense\n", "linux.probe-window has something that is not a key"),
    ];
    for (lines, reason) in cases {
        disk.write("linux.probe-window = f9\n");
        activate(&app, cx);
        disk.write(lines);
        let written = fs::read(disk.keys_file()).unwrap();

        activate(&app, cx);
        assert_eq!(press(&app, "f8", cx), ["window"], "the default keys are used");
        assert_eq!(app.notices(cx), [format!("{CANNOT_READ} {file}: {reason}.")]);
        dismiss_all(&app, cx);
        activate(&app, cx);
        assert!(app.notices(cx).is_empty(), "told again: {:?}", app.notices(cx));
        assert_eq!(fs::read(disk.keys_file()).unwrap(), written);
    }
}

// Break (bug): the notice still says that the default keys are used after a change made the file good.
#[gpui_kit::test]
fn a_change_that_makes_the_file_good_takes_the_notice_away(cx: &mut TestAppContext) {
    let disk = Disk::new();
    disk.write("linux.probe-window = nonsense\n");
    let _home = init_on_once(cx, WITH_PROBE, System::Linux);
    let app = disk.window(cx);
    assert_eq!(app.notices_with(CANNOT_READ, cx), 1);

    // Any write leaves the refused lines out.
    change(Level::Global, given("probe-tree-row", "f10"), cx);
    cx.run_until_parked();
    assert_eq!(app.notices_with(CANNOT_READ, cx), 0);

    disk.write("linux.probe-window = nonsense\n");
    activate(&app, cx);
    assert_eq!(app.notices_with(CANNOT_READ, cx), 1, "a new fault is told");
}

// Break (bug): the answer of a write brings the file's old line into the undo of a later change.
#[gpui_kit::test]
fn the_undo_of_a_later_change_survives_the_earlier_ones_answer(cx: &mut TestAppContext) {
    let disk = Disk::new();
    // Only a write over a refused file answers with lines for the undo.
    disk.write("linux.probe-window = f11\nlinux.probe-tree-row = nonsense\n");
    let _home = init_on_once(cx, WITH_PROBE, System::Linux);
    let _app = disk.window(cx);

    change(Level::Global, given("probe-window", "f9"), cx);
    let undo = change(Level::Global, given("probe-window", "f10"), cx);
    cx.run_until_parked();

    assert_eq!(cx.update(shortcut_undo), undo);
}

// Break (bug): the window shows a key that is not kept, or takes a change back, the first or a later one, and says nothing.
#[gpui_kit::test]
fn a_change_that_cannot_be_written_is_told_and_taken_back(cx: &mut TestAppContext) {
    let disk = Disk::new();
    fs::create_dir_all(disk.state.join("keys.lock")).unwrap();
    let _home = init_on_once(cx, WITH_PROBE, System::Linux);
    let app = disk.window(cx);

    change(Level::Global, given("probe-window", "f9"), cx);
    cx.run_until_parked();
    assert_eq!(app.notices_with(CANNOT_SAVE, cx), 1);
    assert_eq!(press(&app, "f8", cx), ["window"]);
    assert!(press(&app, "f9", cx).is_empty());

    dismiss_all(&app, cx);
    change(Level::Global, given("probe-window", "f9"), cx);
    cx.run_until_parked();
    assert_eq!(app.notices_with(CANNOT_SAVE, cx), 1, "the second change was taken back too");
    assert_eq!(press(&app, "f8", cx), ["window"]);
}

// Break (bug): opening and closing a window creates the file.
#[gpui_kit::test]
fn looking_writes_nothing(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = init_on_once(cx, WITH_PROBE, System::Linux);
    let app = disk.window(cx);
    activate(&app, cx);
    cx.update_window(app.window.into(), |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();
    assert!(!disk.keys_file().exists() && !disk.state.join("keys.lock").exists());
}

// Break (bug): the writes overtake each other, so an older key is in the file or in force at the end.
#[gpui_kit::test(iterations = 10)]
fn changes_are_written_in_their_order(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = init_on_once(cx, WITH_PROBE, System::Linux);
    let _app = disk.window(cx);
    let held = disk.hold_lock(Duration::from_millis(100));

    change(Level::Global, given("probe-window", "f9"), cx);
    change(Level::Global, given("probe-window", "f10"), cx);
    let undo = change(Level::Global, given("probe-window", "f11"), cx);
    change(Level::Global, undo, cx);
    cx.run_until_parked();
    held.join().unwrap();

    assert_eq!(disk.lines(), ["linux.probe-window = f10"]);
    assert_eq!(in_window(cx), ["f10"]);
}

// Break (bug): a failed write stops the queue, or the window keeps the key that was not written.
#[gpui_kit::test]
fn a_write_after_a_failed_one_is_made(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = init_on_once(cx, WITH_PROBE, System::Linux);
    let app = disk.window(cx);
    // Longer than one write waits, shorter than two.
    let held = disk.hold_lock(Duration::from_millis(2500));

    change(Level::Global, given("probe-window", "f9"), cx);
    change(Level::Global, given("probe-tree-row", "f10"), cx);
    cx.run_until_parked();
    held.join().unwrap();

    assert_eq!(app.notices_with(CANNOT_SAVE, cx), 1);
    assert_eq!(disk.lines(), ["linux.probe-tree-row = f10"]);
    assert_eq!(in_window(cx), ["f7", "f8"]);
    assert_eq!(bound(&[InTree.name()], cx)[0].1, "f10");
}

// Break (bug): after a refused file the undo knows only the defaults, so it removes a good line of the user's.
#[gpui_kit::test]
fn the_undo_of_the_first_change_after_a_refused_file_brings_its_good_lines_back(cx: &mut TestAppContext) {
    let disk = Disk::new();
    disk.write("linux.close-tab = f11\nlinux.next-tab = nonsense\n");
    let _home = init_on_once(cx, WITH_PROBE, System::Linux);
    let _app = disk.window(cx);

    let key = |text| Key::parse(text).expect("a key");
    let mut edits = given("probe-window", "ctrl-w");
    edits.push(Edit { row: "close-tab".to_string(), keys: Some(vec![key("ctrl-f4")]), moved: vec![key("ctrl-w")] });
    change(Level::Global, edits, cx);
    cx.run_until_parked();
    assert_eq!(disk.lines(), ["linux.close-tab = f11", "linux.probe-window = ctrl-w"]);

    let undo = cx.update(shortcut_undo);
    change(Level::Global, undo, cx);
    cx.run_until_parked();
    assert_eq!(disk.lines(), ["linux.close-tab = f11"]);
}
