//! The window's record while it works, with the test part at the `WindowState` point.

use std::os::unix::fs::MetadataExt;
use std::os::unix::process::parent_id;
use std::time::Instant;

use contract::{Done, KeptState, LaunchFacts, Left, LeftRow, LeftState, Process, UnownedLeft, WindowStatePart};
use gpui_kit::{App, Task};
use workbench::record::{self, Entry, WindowRecord};

use super::hand_over::{Handed, answer, handed, own_record_name, part_holds, part_saves, pass, saves, watch};
use super::*;

/// What the own record holds of the test part: the folder, the state and the processes.
fn recorded(window: &Handed) -> Option<(PathBuf, String, Vec<u32>)> {
    let WindowRecord { folder, head, .. } = record::read(&window.records().join(own_record_name())).ok()?;
    let (mut text, mut pids) = (String::new(), Vec::new());
    for entry in head {
        match entry {
            Entry::State { value, .. } => text = String::from_utf8(value).unwrap(),
            Entry::Process { pid, start, .. } => {
                assert_eq!(start, record::process_start(pid).unwrap());
                pids.push(pid);
            }
            Entry::Unknown { key, .. } => assert_eq!(key, "hand-over"),
        }
    }
    Some((folder.unwrap(), text, pids))
}

fn holds(window: &Handed, text: Option<&str>, cx: &mut TestAppContext) {
    part_holds(text, vec![std::process::id()]);
    window.app.frame(cx);
}

fn on_disk(window: &Handed, cx: &mut TestAppContext) -> Option<String> {
    cx.run_until_parked();
    recorded(window).map(|(_, text, _)| text)
}

// Breaks (bug): a crash that finds an old state or none, a process left out of the record, a write at every draw.
#[gpui_kit::test]
fn a_changed_state_is_written_and_an_unchanged_one_is_not(cx: &mut TestAppContext) {
    let window = handed(cx);
    let pids = vec![std::process::id(), parent_id()];
    part_holds(Some("one"), pids.clone());
    window.app.frame(cx);
    cx.run_until_parked();
    assert_eq!(recorded(&window), Some((window.folder.clone(), "one".into(), pids.clone())));
    let running = record::read(&window.records().join(own_record_name())).unwrap();
    assert!(!running.head.iter().any(|entry| matches!(entry, Entry::Unknown { .. })), "no hand-over to number");

    let file = window.records().join(own_record_name());
    let written = std::fs::metadata(&file).unwrap().ino();
    window.app.frame(cx);
    cx.run_until_parked();
    assert_eq!(std::fs::metadata(&file).unwrap().ino(), written);

    part_holds(Some("two"), pids);
    window.app.frame(cx);
    assert_eq!(on_disk(&window, cx).as_deref(), Some("two"));
}

// Breaks (bug): a start that "finds" a crash after an ordinary close, or one that goes to the folder left.
#[gpui_kit::test]
fn no_state_another_folder_and_a_close_leave_no_old_record(cx: &mut TestAppContext) {
    let window = handed(cx);
    holds(&window, Some("one"), cx);
    assert_eq!(on_disk(&window, cx).as_deref(), Some("one"));
    holds(&window, None, cx);
    assert_eq!(on_disk(&window, cx), None);

    holds(&window, Some("two"), cx);
    cx.run_until_parked();
    let (_guard, other) = dir();
    window.choose_other(&other, cx);
    window.app.frame(cx);
    cx.run_until_parked();
    assert_eq!(recorded(&window).map(|(folder, ..)| folder), Some(other));

    cx.update_window(window.app.window.into(), |_, window, _| window.remove_window()).unwrap();
    assert_eq!(on_disk(&window, cx), None);
}

// Breaks (bug): an older state written over a newer one.
#[gpui_kit::test]
fn changes_during_a_write_leave_the_newest(cx: &mut TestAppContext) {
    let window = handed(cx);
    holds(&window, Some("one"), cx);
    holds(&window, Some("two"), cx);
    holds(&window, Some("three"), cx);
    assert_eq!(on_disk(&window, cx).as_deref(), Some("three"));
}

