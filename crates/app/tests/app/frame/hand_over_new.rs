//! The new window's side of a hand-over: it gives the record to the parts. The test part is `hand_over`'s.

use std::cell::Cell;
use std::fs::File;
use std::io::{ErrorKind, Read as _};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::parent_id;

use ::frame::test_support::Origin;
use contract::points::{FileOpener, WindowClose, WindowState};
use contract::{ATTACH_GIVE_UP, Component, Done, KeptState, Opening, Process, TAKE_LIMIT, WindowStatePart};
use gpui_kit::Task;
use workbench::record::{self, Entry, WindowRecord};

use super::hand_over::{
    ADOPT_TAKES, TSTATE, add_tab, adopt_placement, adopts, answer, handed, overs, own_record_name, part_holds, part_never_adopts,
    part_waits,
    part_saves, pass, reset_part, takes, there_at_adopt, watch, watch_files,
};
use super::layout_keep_labels::seed;
use super::*;

const ONE: &str = "side 240\npanel rkind 0 0 1 1\ntab -\nlabel 0 one\n";
/// `rkind` above a hidden `tkind` panel.
const HIDDEN: &str = "side 240\nsplit column 2\nshare 0.5\npanel rkind 0 0 1 1\ntab -\n\
                      share 0.5\npanel tkind 1 0 0 1\ntab -\nlabel 0 one\nlabel 1 two\n";
const COMPONENTS: &[Component] = &[RKIND, TKIND, TSTATE, TCLOSE];

thread_local! {
    static CLOSING: RefCell<PathBuf> = RefCell::default();
    static AT_CLOSE: Cell<Option<bool>> = Cell::default();
}

/// Notes at the window's close whether the file in `CLOSING` is still there.
const TCLOSE: Component = part("tclose", |start| {
    start.contribute::<WindowClose>(|_, _, _| AT_CLOSE.set(Some(CLOSING.with_borrow(|file| file.exists()))));
});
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
    /// What every launch read, whatever has become of the file since.
    read: WindowRecord,
    restart_file: PathBuf,
    /// The standard input of the next window this launches.
    input: RefCell<Option<File>>,
}

impl Launch {
    /// A state folder with a record of this process's window in `folder` and a restart file.
    fn new(head: Vec<Entry>) -> Self {
        let pid = std::process::id();
        Self::written_by((pid, record::process_start(pid).unwrap()), head)
    }

    /// The same with the record of the window `writer`.
    fn written_by((pid, start): (u32, u64), head: Vec<Entry>) -> Self {
        let state = tempfile::tempdir().unwrap();
        let (guard, folder) = dir();
        let read = WindowRecord { folder: Some(folder.clone()), head, layout: None };
        let windows = state.path().join("simple-ide/windows");
        let record = record::write(&windows, pid, start, &read).unwrap();
        let restart_file = state.path().join("restart-file");
        std::fs::write(&restart_file, "").unwrap();
        Self { state, _folder: guard, folder, record, read, restart_file, input: RefCell::default() }
    }

    /// A kept layout that the launched window's home knows, as the old window's own writes are.
    fn seed(&self, folder: &Path, text: &str) {
        seed(folder, text);
        accept(self.state.path(), folder);
    }

    fn open(&self, components: &'static [Component], height: f32, argument: Option<&Path>, cx: &mut TestAppContext) -> Fixture {
        let mut setup = no_updates().apply(cx);
        setup.restart_file = Some(self.restart_file.clone());
        setup.record = Some((self.record.clone(), self.read.clone()));
        setup.input = self.input.take();
        let state = self.state.path().as_os_str();
        let variables = [("XDG_STATE_HOME", state), ("HOME", state)];
        let window = size(px(1280.), px(height));
        let (all, none) = (Choices::all_on(), ProjectsSetup::none());
        open_launched_as(cx, setup, window, components, &all, &variables, "/bin/sh", none, argument)
    }
}

/// Where the window of this process puts the record it claims.
fn claimed_path(record: &Path) -> PathBuf {
    record.parent().unwrap().join(format!("claimed-{}", own_record_name())).join(record.file_name().unwrap())
}

