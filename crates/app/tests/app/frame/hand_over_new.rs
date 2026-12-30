//! The new window's side of a hand-over: it gives the record to the parts. The test part is `hand_over`'s.

use std::fs::File;
use std::io::{ErrorKind, Read as _};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;

use ::frame::test_support::Origin;
use contract::points::{FileOpener, WindowState};
use contract::{ATTACH_GIVE_UP, Component, KeptState, Opening, Process, TAKE_LIMIT, WindowStatePart};
use gpui_kit::Task;
use workbench::record::{self, Entry, WindowRecord};

use super::hand_over::{
    ADOPT_TAKES, TSTATE, add_tab, adopt_placement, adopts, answer, part_never_adopts, part_saves, pass, reset_part,
    takes, there_at_adopt, watch,
};
use super::layout_keep_labels::seed;
use super::*;

const ONE: &str = "side 240\npanel rkind 0 0 1 1\ntab -\nlabel 0 one\n";
/// `rkind` above a hidden `tkind` panel.
const HIDDEN: &str = "side 240\nsplit column 2\nshare 0.5\npanel rkind 0 0 1 1\ntab -\n\
                      share 0.5\npanel tkind 1 0 0 1\ntab -\nlabel 0 one\nlabel 1 two\n";
const COMPONENTS: &[Component] = &[RKIND, TKIND, TSTATE];
/// The ordinary `Placement` of `tkind`, the one that has no room here.
const ORDINARY: Component = part("tordinary", |start| {
    start.contribute::<FileOpener>(FileOpener { kind: "tkind", open: placing_open });
});
const WITH_ORDINARY: &[Component] = &[RKIND, TKIND, TSTATE, ORDINARY];

struct Launch {
    state: tempfile::TempDir,
    _folder: tempfile::TempDir,
    folder: PathBuf,
    record: PathBuf,
    restart_file: PathBuf,
    /// The standard input of the next window this launches.
    input: RefCell<Option<File>>,
}

impl Launch {
    /// A state folder with a record of this process's window in `folder` and a restart file.
    fn new(head: Vec<Entry>) -> Self {
        let state = tempfile::tempdir().unwrap();
        let (guard, folder) = dir();
        let pid = std::process::id();
        let record = WindowRecord { folder: Some(folder.clone()), head, layout: None };
        let windows = state.path().join("simple-ide/windows");
        let start = record::process_start(pid).unwrap();
        let record = record::write(&windows, pid, start, &record).unwrap();
        let restart_file = state.path().join("restart-file");
        std::fs::write(&restart_file, "").unwrap();
        Self { state, _folder: guard, folder, record, restart_file, input: RefCell::default() }
    }

    /// A kept layout that the launched window's home knows, as the old window's own writes are.
    fn seed(&self, folder: &Path, text: &str) {
        seed(folder, text);
        accept(self.state.path(), folder);
    }

    fn open(&self, components: &'static [Component], height: f32, argument: Option<&Path>, cx: &mut TestAppContext) -> Fixture {
        let mut setup = no_updates().apply(cx);
        setup.restart_file = Some(self.restart_file.clone());
        setup.record = Some((self.record.clone(), record::read(&self.record).unwrap()));
        setup.input = self.input.take();
        let state = self.state.path().as_os_str();
        let variables = [("XDG_STATE_HOME", state), ("HOME", state)];
        let window = size(px(1280.), px(height));
        let (all, none) = (Choices::all_on(), ProjectsSetup::none());
        open_launched_as(cx, setup, window, components, &all, &variables, "/bin/sh", none, argument)
    }
}

fn state_of(component: &str, value: &str) -> Entry {
    Entry::State { component: component.into(), value: value.into() }
}

fn process_of(component: &str, pid: u32, start: u64) -> Entry {
    Entry::Process { component: component.into(), pid, start }
}