// Breaks (bug): a write that lands after the close and names a window that is gone.
#[gpui_kit::test]
fn a_close_during_a_write_leaves_no_file(cx: &mut TestAppContext) {
    let window = handed(cx);
    holds(&window, Some("one"), cx);
    cx.update_window(window.app.window.into(), |_, window, _| window.remove_window()).unwrap();
    assert_eq!(on_disk(&window, cx), None);
}

// Breaks (bug): the window that goes on after a failed restart has no record, or the hand-over's late removal
// deletes the one written after it; a hand-over refused because the two writes met.
#[gpui_kit::test]
fn a_failed_hand_over_leaves_the_record_again(cx: &mut TestAppContext) {
    let window = handed(cx);
    holds(&window, Some("held"), cx);
    part_saves("saved", Vec::new());
    let handing = window.begin(cx).expect("a hand-over starts beside a write under way");
    assert_eq!(on_disk(&window, cx).as_deref(), Some("saved"));
    cx.update(|cx| handing.failed(cx));
    assert_eq!(on_disk(&window, cx).as_deref(), Some("held"));
}

// Breaks (bug): a folder deleted under the window takes the only way to its programs with it.
#[gpui_kit::test]
fn a_deleted_folder_keeps_the_record(cx: &mut TestAppContext) {
    let window = handed(cx);
    holds(&window, Some("one"), cx);
    cx.run_until_parked();
    std::fs::remove_dir_all(&window.folder).unwrap();
    let ports = window.app.ports(cx);
    cx.update(|cx| ports.folder_gone.report(cx));
    holds(&window, None, cx);
    assert_eq!(on_disk(&window, cx).as_deref(), Some("one"));
}

// Breaks (bug): one full disk and no record until the terminals change; a disk that stays full tried for ever.
#[gpui_kit::test]
fn a_failed_write_is_tried_again_five_times(cx: &mut TestAppContext) {
    let window = handed(cx);
    let records = window.records();
    std::fs::create_dir_all(records.parent().unwrap()).unwrap();
    let block = || std::fs::write(&records, "in the way").unwrap();
    let unblock = || std::fs::remove_file(&records).unwrap();
    let wait = Duration::from_secs(2);

    block();
    holds(&window, Some("one"), cx);
    cx.run_until_parked();
    unblock();
    assert_eq!(on_disk(&window, cx), None, "not before the wait");
    pass(cx, wait);
    assert_eq!(on_disk(&window, cx).as_deref(), Some("one"));

    std::fs::remove_dir_all(&records).unwrap();
    block();
    holds(&window, Some("two"), cx);
    cx.run_until_parked();
    for _ in 0..5 {
        pass(cx, wait);
    }
    unblock();
    pass(cx, wait * 5);
    window.app.frame(cx);
    assert_eq!(on_disk(&window, cx), None);
    holds(&window, Some("three"), cx);
    assert_eq!(on_disk(&window, cx).as_deref(), Some("three"));
}

fn left(state: LeftState, _: &App) -> Task<Left> {
    let row = LeftRow { label: state.text.into(), detail: None, note: None };
    Task::ready(Left { count: Some(state.process.pid as usize), rows: vec![row], stays: None })
}

fn unowned(known: Vec<Process>, _: Arc<dyn LaunchFacts>, _: &App) -> Task<Vec<UnownedLeft>> {
    let other = Process { pid: 7, start: 8 };
    let left = Left { count: None, rows: Vec::new(), stays: None };
    let found = UnownedLeft { process: other, folder: None, left };
    Task::ready(if known.contains(&other) { Vec::new() } else { vec![found] })
}