fn hand_over_line(number: &str) -> Entry {
    Entry::Unknown { key: "hand-over".into(), value: number.into() }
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
    let claimed = claimed_path(&launch.record);
    reset_part(false, vec![launch.restart_file.clone(), launch.record.clone(), claimed]);
    take_restored();
    let before = cx.executor().now();

    let app = launch.open(COMPONENTS, 800., Some(&launch.folder), cx);

    assert_eq!(take_restored(), ["<adopt>", "one"]);
    assert_eq!(app.tabs(cx), ["one"]);
    assert_eq!(there_at_adopt(), [false, false, true], "the restart file is gone, the record claimed");
    assert!(!launch.record.exists(), "the record is claimed");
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
        state: |_, _| None,
        left: None,
        unowned: None,
        waits: None,
        kept_running: |_| "kept".into(),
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
        state: |_, _| None,
        left: None,
        unowned: None,
        waits: None,
        kept_running: |_| "kept".into(),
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
        assert!(!claimed_path(&launch.record).parent().unwrap().exists(), "{component}: claimed for nobody");
        assert!(!app.system_close(cx), "{component}");
        assert!(cx.update_window(app.window.into(), |_, _, _| ()).is_err(), "{component}: a close that waits");
    }
}

// Breaks (bug): two windows count on one host: the old one has taken its record back, by a running record with the
// same text, by a later hand-over's or by removing it, and the new one adopts what it read at its launch.
#[gpui_kit::test]
fn a_record_that_changed_since_the_launch_is_not_adopted(cx: &mut TestAppContext) {
    let running = vec![state_of("tstate", "one")];
    let later = vec![state_of("tstate", "one"), hand_over_line("2")];
    for (what, now) in [("the running record", Some(running)), ("a later hand-over's", Some(later)), ("none", None)] {
        let launch = Launch::new(vec![state_of("tstate", "one"), hand_over_line("1")]);
        match now {
            Some(head) => {
                let pid = std::process::id();
                let start = record::process_start(pid).unwrap();
                let now = WindowRecord { head, ..launch.read.clone() };
                record::write(launch.record.parent().unwrap(), pid, start, &now).unwrap();
            }
            None => std::fs::remove_file(&launch.record).unwrap(),
        }
        let bytes = std::fs::read(&launch.record).ok();
        reset_part(false, Vec::new());

        let app = launch.open(COMPONENTS, 800., Some(&launch.folder), cx);

        assert!(adopts().is_empty(), "{what}");
        assert_eq!(std::fs::read(&launch.record).ok(), bytes, "{what}");
        assert!(!claimed_path(&launch.record).parent().unwrap().exists(), "{what}: the file was moved");
        assert!(!app.system_close(cx), "{what}");
        assert!(cx.update_window(app.window.into(), |_, _, _| ()).is_err(), "{what}: a close that waits");
    }
}

// Breaks (bug): one record taken by two launches.
#[gpui_kit::test]
fn a_record_is_adopted_by_one_launch_only(cx: &mut TestAppContext) {
    let launch = Launch::new(vec![state_of("tstate", "one")]);
    reset_part(false, Vec::new());
    let _first = launch.open(COMPONENTS, 800., Some(&launch.folder), cx);
    std::fs::write(&launch.restart_file, "").unwrap();
    let _second = launch.open(COMPONENTS, 800., Some(&launch.folder), cx);
    assert_eq!(adopts().len(), 1);
}

// Breaks (bug): a state given although its record could not be claimed, so the old window keeps the shells too; or a
// window that then stays held.
#[gpui_kit::test]
fn a_record_that_cannot_be_claimed_is_not_adopted(cx: &mut TestAppContext) {
    let launch = Launch::new(vec![state_of("tstate", "one")]);
    std::fs::write(claimed_path(&launch.record).parent().unwrap(), "in the way").unwrap();
    reset_part(false, Vec::new());

    let app = launch.open(COMPONENTS, 800., Some(&launch.folder), cx);

    assert!(adopts().is_empty());
    assert!(launch.record.exists());
    assert!(!app.system_close(cx));
    assert!(cx.update_window(app.window.into(), |_, _, _| ()).is_err(), "a close that waits");
}