// Breaks (bug): a take before the commit; a kept tab brought back before the part has its state (a second, empty
// shell); a pid that is another process by now, or another part's, given as alive; a record left behind.
#[gpui_kit::test(iterations = 20)]
fn adopt_comes_once_after_the_commit_and_before_the_layout(cx: &mut TestAppContext) {
    let pid = std::process::id();
    let start = record::process_start(pid).unwrap();
    let launch = Launch::new(vec![
        state_of("tstate", "one two"),
        process_of("tstate", pid, start),
        process_of("tstate", pid, start + 1),
        process_of("absent", pid, start),
        state_of("absent", "three"),
    ]);
    launch.seed(&launch.folder, ONE);
    reset_part(false, vec![launch.restart_file.clone(), launch.record.clone()]);
    take_restored();
    let before = cx.executor().now();

    let app = launch.open(COMPONENTS, 800., Some(&launch.folder), cx);

    assert_eq!(take_restored(), ["<adopt>", "one"]);
    assert_eq!(app.tabs(cx), ["one"]);
    assert_eq!(there_at_adopt(), [false, true], "the restart file is gone, the record not yet");
    assert!(!launch.record.exists(), "the record is deleted after adopt");
    let adopted = adopts();
    assert_eq!(adopted.len(), 1);
    assert_eq!(adopted[0].text, "one two");
    assert_eq!(adopted[0].alive, [Process { pid, start }]);
    let commit = adopted[0].until - TAKE_LIMIT;
    assert!(before <= commit && commit <= cx.executor().now(), "until is counted from the commit");
    assert_eq!(adopted[0].give_up, commit + ATTACH_GIVE_UP);
}

// Breaks (bug): the part learns of its input only after its folder has opened, or takes it twice.
#[gpui_kit::test]
fn a_launch_that_read_a_record_has_the_input_to_take_once_as_the_folder_opens(cx: &mut TestAppContext) {
    let launch = Launch::new(vec![state_of("tstate", "one")]);
    reset_part(false, Vec::new());
    let came = launch.state.path().join("came");
    std::fs::write(&came, "what came").unwrap();
    launch.input.replace(Some(File::open(came).unwrap()));
    launch.open(COMPONENTS, 800., Some(&launch.folder), cx);
    assert_eq!(takes(), [(Some("what came".to_string()), false, false)]);
}

/// A part that keeps something and takes no standard input, as a window without the part that has a port does.
const TIDLE: Component = part("tidle", |start| {
    start.contribute::<WindowState>(WindowStatePart {
        component: "tidle",
        kind: "tkind",
        save: |_, _, _| Some(KeptState { text: "kept".into(), processes: Vec::new() }),
        takes: |_| true,
        adopt: |_, _, _, _, _| Task::ready(()),
        taken: |_, _| false,
        over: |_, _, _| {},
    });
});

/// A part whose launch cannot take what it saved.
const TDEAF: Component = part("tdeaf", |start| {
    start.contribute::<WindowState>(WindowStatePart {
        component: "tdeaf",
        kind: "tkind",
        save: |_, _, _| None,
        takes: |_| false,
        adopt: |_, _, _, _, _| panic!("a state that is not taken was given"),
        taken: |_, _| false,
        over: |_, _, _| {},
    })
});

// Breaks (bug): the record deleted although nobody has the state, so the old window says it will close by itself.
#[gpui_kit::test]
fn a_state_that_no_part_takes_stays_recorded(cx: &mut TestAppContext) {
    for (component, parts) in [("tdeaf", &[TKIND, TDEAF][..]), ("absent", &[TKIND][..])] {
        let launch = Launch::new(vec![state_of(component, "one")]);

        let app = launch.open(parts, 800., Some(&launch.folder), cx);
        cx.run_until_parked();

        assert!(!launch.restart_file.exists(), "{component}: the old window is told that this one is up");
        assert!(launch.record.exists(), "{component}");
        assert!(!app.system_close(cx), "{component}");
        assert!(cx.update_window(app.window.into(), |_, _, _| ()).is_err(), "{component}: a close that waits");
    }
}

/// A connected pair: the end a window gets as its standard input, and the other one, which reads nothing while any
/// copy of the first is open.
fn streams() -> (File, UnixStream) {
    let (given, other) = UnixStream::pair().unwrap();
    other.set_nonblocking(true).unwrap();
    (OwnedFd::from(given).into(), other)
}

fn ended(mut other: &UnixStream) -> bool {
    match other.read(&mut [0]) {
        Ok(read) => read == 0,
        Err(error) if error.kind() == ErrorKind::WouldBlock => false,
        Err(error) => panic!("{error}"),
    }
}

// Breaks (bug): what came is let go while no part wants it.
#[gpui_kit::test]
fn an_input_that_no_part_takes_is_held_until_the_window_ends(cx: &mut TestAppContext) {
    let launch = Launch::new(Vec::new());
    let (given, other) = streams();
    launch.input.replace(Some(given));
    let app = launch.open(&[TKIND, TIDLE], 800., Some(&launch.folder), cx);
    assert!(!ended(&other), "let go while the window is open");

    assert!(!app.system_close(cx));
    cx.run_until_parked();
    drop(app);
    // The released entities are dropped as an update ends.
    cx.update(|_| ());
    cx.run_until_parked();
    assert!(ended(&other), "held after the window");
}