// Breaks (bug): a change of the port that no part with programs of its own could be written against.
#[gpui_kit::test]
fn a_part_can_say_what_a_gone_window_left_and_what_no_record_names(cx: &mut TestAppContext) {
    let part = WindowStatePart {
        component: "tleft",
        kind: "tkind",
        save: |_, _, _| None::<KeptState>,
        takes: |_| true,
        adopt: |_, _, _, _, _| Task::ready(()),
        taken: |_, _| true,
        over: |_, _, _| {},
        state: |_, _| None,
        left: Some(left),
        unowned: Some(unowned),
        waits: None,
        kept_running: |_| "kept".into(),
    };
    let process = Process { pid: 3, start: 4 };
    let launch = Arc::new(crate::frame::test_facts(&[]));
    let asked = cx.update(|cx| (part.left.unwrap())(LeftState { text: "a tab".into(), process, launch }, cx));
    let found = answer(&watch(asked, cx), cx).expect("an answer");
    assert_eq!((found.count, found.rows[0].label.as_ref()), (Some(3), "a tab"));
    let launch = Arc::new(crate::frame::test_facts(&[]));
    let asked = cx.update(|cx| (part.unowned.unwrap())(vec![process], launch, cx));
    let found = answer(&watch(asked, cx), cx).expect("an answer");
    assert_eq!(found.iter().map(|of| of.process.pid).collect::<Vec<_>>(), [7]);
}

// Breaks (bug): a record written again after the new window took it, so the old window is told that nobody knows its
// state and ends what the new one runs; or one removed, so it is told the opposite.
#[gpui_kit::test]
fn an_open_hand_over_has_the_record_to_itself(cx: &mut TestAppContext) {
    let window = handed(cx);
    holds(&window, Some("held"), cx);
    cx.run_until_parked();
    part_saves("saved", Vec::new());
    let handing = window.begin(cx).expect("a hand-over starts");
    holds(&window, Some("changed"), cx);
    assert_eq!(on_disk(&window, cx).as_deref(), Some("saved"));
    holds(&window, None, cx);
    assert_eq!(on_disk(&window, cx).as_deref(), Some("saved"));

    std::fs::remove_file(window.records().join(own_record_name())).unwrap();
    holds(&window, Some("after"), cx);
    assert_eq!(on_disk(&window, cx), None);

    let done = cx.update(|cx| handing.done(cx));
    let done = watch(done, cx);
    pass(cx, Duration::from_secs(6));
    assert_eq!(answer(&done, cx), Some(Done::Stayed { knows: true }));
    assert_eq!(on_disk(&window, cx).as_deref(), Some("after"), "the hand-over is over");
}

// Breaks (bug): one program that ended keeps the living ones out of the record; a pid used again is recorded as the
// program that had it before.
#[gpui_kit::test]
fn a_gone_process_is_left_out_and_a_start_time_once_read_is_kept(cx: &mut TestAppContext) {
    let window = handed(cx);
    let pid = std::process::id();
    let mut child = std::process::Command::new("sleep").arg("1000").spawn().unwrap();
    let start = record::process_start(child.id()).unwrap();
    part_holds(Some("one"), vec![u32::MAX, pid, child.id()]);
    window.app.frame(cx);
    assert_eq!(on_disk(&window, cx).as_deref(), Some("one"));
    let gone = child.id();
    child.kill().unwrap();
    child.wait().unwrap();

    part_holds(Some("two"), vec![pid, gone]);
    window.app.frame(cx);
    cx.run_until_parked();
    let written = record::read(&window.records().join(own_record_name())).unwrap();
    let process = |pid, start| Entry::Process { component: "tstate".into(), pid, start };
    let own = record::process_start(pid).unwrap();
    assert_eq!(written.head[1..], [process(pid, own), process(gone, start)]);
}

/// The frame's bound of a wait for a write to the disk.
const SAVING_LIMIT: Duration = Duration::from_secs(2);
const REFUSED: &str = "the window's record cannot be written";

fn hold_disk(window: &Handed, cx: &mut TestAppContext) -> impl Drop + use<> {
    cx.update(|cx| window.app.app.update(cx, |app, _| app.hold_record_disk()))
}