// Breaks (bug): an old window whose new one has claimed its record ends what that one runs, or says nobody knows it.
#[gpui_kit::test]
fn the_old_window_reads_a_claim_as_known(cx: &mut TestAppContext) {
    let window = handed(cx);
    part_saves("one", vec![std::process::id()]);
    let handing = window.begin(cx).expect("a hand-over starts");
    let done = cx.update(|cx| handing.done(cx));
    let done = watch(done, cx);
    let record = window.records().join(own_record_name());
    let claimed = claimed_path(&record);
    let restart_file = window.records().join("../restart-file");
    std::fs::write(&restart_file, "").unwrap();
    let mut setup = no_updates().apply(cx);
    setup.restart_file = Some(restart_file);
    setup.record = Some((record.clone(), record::read(&record).unwrap()));
    let state = window.records().ancestors().nth(2).unwrap().to_path_buf();
    let variables = [("XDG_STATE_HOME", state.as_os_str()), ("HOME", state.as_os_str())];
    let size = size(px(1280.), px(800.));
    let (all, none) = (Choices::all_on(), ProjectsSetup::none());
    watch_files(vec![record.clone(), claimed]);

    let _new = open_launched_as(cx, setup, size, COMPONENTS, &all, &variables, "/bin/sh", none, Some(&window.folder));

    assert_eq!(there_at_adopt(), [false, true], "claimed before the part has its state");
    pass(cx, Duration::from_secs(6));
    assert_eq!(answer(&done, cx), Some(Done::Stayed { knows: true }));
    assert_eq!(overs(), ["waits"]);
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
    assert!(!adopts()[0].writer_gone);
    let pid = std::process::id();
    assert_eq!(adopts()[0].writer, Process { pid, start: record::process_start(pid).unwrap() });
}

/// A writer that is gone: this process's pid under a start time it does not have.
fn gone_writer() -> (u32, u64) {
    let pid = std::process::id();
    (pid, record::process_start(pid).unwrap() + 1)
}

// Breaks (bug): a gone window's terminals left waiting for a take from nobody, or a close that ends them while they are
// taken, after the hold of the commit has run out.
#[gpui_kit::test]
fn a_gone_writers_record_is_taken_from_the_claim_on(cx: &mut TestAppContext) {
    for close in [false, true] {
        let launch = Launch::written_by(gone_writer(), vec![state_of("tstate", "one")]);
        seed(&launch.folder, ONE);
        reset_part(true, Vec::new());
        let app = launch.open(COMPONENTS, 800., Some(&launch.folder), cx);
        pass(cx, Duration::from_millis(2100));
        pass(cx, Duration::from_secs(15));
        let before = cx.executor().now();

        app.press_button("arrived-use", cx);

        let adopted = adopts();
        assert_eq!(adopted.len(), 1);
        assert!(adopted[0].writer_gone);
        let (pid, start) = gone_writer();
        assert_eq!(adopted[0].writer, Process { pid, start });
        let claim = adopted[0].until - TAKE_LIMIT;
        assert!(before <= claim && claim <= cx.executor().now(), "until is counted from the claim");
        assert_eq!(adopted[0].give_up, claim + ATTACH_GIVE_UP);
        if close {
            let is_open = |cx: &mut TestAppContext| cx.update_window(app.window.into(), |_, _, _| ()).is_ok();
            assert!(!app.system_close(cx));
            assert!(is_open(cx), "kept while the part takes");
            cx.executor().advance_clock(ADOPT_TAKES);
            cx.run_until_parked();
            assert!(!is_open(cx), "asked once the task has ended");
        }
    }
}

