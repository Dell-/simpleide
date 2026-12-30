//! The hand-over behind `WindowRestart::begin`, with a test part at the `WindowState` point.

use contract::points::{FolderOpened, WindowState};
use contract::{
    Contributions,
    AddMode, Adopted, Component, Done, Handing, KeptState, Keeps, Over, Placement, Ports, RestartInput, TakenLate,
    WindowParts, WindowStatePart,
};
use gpui_kit::{App, Task};
use workbench::record::{self, Entry, WindowRecord};

use super::layout_keep_labels::kept_file;
use super::look_kind::look;
use super::*;

#[derive(Default)]
struct PartState {
    answer: Option<KeptState>,
    /// What `state` answers.
    holds: Option<KeptState>,
    taken: bool,
    saves: u32,
    overs: Vec<&'static str>,
    late: Option<Rc<TakenLate>>,
    adopts: Vec<Adopted>,
    placement: Option<Placement>,
    /// `adopt`'s task adds a tab after `ADOPT_TAKES`.
    adds_tab: bool,
    never_adopted: bool,
    /// Files the test asks about, and which of them were there when `adopt` was called.
    watched: Vec<PathBuf>,
    there_at_adopt: Vec<bool>,
    /// What `save` offers as the new program's standard input: this file, or a failure with this reason.
    gives: Option<Result<PathBuf, &'static str>>,
    makes: u32,
    /// What came at each opening of a folder.
    takes: Vec<Take>,
    waits: Vec<u32>,
}

/// The bytes the first take read, whether a second take got something, and whether a restart would still get a standard
/// input once a take that offers nothing has had it.
pub(super) type Take = (Option<String>, bool, bool);

pub(super) const ADOPT_TAKES: Duration = Duration::from_millis(300);

thread_local! {
    static PART: RefCell<PartState> = RefCell::default();
}

fn offer_input(parts: &WindowParts, gives: Result<PathBuf, &'static str>) {
    parts.get::<RestartInput>().offer(move || {
        PART.with_borrow_mut(|part| part.makes += 1);
        match &gives {
            Ok(file) => std::fs::File::open(file).map(|file| Some(file.into())),
            Err(reason) => Err(std::io::Error::other(*reason)),
        }
    });
}

fn opened(_: &Path, parts: &WindowParts, _: &Ports, _: &mut App) {
    let input = parts.get::<RestartInput>();
    let first = input.take().map(|file| std::io::read_to_string(file).unwrap());
    let again = input.take().is_some();
    // Asked only then: an offer of an earlier save would be counted.
    let made = first.is_some() && input.make().unwrap().is_some();
    PART.with_borrow_mut(|part| part.takes.push((first, again, made)));
}

fn save(_: &[Keeps], parts: &WindowParts, _: &App) -> Option<KeptState> {
    if let Some(gives) = PART.with_borrow(|part| part.gives.clone()) {
        offer_input(parts, gives);
    }
    PART.with_borrow_mut(|part| {
        part.saves += 1;
        part.answer.clone()
    })
}

fn adopt(adopted: Adopted, _: &WindowParts, ports: &Ports, placement: Placement, cx: &mut App) -> Task<()> {
    note_restored("<adopt>");
    let (adds_tab, never_adopted) = PART.with_borrow_mut(|part| {
        part.there_at_adopt = part.watched.iter().map(|file| file.exists()).collect();
        part.adopts.push(adopted);
        part.placement = Some(placement.clone());
        (part.adds_tab, part.never_adopted)
    });
    if never_adopted {
        return cx.spawn(async |_| std::future::pending().await);
    }
    if !adds_tab {
        return Task::ready(());
    }
    let ports = ports.clone();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(ADOPT_TAKES).await;
        cx.update(|cx| add_tab(&placement, "during", ports, cx));
    })
}

/// A tab through the `Placement` a part was given, by a caller that asks no focus.
pub(super) fn add_tab(placement: &Placement, name: &str, ports: Ports, cx: &mut App) {
    let item = plain_item(name, ports, cx);
    let mode = AddMode { pinned: false, preview: false, focus: false };
    assert!(placement.add(item, mode, cx).is_ok(), "no room for the tab {name}");
}

/// The test part as at a new launch; `adds_tab`: its `adopt` adds a tab, `watched`: see `there_at_adopt`.
pub(super) fn reset_part(adds_tab: bool, watched: Vec<PathBuf>) {
    PART.set(PartState { adds_tab, watched, ..PartState::default() });
}