// Breaks (bug): a window without the part that takes the input restarts and its new window gets nothing, so what only
// the input keeps is let go while the programs live on.
#[gpui_kit::test]
fn an_input_that_no_part_takes_goes_on_to_the_next_restart(cx: &mut TestAppContext) {
    let launch = Launch::new(Vec::new());
    let came = launch.state.path().join("came");
    std::fs::write(&came, "what came").unwrap();
    launch.input.replace(Some(File::open(came).unwrap()));
    let app = launch.open(&[TKIND, TIDLE], 800., Some(&launch.folder), cx);

    let restart = app.window_restart(cx);
    let task = cx.update(|cx| restart.begin(&Default::default(), cx));
    let mut handing = answer(&watch(task, cx), cx).expect("begin answers").expect("a hand-over starts");
    let input = handing.take_input().expect("the next window gets a standard input");
    let read = std::process::Command::new("cat").stdin(input).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&read.stdout), "what came");
}

// Breaks (bug): a launch that takes nothing over keeps the old window's port, which the old window serves itself.
#[gpui_kit::test]
fn an_input_without_a_record_is_let_go_at_once(cx: &mut TestAppContext) {
    let state = tempfile::tempdir().unwrap();
    let (_guard, folder) = dir();
    let (given, other) = streams();
    let mut setup = no_updates().apply(cx);
    setup.input = Some(given);
    let variables = [("XDG_STATE_HOME", state.path().as_os_str()), ("HOME", state.path().as_os_str())];
    let window = size(px(1280.), px(800.));
    let (all, none) = (Choices::all_on(), ProjectsSetup::none());
    let _app = open_launched_as(cx, setup, window, &[TKIND, TIDLE], &all, &variables, "/bin/sh", none, Some(&folder));
    assert!(ended(&other));
}

// Breaks (bug): a take although the old window was not told that this one is up (both would hold the shells), or a
// launch that draws no tabs then.
#[gpui_kit::test]
fn a_restart_file_that_cannot_be_removed_leaves_an_ordinary_launch(cx: &mut TestAppContext) {
    let launch = Launch::new(vec![state_of("tstate", "one")]);
    std::fs::remove_file(&launch.restart_file).unwrap();
    std::fs::create_dir(&launch.restart_file).unwrap();
    launch.seed(&launch.folder, ONE);
    reset_part(false, Vec::new());
    take_restored();

    let app = launch.open(COMPONENTS, 800., Some(&launch.folder), cx);

    assert_eq!(take_restored(), ["one"]);
    assert_eq!(app.tabs(cx), ["one"]);
    assert!(adopts().is_empty());
    assert!(launch.record.exists());
}

// Breaks (bug): a window that says it is up while it still prepares, and then takes the old window's shells too late; one
// that never says it because the record's folder does not open.
#[gpui_kit::test]
fn the_restart_file_goes_once_the_parts_can_have_their_state_or_after_a_bound(cx: &mut TestAppContext) {
    let launch = Launch::new(vec![state_of("tstate", "one")]);
    reset_part(false, Vec::new());
    let app = launch.open(COMPONENTS, 800., None, cx);
    assert!(launch.restart_file.exists(), "nothing could take the state yet");

    pass(cx, Duration::from_millis(1900));
    assert!(launch.restart_file.exists());
    pass(cx, Duration::from_millis(200));
    assert!(!launch.restart_file.exists());
    assert!(adopts().is_empty() && launch.record.exists());
    drop(app);
}

// Breaks (bug): the state of one folder's window given to the parts of the folder the user chooses next.
#[gpui_kit::test]
fn a_folder_that_does_not_open_adopts_nothing_later_either(cx: &mut TestAppContext) {
    let launch = Launch::new(vec![state_of("tstate", "one")]);
    reset_part(false, Vec::new());
    let app = launch.open(COMPONENTS, 800., Some(&launch.folder.join("gone")), cx);

    let (_other_guard, other) = dir();
    cx.update(|cx| app.app.update(cx, |app, cx| app.open_requested(other.clone(), cx)));
    cx.run_until_parked();

    assert_eq!(app.folder(cx), Some(other));
    assert!(adopts().is_empty());
    assert!(launch.record.exists());
}