/// Begins a hand-over and gives the reason once the bound of its wait has passed.
fn refusal(window: &Handed, cx: &mut TestAppContext) -> Option<String> {
    let restart = window.app.window_restart(cx);
    let begun = cx.update(|cx| restart.begin(&Default::default(), cx));
    let begun = watch(begun, cx);
    pass(cx, SAVING_LIMIT);
    answer(&begun, cx).expect("begin answers").err()
}

// Breaks (bug): a hand-over past a write that hangs; its late answer says the file holds what it no longer holds, and
// the window works on with no record.
#[gpui_kit::test]
fn a_hand_over_is_refused_while_the_disk_stands_in_a_write(cx: &mut TestAppContext) {
    let window = handed(cx);
    let held = hold_disk(&window, cx);
    holds(&window, Some("held"), cx);
    cx.run_until_parked();
    part_saves("saved", Vec::new());
    assert_eq!(refusal(&window, cx).as_deref(), Some(REFUSED));
    assert_eq!(saves(), 0, "no part was asked");
    drop(held);
    assert_eq!(on_disk(&window, cx).as_deref(), Some("held"));
}

// Breaks (bug): a removal that hangs deletes the hand-over's file, and the old window is told that the new one knows.
#[gpui_kit::test]
fn a_hand_over_is_refused_while_the_disk_stands_in_a_removal(cx: &mut TestAppContext) {
    let window = handed(cx);
    holds(&window, Some("one"), cx);
    cx.run_until_parked();
    let held = hold_disk(&window, cx);
    holds(&window, None, cx);
    cx.run_until_parked();
    part_saves("saved", Vec::new());
    assert_eq!(refusal(&window, cx).as_deref(), Some(REFUSED));
    assert_eq!(saves(), 0, "no part was asked");
    holds(&window, Some("two"), cx);
    drop(held);
    assert_eq!(on_disk(&window, cx).as_deref(), Some("two"));
}

/// A hand-over that failed, with the removal of its record not answering.
fn failed_with_the_removal_held(window: &Handed, cx: &mut TestAppContext) -> impl Drop + use<> {
    holds(window, Some("held"), cx);
    cx.run_until_parked();
    part_saves("saved", Vec::new());
    let handing = window.begin(cx).expect("a hand-over starts");
    let held = hold_disk(window, cx);
    cx.update(|cx| handing.failed(cx));
    cx.run_until_parked();
    held
}

// Breaks (bug): a removal that hangs after a failed restart keeps every later close of the window for good.
#[gpui_kit::test]
fn a_close_is_asked_again_although_the_disk_stands_in_the_removal(cx: &mut TestAppContext) {
    let window = handed(cx);
    let _held = failed_with_the_removal_held(&window, cx);
    assert!(!window.app.system_close(cx));
    pass(cx, SAVING_LIMIT);
    assert!(cx.update_window(window.app.window.into(), |_, _, _| ()).is_err(), "the window is closed");
}

// Breaks (bug): the record written after such a wait is removed by the removal that answers late.
#[gpui_kit::test]
fn a_record_waits_while_the_disk_stands_in_the_removal(cx: &mut TestAppContext) {
    let window = handed(cx);
    let held = failed_with_the_removal_held(&window, cx);
    holds(&window, Some("changed"), cx);
    pass(cx, SAVING_LIMIT);
    assert_eq!(on_disk(&window, cx).as_deref(), Some("saved"), "nothing is written under a removal");
    drop(held);
    assert_eq!(on_disk(&window, cx).as_deref(), Some("changed"));
}

// Breaks (bug): the window is gone and its process stays, because the state folder hangs.
#[gpui_kit::test]
fn a_close_goes_on_when_the_disk_stands_and_the_record_goes_later(cx: &mut TestAppContext) {
    let window = handed(cx);
    holds(&window, Some("one"), cx);
    cx.run_until_parked();
    let held = cx.update(|cx| window.app.app.update(cx, |app, _| app.hold_record_close()));
    let started = Instant::now();
    cx.update_window(window.app.window.into(), |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();
    assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
    let file = window.records().join(own_record_name());
    assert!(file.exists());
    drop(held);
    while file.exists() && started.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!file.exists(), "the record is left");
}