/// From now on `adopt`'s task never ends.
pub(super) fn part_never_adopts() {
    PART.with_borrow_mut(|part| part.never_adopted = true);
}

pub(super) fn adopts() -> Vec<Adopted> {
    PART.with_borrow(|part| part.adopts.clone())
}

pub(super) fn there_at_adopt() -> Vec<bool> {
    PART.with_borrow(|part| part.there_at_adopt.clone())
}

pub(super) fn adopt_placement() -> Placement {
    PART.with_borrow(|part| part.placement.clone()).expect("adopt was called")
}

fn taken(_: &WindowParts, _: &App) -> bool {
    PART.with_borrow(|part| part.taken)
}

fn over(_: &WindowParts, why: Over, _: &mut App) {
    PART.with_borrow_mut(|part| match why {
        Over::Ended => part.overs.push("ended"),
        Over::Waits(late) => {
            part.overs.push("waits");
            part.late = Some(Rc::new(late));
        }
    });
}

/// From now on `adopt` notes which of these files are there, see `there_at_adopt`.
pub(super) fn watch_files(watched: Vec<PathBuf>) {
    PART.with_borrow_mut(|part| part.watched = watched);
}

/// The test part tells that its state was taken after all.
pub(super) fn tell_late(cx: &mut TestAppContext) {
    let late = PART.with_borrow(|part| part.late.clone()).expect("the part was told to wait");
    cx.update(|cx| late.tell(cx));
    cx.run_until_parked();
}

/// The pids a tab of the test part waits for from now on.
pub(super) fn part_waits(pids: Vec<u32>) {
    PART.with_borrow_mut(|part| part.waits = pids);
}

/// What the test part says the window holds from now on; none when `text` is none.
pub(super) fn part_holds(text: Option<&str>, pids: Vec<u32>) {
    PART.with_borrow_mut(|part| part.holds = text.map(|text| KeptState { text: text.into(), processes: pids }));
}

pub(crate) const TSTATE: Component = part("tstate", |start| {
    let takes = |_: &Contributions| true;
    start.contribute::<WindowState>(WindowStatePart {
        component: "tstate",
        kind: "tkind",
        save,
        takes,
        adopt,
        taken,
        over,
        state: |_, _| PART.with_borrow(|part| part.holds.clone()),
        left: None,
        unowned: None,
        waits: Some(|_, _| PART.with_borrow(|part| part.waits.clone())),
        kept_running: |_| "kept".into(),
    });
    start.contribute::<FolderOpened>(Rc::new(opened));
});
const COMPONENTS: &[Component] = &[TKIND, TSTATE];

/// What the test part answers from now on: `text` with the processes `pids`.
pub(crate) fn part_saves(text: &str, pids: Vec<u32>) {
    PART.with_borrow_mut(|part| part.answer = Some(KeptState { text: text.into(), processes: pids }));
}

pub(crate) fn part_gives(input: Result<PathBuf, &'static str>) {
    PART.with_borrow_mut(|part| part.gives = Some(input));
}

pub(super) fn takes() -> Vec<Take> {
    PART.with_borrow(|part| part.takes.clone())
}

fn makes() -> u32 {
    PART.with_borrow(|part| part.makes)
}

pub(crate) fn part_is_taken() {
    PART.with_borrow_mut(|part| part.taken = true);
}

pub(crate) fn part_is_not_taken() {
    PART.with_borrow_mut(|part| part.taken = false);
}

pub(crate) fn overs() -> Vec<&'static str> {
    PART.with_borrow(|part| part.overs.clone())
}

pub(super) fn saves() -> u32 {
    PART.with_borrow(|part| part.saves)
}

pub(super) struct Handed {
    state: tempfile::TempDir,
    _folder: tempfile::TempDir,
    pub(super) folder: PathBuf,
    pub(super) app: Fixture,
}

impl Handed {
    pub(super) fn records(&self) -> PathBuf {
        self.state.path().join("simple-ide/windows")
    }

    /// The names in the records folder; none when it was never made.
    fn record_files(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(self.records()) else { return Vec::new() };
        entries.map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect()
    }

    fn is_open(&self, cx: &mut TestAppContext) -> bool {
        cx.update_window(self.app.window.into(), |_, _, _| ()).is_ok()
    }