// Breaks (bug): the state of one window given to the parts of a folder the user chose before the command line's folder
// was checked, and a window that then stays held for a take that will not come.
#[gpui_kit::test]
fn a_folder_that_opens_first_gets_nothing_of_the_record(cx: &mut TestAppContext) {
    let launch = Launch::new(vec![state_of("tstate", "one")]);
    let (_other_guard, other) = dir();
    reset_part(false, Vec::new());
    // Without an argument no check ends: the record's folder is still not open when the other one is.
    let app = launch.open(COMPONENTS, 800., None, cx);

    cx.update(|cx| app.app.update(cx, |app, cx| app.open_checked(other.clone(), Origin::ByUser, cx)));
    cx.run_until_parked();

    assert_eq!(app.folder(cx), Some(other));
    assert!(adopts().is_empty());
    assert!(launch.record.exists(), "the old window is not told that its state was taken");
    assert!(!app.system_close(cx));
    assert!(cx.update_window(app.window.into(), |_, _, _| ()).is_err(), "a close that waits for nothing");
}

// Breaks (bug): a close that finds nothing running yet, or another folder, ending the shells that were just taken.
#[gpui_kit::test]
fn a_close_and_another_folder_wait_for_the_adopt_tasks(cx: &mut TestAppContext) {
    for close in [false, true] {
        let launch = Launch::new(vec![state_of("tstate", "one")]);
        let (_other_guard, other) = dir();
        launch.seed(&launch.folder, ONE);
        reset_part(true, Vec::new());
        let app = launch.open(COMPONENTS, 800., Some(&launch.folder), cx);
        let is_open = |cx: &mut TestAppContext| cx.update_window(app.window.into(), |_, _, _| ()).is_ok();

        if close {
            assert!(!app.system_close(cx));
            assert!(is_open(cx), "kept while the part takes");
        } else {
            cx.update(|cx| app.app.update(cx, |app, cx| app.open_requested(other.clone(), cx)));
            cx.run_until_parked();
            assert_eq!(app.folder(cx).as_deref(), Some(launch.folder.as_path()), "kept while the part takes");
        }
        cx.executor().advance_clock(ADOPT_TAKES);
        cx.run_until_parked();

        if close {
            assert!(!is_open(cx), "asked once the task has ended");
        } else {
            assert_eq!(app.folder(cx), Some(other));
        }
    }
}

// Breaks (bug): a restart begun while the parts still take and the end of either one lets the close through during the
// other, which ends shells that are changing hands.
#[gpui_kit::test]
fn a_close_waits_for_both_the_adopt_tasks_and_a_restart_begun_meanwhile(cx: &mut TestAppContext) {
    for adopt_ends_first in [true, false] {
        let launch = Launch::new(vec![state_of("tstate", "one")]);
        reset_part(true, Vec::new());
        let app = launch.open(COMPONENTS, 800., Some(&launch.folder), cx);
        let is_open = |cx: &mut TestAppContext| cx.update_window(app.window.into(), |_, _, _| ()).is_ok();
        part_saves("two", Vec::new());
        assert!(!app.system_close(cx));
        assert!(is_open(cx), "precondition: the part still takes");
        let restart = app.window_restart(cx);
        let task = cx.update(|cx| restart.begin(&Default::default(), cx));
        let handing = answer(&watch(task, cx), cx).expect("begin answers").expect("a hand-over starts");

        if adopt_ends_first {
            pass(cx, ADOPT_TAKES);
            assert!(is_open(cx), "closed while the shells change hands");
            cx.update(|cx| handing.failed(cx));
            cx.run_until_parked();
        } else {
            cx.update(|cx| handing.failed(cx));
            cx.run_until_parked();
            assert!(is_open(cx), "closed while the part takes");
            pass(cx, ADOPT_TAKES);
        }
        assert!(!is_open(cx), "the close asked before the restart is lost");
    }
}

// Breaks (bug): a window that can never be closed because a part's task hangs, or one that gives up early.
#[gpui_kit::test]
fn a_task_that_never_ends_holds_a_close_only_until_give_up(cx: &mut TestAppContext) {
    let launch = Launch::new(vec![state_of("tstate", "one")]);
    reset_part(false, Vec::new());
    part_never_adopts();
    let app = launch.open(COMPONENTS, 800., Some(&launch.folder), cx);
    let is_open = |cx: &mut TestAppContext| cx.update_window(app.window.into(), |_, _, _| ()).is_ok();
    assert!(!app.system_close(cx));

    let left = adopts()[0].give_up - cx.executor().now();
    cx.executor().advance_clock(left - Duration::from_millis(100));
    cx.run_until_parked();
    assert!(is_open(cx), "just before the give-up");
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    assert!(!is_open(cx), "the kept close goes on");
}