// Breaks (bug): one record taken by two launches when its writer is gone.
#[gpui_kit::test]
fn a_gone_writers_record_that_another_launch_claimed_is_not_adopted(cx: &mut TestAppContext) {
    let launch = Launch::written_by(gone_writer(), vec![state_of("tstate", "one")]);
    let other = KillOnDrop(std::process::Command::new("sleep").arg("30").spawn().unwrap());
    let start = record::process_start(other.0.id()).unwrap();
    record::claim(&launch.record, other.0.id(), start).unwrap().expect("claimed");
    reset_part(false, Vec::new());

    launch.open(COMPONENTS, 800., Some(&launch.folder), cx);

    assert!(adopts().is_empty());
    assert!(!claimed_path(&launch.record).exists());
}

struct KillOnDrop(std::process::Child);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

// Breaks (bug): a second owner of a host that a living window's record names.
#[gpui_kit::test]
fn a_gone_writers_record_whose_process_a_living_window_holds_is_not_adopted(cx: &mut TestAppContext) {
    let pid = std::process::id();
    let start = record::process_start(pid).unwrap();
    let launch = Launch::written_by(gone_writer(), vec![state_of("tstate", "one"), process_of("tstate", pid, start)]);
    let living = WindowRecord { head: vec![process_of("tstate", pid, start)], ..launch.read.clone() };
    record::write(launch.record.parent().unwrap(), pid, start, &living).unwrap();
    let bytes = std::fs::read(&launch.record).unwrap();
    reset_part(false, Vec::new());

    let app = launch.open(COMPONENTS, 800., Some(&launch.folder), cx);

    assert!(adopts().is_empty());
    assert_eq!(std::fs::read(&launch.record).ok(), Some(bytes));
    assert!(!claimed_path(&launch.record).parent().unwrap().exists(), "the file was moved");
    assert!(!app.system_close(cx));
    assert!(cx.update_window(app.window.into(), |_, _, _| ()).is_err(), "a close that waits");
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

/// A launch that adopted a record of two living processes and an ended one, with the claimed file's path.
fn adopted_two(cx: &mut TestAppContext) -> (Launch, Fixture, PathBuf, [u32; 2]) {
    let pids = [std::process::id(), parent_id()];
    let start = |pid| record::process_start(pid).unwrap();
    let launch = Launch::new(vec![
        state_of("tstate", "one"),
        process_of("tstate", pids[0], start(pids[0])),
        process_of("tstate", pids[1], start(pids[1])),
        process_of("tstate", pids[0], start(pids[0]) + 1),
    ]);
    launch.seed(&launch.folder, ONE);
    reset_part(false, Vec::new());
    let app = launch.open(COMPONENTS, 800., Some(&launch.folder), cx);
    let claimed = claimed_path(&launch.record);
    assert_eq!(adopts().len(), 1);
    (launch, app, claimed, pids)
}

fn holding(app: &Fixture, pids: &[u32], cx: &mut TestAppContext) {
    part_holds(Some("one"), pids.to_vec());
    app.frame(cx);
    cx.run_until_parked();
}

// Breaks (bug): a claimed file removed before the window's own record names its processes, so that a crash loses
// them; one kept for ever for a process that has ended.
#[gpui_kit::test]
fn a_claimed_file_goes_once_the_own_record_names_its_living_processes(cx: &mut TestAppContext) {
    let (_launch, app, claimed, pids) = adopted_two(cx);
    assert!(claimed.exists(), "no record of this window yet");

    holding(&app, &[], cx);
    assert!(claimed.exists(), "a record that names nothing");
    holding(&app, &pids[..1], cx);
    assert!(claimed.exists(), "one of the two is named");
    holding(&app, &pids, cx);
    assert!(!claimed.exists(), "both are named");
}

// Breaks (bug): a claimed file removed in the middle of a hand-over.
#[gpui_kit::test]
fn a_claimed_file_stays_while_a_hand_over_is_open(cx: &mut TestAppContext) {
    let (_launch, app, claimed, pids) = adopted_two(cx);
    part_saves("one", pids.to_vec());
    let restart = app.window_restart(cx);
    let task = cx.update(|cx| restart.begin(&Default::default(), cx));
    let handing = answer(&watch(task, cx), cx).expect("begin answers").expect("a hand-over starts");

    holding(&app, &pids, cx);
    assert!(claimed.exists(), "the hand-over has the record");

    cx.update(|cx| handing.failed(cx));
    app.frame(cx);
    cx.run_until_parked();
    assert!(!claimed.exists(), "written again after it");
}

fn close(app: &Fixture, claimed: &Path, cx: &mut TestAppContext) {
    CLOSING.set(claimed.to_path_buf());
    AT_CLOSE.set(None);
    cx.update_window(app.window.into(), |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();
    assert!(AT_CLOSE.get().is_some(), "the parts were asked to close");
}

// Breaks (bug): a claimed file that stays after every normal close, so that each start asks; an emptied claim folder.
#[gpui_kit::test]
fn a_close_removes_the_claimed_files_whose_processes_the_window_named(cx: &mut TestAppContext) {
    for case in ["named one after the other", "during a write", "gone while working"] {
        let (launch, app, claimed, pids) = adopted_two(cx);
        holding(&app, if case == "gone while working" { &pids } else { &pids[..1] }, cx);
        part_holds(Some("one"), pids[1..].to_vec());
        app.frame(cx);
        if case != "during a write" {
            cx.run_until_parked();
        }
        assert_eq!(claimed.exists(), case != "gone while working", "{case}: before the close");

        close(&app, &claimed, cx);

        assert!(!claimed.exists(), "{case}: the claimed file");
        assert!(!claimed.parent().unwrap().exists(), "{case}: the claim folder");
        assert!(!launch.record.parent().unwrap().join(own_record_name()).exists(), "{case}: the own record");
    }
}

// Breaks (bug): a close that removes a claimed file naming a process this window never had, whose only way back it
// is; one that removes it before the parts have ended their programs.
#[gpui_kit::test]
fn a_close_keeps_the_claimed_file_of_a_process_the_window_never_named(cx: &mut TestAppContext) {
    for named in [0, 1] {
        let (launch, app, claimed, pids) = adopted_two(cx);
        if named > 0 {
            holding(&app, &pids[..named], cx);
        }

        close(&app, &claimed, cx);

        assert_eq!(AT_CLOSE.get(), Some(true), "{named} named: there at the parts' close");
        assert!(claimed.exists(), "{named} named");
        // As a later launch finds it, once this process is gone.
        let windows = launch.record.parent().unwrap();
        let (pid, start) = gone_writer();
        std::fs::rename(claimed.parent().unwrap(), windows.join(format!("claimed-{pid}-{start}"))).unwrap();
        let listed = record::left(windows).unwrap();
        assert!(listed.iter().any(|left| left.files[0].ends_with(launch.record.file_name().unwrap())), "{named} named");
    }
}

fn left_now(app: &Fixture, component: &'static str, cx: &mut TestAppContext) -> Vec<Vec<u32>> {
    let task = cx.update(|cx| app.app.read(cx).left_now_pids(component, cx));
    let answer = watch(task, cx);
    cx.run_until_parked();
    answer.borrow_mut().take().expect("read").expect("the records folder reads")
}

// Breaks (bug): an act on a process that a tab of the window shows or waits for, or on another part's.
#[gpui_kit::test]
fn a_press_reads_again_what_no_tab_has(cx: &mut TestAppContext) {
    let mut pids = [std::process::id(), parent_id()];
    pids.sort();
    let head = |pid| process_of("tstate", pid, record::process_start(pid).unwrap());
    let launch = Launch::written_by(gone_writer(), vec![state_of("tstate", "one"), head(pids[0]), head(pids[1])]);
    launch.seed(&launch.folder, ONE);
    reset_part(false, Vec::new());
    let app = launch.open(COMPONENTS, 800., Some(&launch.folder), cx);

    assert_eq!(left_now(&app, "tstate", cx), [pids.to_vec()]);
    assert!(left_now(&app, "tkind", cx).is_empty(), "another part's question");
    part_waits(vec![pids[0]]);
    assert_eq!(left_now(&app, "tstate", cx), [vec![pids[1]]], "a tab waits");
    part_waits(Vec::new());
    holding(&app, &pids[1..], cx);
    assert_eq!(left_now(&app, "tstate", cx), [vec![pids[0]]], "a tab has it");
}