    /// The user's two ways out: another folder chosen, the window's close. Each runs as far as it can at once.
    pub(super) fn choose_other(&self, other: &Path, cx: &mut TestAppContext) {
        cx.update(|cx| self.app.app.update(cx, |app, cx| app.open_requested(other.to_path_buf(), cx)));
        cx.run_until_parked();
    }

    fn close(&self, cx: &mut TestAppContext) {
        assert!(!self.app.system_close(cx), "the hook never lets the window close at once");
    }

    fn folder_is(&self, folder: &Path, cx: &mut TestAppContext) {
        assert_eq!(self.app.folder(cx).as_deref(), Some(folder));
    }

    /// The folder's kept layout; none before the first write.
    fn layout(&self) -> Option<String> {
        std::fs::read_to_string(kept_file(&self.folder)).ok()
    }

    pub(super) fn begin(&self, cx: &mut TestAppContext) -> Result<Handing, String> {
        let restart = self.app.window_restart(cx);
        let task = cx.update(|cx| restart.begin(&Default::default(), cx));
        answer(&watch(task, cx), cx).expect("begin answers")
    }
}

pub(super) fn handed(cx: &mut TestAppContext) -> Handed {
    let state = tempfile::tempdir().unwrap();
    let (guard, folder) = dir();
    let variables = [("XDG_STATE_HOME", state.path().as_os_str()), ("HOME", state.path().as_os_str())];
    let window = size(px(1280.), px(800.));
    let none = ProjectsSetup::none();
    let app = open_launched(cx, window, COMPONENTS, &Choices::all_on(), &variables, "/bin/sh", none, Some(&folder));
    Handed { state, _folder: guard, folder, app }
}

pub(super) type Slot<T> = Rc<RefCell<Option<T>>>;

pub(super) fn watch<T: 'static>(task: Task<T>, cx: &mut TestAppContext) -> Slot<T> {
    let slot = Slot::default();
    let put = slot.clone();
    cx.update(|cx| cx.spawn(async move |_| *put.borrow_mut() = Some(task.await)).detach());
    slot
}

/// What the task has answered once nothing is left to run at this instant of the test clock.
pub(super) fn answer<T>(slot: &Slot<T>, cx: &mut TestAppContext) -> Option<T> {
    cx.run_until_parked();
    slot.borrow_mut().take()
}

pub(super) fn pass(cx: &mut TestAppContext, time: Duration) {
    cx.executor().advance_clock(time);
    cx.run_until_parked();
}

pub(super) fn own_record_name() -> String {
    let pid = std::process::id();
    format!("{pid}-{}", record::process_start(pid).unwrap())
}

// Breaks (bug): a part never asked, a record without what it saved or without a process's start time (a take with
// no check), a layout written into it, or a name the launch cannot read back.
#[cfg(unix)]
#[gpui_kit::test]
fn begin_records_what_the_parts_save(cx: &mut TestAppContext) {
    let pid = std::process::id();
    let start = record::process_start(pid).unwrap();
    let window = handed(cx);
    part_saves("one two", vec![pid]);
    let handing = window.begin(cx).expect("a hand-over starts");
    assert_eq!(handing.record(), Some(own_record_name().as_str()));
    assert_eq!(handing.folder(), Some(window.folder.as_path()));
    let written = record::read(&window.records().join(own_record_name())).expect("the record reads");
    let head = vec![
        Entry::State { component: "tstate".into(), value: b"one two".to_vec() },
        Entry::Process { component: "tstate".into(), pid, start },
        Entry::Unknown { key: "hand-over".into(), value: b"1".to_vec() },
    ];
    assert_eq!(written, WindowRecord { folder: Some(window.folder.clone()), head, layout: None });
    assert_eq!(overs(), [""; 0], "the hand-over goes on");
    cx.update(|cx| handing.failed(cx));
    cx.run_until_parked();
    let _later = window.begin(cx).expect("a second hand-over");
    let written = record::read(&window.records().join(own_record_name())).unwrap();
    let second = Entry::Unknown { key: "hand-over".into(), value: b"2".to_vec() };
    assert_eq!(written.head.last(), Some(&second), "two hand-overs with one text are told apart");
}