// Breaks (bug): a session left without a tab, because its panel is hidden and there is no room to show it, or because
// the folder it was adopted in is not the open one any more.
#[gpui_kit::test]
fn the_adopt_placement_has_room_for_every_tab(cx: &mut TestAppContext) {
    let launch = Launch::new(vec![state_of("tstate", "one")]);
    let (_other_guard, other) = dir();
    launch.seed(&launch.folder, HIDDEN);
    launch.seed(&other, HIDDEN);
    reset_part(true, Vec::new());

    let app = launch.open(WITH_ORDINARY, 200., Some(&launch.folder), cx);
    // `Fixture::tabs` names one panel's tabs only.
    let tabs = |cx: &mut TestAppContext| app.panels(cx).into_iter().flat_map(|panel| panel.tabs).collect::<Vec<_>>();
    assert_eq!(tabs(cx).len(), 2);
    cx.executor().advance_clock(ADOPT_TAKES);
    cx.run_until_parked();
    assert!(tabs(cx).contains(&"during".to_string()), "during the task: {:?}", tabs(cx));

    let open_other = |cx: &mut TestAppContext| {
        cx.update(|cx| app.app.update(cx, |app, cx| app.open_requested(other.clone(), cx)));
        cx.run_until_parked();
        app.frame(cx);
    };
    let add = |name: &str, cx: &mut TestAppContext| {
        let (placement, ports) = (adopt_placement(), app.ports(cx));
        cx.update(|cx| add_tab(&placement, name, ports, cx));
        cx.run_until_parked();
    };
    // Each folder is left with its `tkind` panel hidden.
    open_other(cx);
    assert_eq!(app.folder(cx).as_deref(), Some(other.as_path()));
    let before = added().len();
    app.open_file("/proj/refused", Opening::Keep, cx);
    assert_eq!(added()[before..], [Err(contract::NoRoom)], "precondition: no room to show the hidden panel");
    add("after another folder", cx);
    assert!(tabs(cx).contains(&"after another folder".to_string()), "{:?}", tabs(cx));
    assert_eq!(tabs(cx).len(), 3);
}

// Breaks (bug): a question about the folder's settings that outlasts the take's time, after which the part is never
// given its state and no tab offers to take it.
#[gpui_kit::test]
fn a_part_gets_its_state_after_an_answer_that_came_past_the_takes_time(cx: &mut TestAppContext) {
    let launch = Launch::new(vec![state_of("tstate", "one")]);
    seed(&launch.folder, ONE);
    reset_part(false, Vec::new());
    let app = launch.open(COMPONENTS, 800., Some(&launch.folder), cx);
    assert!(app.arrived_lines(cx).is_some(), "precondition: the window asks");
    pass(cx, Duration::from_millis(2100));
    assert!(!launch.restart_file.exists(), "the old window is told that this one is up");
    pass(cx, TAKE_LIMIT);
    assert!(adopts().is_empty());

    app.press_button("arrived-use", cx);
    app.settle_layout(cx);

    assert_eq!(adopts().len(), 1);
    assert!(adopts()[0].until <= cx.executor().now(), "the part waits for the user to take");
}

// Breaks (bug): a restarted window that cannot be closed or moved while it asks about arrived settings, because it
// holds the request for a take that has not begun.
#[gpui_kit::test]
fn a_request_made_while_a_restarted_window_asks_about_settings_is_not_held(cx: &mut TestAppContext) {
    for way in ["the question's x", "the system's close", "another folder"] {
        let launch = Launch::new(vec![state_of("tstate", "one")]);
        let (_other_guard, other) = dir();
        seed(&launch.folder, ONE);
        reset_part(false, Vec::new());
        let app = launch.open(COMPONENTS, 800., Some(&launch.folder), cx);
        assert!(app.arrived_lines(cx).is_some(), "precondition: the window asks");
        pass(cx, Duration::from_millis(2100));
        assert!(!launch.restart_file.exists(), "precondition: committed");

        match way {
            "the question's x" => {
                cx.update_window(app.window.into(), |_, window, cx| window.click("arrived-close", cx)).unwrap();
            }
            "the system's close" => assert!(!app.system_close(cx)),
            _ => cx.update(|cx| app.app.update(cx, |app, cx| app.open_requested(other.clone(), cx))),
        }

        if way == "another folder" {
            app.wait_until(way, cx, |app, cx| app.folder(cx).as_ref() == Some(&other));
        } else {
            app.wait_closed(cx);
        }
        assert!(adopts().is_empty());
    }
}