// Breaks (bug): a restart with nothing to keep that needs a record (blocked where none can be written), or one that
// waits for a part that saved nothing.
#[gpui_kit::test]
fn with_nothing_saved_there_is_no_record_and_done_closes_at_once(cx: &mut TestAppContext) {
    let window = handed(cx);
    let handing = window.begin(cx).expect("a hand-over starts");
    assert_eq!((saves(), handing.record()), (1, None));
    let done = cx.update(|cx| handing.done(cx));
    assert_eq!(answer(&watch(done, cx), cx), Some(Done::Closed));
    assert!(!window.is_open(cx));
    assert_eq!(window.record_files(), [""; 0]);
    assert_eq!(overs(), [""; 0], "nothing to take back");
}

// Breaks (bug): a restart that goes on without its record, a reason that is not the system's, a part that stays
// handed over, or a window that cannot restart again after a full disk.
#[cfg(unix)]
#[gpui_kit::test]
fn a_record_that_cannot_be_written_fails_begin_and_a_later_one_works(cx: &mut TestAppContext) {
    let window = handed(cx);
    part_saves("one", Vec::new());
    std::fs::create_dir_all(window.records().parent().unwrap()).unwrap();
    std::fs::write(window.records(), "in the way").unwrap();
    let reason = window.begin(cx).err().expect("begin fails");
    assert!(reason.contains("os error"), "{reason}");
    assert_eq!(overs(), ["ended"]);
    std::fs::remove_file(window.records()).unwrap();
    assert!(window.begin(cx).expect("a second begin").record().is_some());
    cx.run_until_parked();
    std::fs::remove_dir_all(window.records()).unwrap();
    std::fs::write(window.records(), "in the way").unwrap();
    assert!(window.begin(cx).is_err());
    window.close(cx);
    assert!(!window.is_open(cx), "a close after a failed begin");
}

// Breaks (bug): the offered input never reaches the hand-over, or is asked for by a restart that records nothing,
// whose new window would then not know what it was given.
#[cfg(unix)]
#[gpui_kit::test]
fn the_offered_input_is_made_only_for_a_hand_over_with_a_record(cx: &mut TestAppContext) {
    let window = handed(cx);
    let (_guard, folder) = dir();
    let file = folder.join("input");
    std::fs::write(&file, "bytes").unwrap();
    part_gives(Ok(file));
    let mut without = window.begin(cx).expect("a hand-over starts");
    let input = without.take_input().is_some();
    assert_eq!((makes(), without.record(), input), (0, None, false));
    drop(without);
    cx.run_until_parked();
    part_saves("one", Vec::new());
    let mut with = window.begin(cx).expect("a second hand-over");
    assert_eq!((makes(), with.take_input().is_some(), with.take_input().is_some()), (1, true, false));
}

// Breaks (bug): a restart that goes on without the input, so what only the input could keep is let go.
#[cfg(unix)]
#[gpui_kit::test]
fn an_input_that_cannot_be_made_fails_begin_and_leaves_no_record(cx: &mut TestAppContext) {
    let window = handed(cx);
    part_saves("one", Vec::new());
    part_gives(Err("the input is refused"));
    let reason = window.begin(cx).err().expect("begin fails");
    assert_eq!(reason, "the input is refused");
    cx.run_until_parked();
    assert_eq!(window.record_files(), [""; 0]);
    assert_eq!(overs(), ["ended"]);
}

// Breaks (bug): an ordinary launch in which a part reads a stranger's standard input.
#[gpui_kit::test]
fn a_launch_without_a_record_has_no_input_to_take(cx: &mut TestAppContext) {
    let _window = handed(cx);
    cx.run_until_parked();
    assert_eq!(takes(), [(None, false, false)]);
}

#[cfg(unix)]
#[gpui_kit::test]
fn a_process_without_a_start_time_fails_begin_and_leaves_no_file(cx: &mut TestAppContext) {
    let window = handed(cx);
    part_saves("one", vec![u32::MAX]);
    let reason = window.begin(cx).err().expect("begin fails");
    let no_such_process = record::process_start(u32::MAX).unwrap_err().to_string();
    assert!(reason.contains(&no_such_process), "{reason}");
    assert_eq!(window.record_files(), [""; 0]);
    assert_eq!(overs(), ["ended"]);
}

// Breaks (bug): a begin that nobody waits for any more leaves its record behind, its parts handed over, or the
// user's request kept for good.
#[cfg(unix)]
#[gpui_kit::test]
fn a_dropped_begin_leaves_no_record_and_tells_the_part(cx: &mut TestAppContext) {
    let window = handed(cx);
    part_saves("one", Vec::new());
    let restart = window.app.window_restart(cx);
    let task = cx.update(|cx| restart.begin(&Default::default(), cx));
    while saves() == 0 {
        assert!(cx.executor().tick(), "begin never asked the part");
    }
    let (_other_guard, other) = dir();
    cx.update(|cx| window.app.app.update(cx, |app, cx| app.open_requested(other.clone(), cx)));
    window.folder_is(&window.folder, cx);
    drop(task);
    cx.run_until_parked();
    assert_eq!(window.record_files(), [""; 0]);
    assert_eq!(overs(), ["ended"]);
    window.folder_is(&other, cx);
    assert!(window.begin(cx).expect("a second begin").record().is_some());
    cx.run_until_parked();
    window.close(cx);
    assert!(!window.is_open(cx), "a close after a dropped hand-over");
}

// Breaks (bug): the old window closing before the new one has its state (its shells end), or a record left behind.
#[cfg(unix)]
#[gpui_kit::test]
fn done_waits_until_the_part_is_taken_then_closes(cx: &mut TestAppContext) {
    let window = handed(cx);
    part_saves("one", Vec::new());
    let handing = window.begin(cx).expect("a hand-over starts");
    let done = cx.update(|cx| handing.done(cx));
    let done = watch(done, cx);
    pass(cx, Duration::from_millis(200));
    assert_eq!(answer(&done, cx), None, "not taken yet");
    assert!(window.is_open(cx));
    part_is_taken();
    pass(cx, Duration::from_millis(50));
    assert_eq!(answer(&done, cx), Some(Done::Closed));
    assert!(!window.is_open(cx));
    assert_eq!(window.record_files(), [""; 0]);
    assert_eq!(overs(), [""; 0]);
}

// Breaks (bug): a wait without an end, or a window that closes although nothing took its shells.
#[cfg(unix)]
#[gpui_kit::test]
fn a_part_never_taken_leaves_the_window_after_five_seconds(cx: &mut TestAppContext) {
    let window = handed(cx);
    part_saves("one", Vec::new());
    let handing = window.begin(cx).expect("a hand-over starts");
    let done = cx.update(|cx| handing.done(cx));
    let done = watch(done, cx);
    for _ in 0..98 {
        pass(cx, Duration::from_millis(50));
    }
    assert_eq!(answer(&done, cx), None, "4.9 s");
    for _ in 0..3 {
        pass(cx, Duration::from_millis(50));
    }
    assert_eq!(answer(&done, cx), Some(Done::Stayed { knows: false }));
    assert!(window.is_open(cx));
    assert_eq!(window.record_files(), [""; 0]);
    assert_eq!(overs(), ["ended"]);
}

// Breaks (bug): a failed restart leaves its record, never tells the part, or blocks the next restart.
#[cfg(unix)]
#[gpui_kit::test]
fn a_failed_and_a_dropped_handing_remove_the_record_and_tell_the_part(cx: &mut TestAppContext) {
    let window = handed(cx);
    part_saves("one", Vec::new());
    let failed = window.begin(cx).expect("a hand-over starts");
    assert_eq!(window.record_files().len(), 1);
    cx.update(|cx| failed.failed(cx));
    cx.run_until_parked();
    assert_eq!(window.record_files(), [""; 0]);
    assert_eq!(overs(), ["ended"]);
    let dropped = window.begin(cx).expect("a second begin");
    assert_eq!(window.record_files().len(), 1);
    drop(dropped);
    cx.run_until_parked();
    assert_eq!(window.record_files(), [""; 0]);
    assert_eq!(overs(), ["ended", "ended"]);
}

#[derive(Clone, Copy, Debug)]
enum Outcome {
    Failed,
    Stayed,
    Dropped,
}

fn end_hand_over(handing: Handing, outcome: Outcome, cx: &mut TestAppContext) {
    match outcome {
        Outcome::Failed => cx.update(|cx| handing.failed(cx)),
        Outcome::Stayed => {
            let done = cx.update(|cx| handing.done(cx));
            let done = watch(done, cx);
            for _ in 0..101 {
                pass(cx, Duration::from_millis(50));
            }
            assert_eq!(answer(&done, cx), Some(Done::Stayed { knows: false }));
        }
        Outcome::Dropped => drop(handing),
    }
    cx.run_until_parked();
}

// Breaks (bug): the user's click ending the shells while they change hands, or a click that is lost when the
// window stays.
#[cfg(unix)]
#[gpui_kit::test]
fn a_close_and_another_folder_wait_until_the_hand_over_ends(cx: &mut TestAppContext) {
    for outcome in [Outcome::Failed, Outcome::Stayed, Outcome::Dropped] {
        let window = handed(cx);
        part_saves("one", Vec::new());
        let (_other_guard, other) = dir();
        let handing = window.begin(cx).expect("a hand-over starts");
        window.choose_other(&other, cx);
        window.folder_is(&window.folder, cx);
        end_hand_over(handing, outcome, cx);
        window.folder_is(&other, cx);

        let handing = window.begin(cx).expect("a second hand-over");
        window.close(cx);
        assert!(window.is_open(cx), "{outcome:?}: kept while in flight");
        end_hand_over(handing, outcome, cx);
        assert!(!window.is_open(cx), "{outcome:?}: the close goes on");
    }
}

// Breaks (bug): an older request done beside or instead of the newest, or a tab that cannot be closed in flight.
#[cfg(unix)]
#[gpui_kit::test]
fn the_newest_request_is_the_one_kept_and_a_tab_does_not_wait(cx: &mut TestAppContext) {
    let window = handed(cx);
    part_saves("one", Vec::new());
    let (_other_guard, other) = dir();
    window.app.click("kind-tkind", cx);
    cx.run_until_parked();
    window.app.frame(cx);
    let tabs = window.app.tabs(cx);
    assert_eq!(tabs.len(), 1);
    let handing = window.begin(cx).expect("a hand-over starts");
    window.app.close_tab(&tabs[0], cx);
    cx.run_until_parked();
    assert_eq!(window.app.tabs(cx), [""; 0]);
    window.close(cx);
    window.choose_other(&other, cx);
    end_hand_over(handing, Outcome::Failed, cx);
    assert!(window.is_open(cx), "the close was replaced");
    window.folder_is(&other, cx);
}

// Breaks (bug): a close asked just before the restart, still reading what runs, closes the window in flight.
#[cfg(unix)]
#[gpui_kit::test]
fn a_request_still_being_checked_when_begin_is_called_waits_too(cx: &mut TestAppContext) {
    let window = handed(cx);
    part_saves("one", Vec::new());
    let (_other_guard, other) = dir();
    cx.update(|cx| window.app.app.update(cx, |app, cx| app.open_requested(other.clone(), cx)));
    let handing = window.begin(cx).expect("a hand-over starts");
    window.folder_is(&window.folder, cx);
    end_hand_over(handing, Outcome::Failed, cx);
    window.folder_is(&other, cx);
}

// Breaks (bug): a begin that asks the parts while the kept layout is still being written, so the new window may
// read the old one.
#[gpui_kit::test]
fn begin_waits_for_the_layout_write_under_way(cx: &mut TestAppContext) {
    let window = handed(cx);
    let first = window.app.add_look("tkind", look("a"), cx);
    window.app.add_look("tkind", look("b"), cx);
    let before = window.layout();
    // A change with no run of the background tasks after it: its write is still under way at `begin`.
    cx.update(|cx| window.app.app.update(cx, |app, cx| assert!(app.make_preview(first.number.get(), cx))));
    let restart = window.app.window_restart(cx);
    let task = cx.update(|cx| restart.begin(&Default::default(), cx));
    while saves() == 0 {
        assert!(cx.executor().tick(), "begin never asked the part");
    }
    let at_save = window.layout();
    cx.run_until_parked();
    let written = window.layout();
    assert_ne!(written, before, "a write was under way when begin was called");
    assert_eq!(at_save, written, "the newest layout was on disk when the part was asked");
    drop(task);
}

// Breaks (bug): a restart that waits for ever for a layout write that failed, or says nothing of it.
#[gpui_kit::test]
fn a_layout_write_that_fails_is_told_and_does_not_hold_begin(cx: &mut TestAppContext) {
    let window = handed(cx);
    let first = window.app.add_look("tkind", look("a"), cx);
    window.app.add_look("tkind", look("b"), cx);
    let side = window.folder.join(".side");
    std::fs::remove_dir_all(&side).unwrap();
    std::fs::write(&side, "in the way").unwrap();
    assert_eq!(window.app.notices(cx), [""; 0]);
    cx.update(|cx| window.app.app.update(cx, |app, cx| assert!(app.make_preview(first.number.get(), cx))));
    window.begin(cx).expect("a hand-over starts");
    assert_eq!(window.app.notices(cx).len(), 1);
}
