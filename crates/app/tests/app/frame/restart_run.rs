//! `WindowRestart::run`: the whole restart, with a stand-in program for the new window.

use std::process::{Child, Command, ExitStatus};
use std::sync::{Arc, Mutex};

use contract::points::Running;
use contract::{Handing, Impact, NewWindow, RestartFacts, Restarted};

use super::hand_over::{Handed, handed, overs, own_record_name, part_saves, watch};
use super::restart_port::report_gone;
use super::test_kind::{ItemPlan, plan_items};
use super::*;

type Outcome = Restarted<String>;

/// What the closure that starts the program was given: record, folder, size, maximized.
type Given = Arc<Mutex<Option<(Option<String>, Option<PathBuf>, Option<(f32, f32)>, bool)>>>;

fn run(
    window: &Handed,
    facts: &RestartFacts,
    start: impl FnOnce(NewWindow) -> Result<Child, String> + Send + 'static,
    cx: &mut TestAppContext,
) -> Outcome {
    cx.executor().allow_parking();
    let restart = window.app.window_restart(cx);
    let task = cx.update_window(window.app.window.into(), |_, window, cx| restart.run(facts, start, window, cx));
    let slot = watch(task.unwrap(), cx);
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(10) {
        cx.run_until_parked();
        if let Some(outcome) = slot.borrow_mut().take() {
            return outcome;
        }
        cx.executor().advance_clock(Duration::from_millis(100));
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("run never answered");
}

/// Starts `program` and leaves its pid in `pid`.
fn spawn(program: &[&str], pid: &Arc<Mutex<u32>>) -> Result<Child, String> {
    let child = Command::new(program[0]).args(&program[1..]).spawn().map_err(|error| error.to_string())?;
    *pid.lock().unwrap() = child.id();
    Ok(child)
}

/// A reaped child has no entry left; one that only ended stays as a zombie.
#[cfg(target_os = "linux")]
fn assert_reaped(pid: u32) {
    let started = Instant::now();
    while Path::new(&format!("/proc/{pid}")).exists() {
        assert!(started.elapsed() < Duration::from_secs(5), "the program was not reaped");
        std::thread::sleep(Duration::from_millis(10));
    }
}

// Breaks (bug): the start is given no folder or size, the window stays although nothing is to be taken, or the
// program is left a zombie.
#[cfg(target_os = "linux")]
#[gpui_kit::test]
fn a_run_with_nothing_to_take_closes_the_window_and_reaps_the_program(cx: &mut TestAppContext) {
    let window = handed(cx);
    let (pid, given) = (Arc::new(Mutex::new(0)), Given::default());
    let (put_pid, put) = (pid.clone(), given.clone());

    let outcome = run(
        &window,
        &RestartFacts::default(),
        move |start| {
            *put.lock().unwrap() = Some((start.record, start.folder, start.size, start.maximized));
            spawn(&["true"], &put_pid)
        },
        cx,
    );

    assert_eq!(outcome, Restarted::Closed);
    let expected = (None, Some(window.folder.clone()), Some((1280., 800.)), false);
    assert_eq!(given.lock().unwrap().take(), Some(expected));
    assert!(cx.update_window(window.app.window.into(), |_, _, _| ()).is_err());
    assert_reaped(*pid.lock().unwrap());
}

// Breaks (bug): a window whose state nobody took closes or says the new program ended, the start gets no record,
// or the program that runs on is never waited for.
#[cfg(target_os = "linux")]
#[gpui_kit::test]
fn a_run_whose_state_nobody_takes_stays_and_reaps_the_program_later(cx: &mut TestAppContext) {
    let window = handed(cx);
    part_saves("one", Vec::new());
    let (pid, record) = (Arc::new(Mutex::new(0)), Arc::new(Mutex::new(None)));
    let (put_pid, put) = (pid.clone(), record.clone());

    let outcome = run(
        &window,
        &RestartFacts::default(),
        move |start| {
            *put.lock().unwrap() = start.record;
            spawn(&["sleep", "30"], &put_pid)
        },
        cx,
    );

    assert_eq!(outcome, Restarted::Stayed { knows: false });
    assert_eq!(record.lock().unwrap().take(), Some(own_record_name()));
    assert!(window.app.alive(cx));
    let pid = *pid.lock().unwrap();
    assert!(Command::new("kill").arg(pid.to_string()).status().unwrap().success());
    assert_reaped(pid);
}

// Breaks (bug): a new program that has ended is reported as a window that runs beside this one.
#[cfg(unix)]
#[gpui_kit::test]
fn a_run_whose_program_ended_says_so(cx: &mut TestAppContext) {
    let window = handed(cx);
    part_saves("one", Vec::new());
    let status: Arc<Mutex<Option<ExitStatus>>> = Arc::default();
    let put = status.clone();

    let outcome = run(
        &window,
        &RestartFacts::default(),
        move |_| {
            let mut child = spawn(&["false"], &Arc::default())?;
            *put.lock().unwrap() = child.wait().ok();
            Ok(child)
        },
        cx,
    );

    let status = status.lock().unwrap().expect("the program ended");
    assert_eq!(outcome, Restarted::Ended(status));
}

// Breaks (bug): a program is started although no hand-over could begin.
#[gpui_kit::test]
fn a_run_that_cannot_begin_starts_nothing(cx: &mut TestAppContext) {
    let window = handed(cx);
    part_saves("one", Vec::new());
    report_gone(&window.app, cx);

    let outcome = run(&window, &RestartFacts::default(), |_| panic!("nothing is started"), cx);

    assert_eq!(outcome, Restarted::NotBegun("the project folder is gone".to_string()));
}

// Breaks (bug): a start that fails leaves the parts waiting for a new window that never comes.
#[gpui_kit::test]
fn a_run_whose_start_fails_takes_the_hand_over_back(cx: &mut TestAppContext) {
    let window = handed(cx);
    part_saves("one", Vec::new());

    let outcome = run(&window, &RestartFacts::default(), |_| Err("no program".to_string()), cx);

    assert_eq!(outcome, Restarted::Failed("no program".to_string()));
    assert_eq!(overs(), ["ended"]);
    assert!(window.app.alive(cx));
}

/// `begin` after a look that said the test part's programs are kept; the part saves nothing.
fn begin_with_kept_programs(window: &Handed, cx: &mut TestAppContext) -> Result<Handing, String> {
    let restart = window.app.window_restart(cx);
    let facts = RestartFacts { impacts: vec![("tkind", Impact::Kept)], ..Default::default() };
    let task = cx.update(|cx| restart.begin(&facts, cx));
    super::hand_over::answer(&watch(task, cx), cx).expect("begin answers")
}

// Breaks (bug): a look that said a part's programs are kept, then that part saves nothing: the window closes and they
// end unasked.
#[gpui_kit::test]
fn begin_fails_when_a_part_that_was_to_keep_its_programs_saves_nothing(cx: &mut TestAppContext) {
    let window = handed(cx);
    plan_items(vec![ItemPlan::named("one").running(Running::Front(None))]);
    window.app.add_items(1, cx);

    let answered = begin_with_kept_programs(&window, cx);

    assert_eq!(answered.err().as_deref(), Some("the running programs cannot be handed over"));
    assert_eq!(overs(), ["ended"]);
    assert!(window.app.alive(cx));
}

// Breaks (bug): the last program ends after the look, and the restart is refused for programs that are not there.
#[gpui_kit::test]
fn begin_goes_on_when_no_program_is_left_to_keep(cx: &mut TestAppContext) {
    let window = handed(cx);
    window.app.add_items(1, cx);

    assert_eq!(begin_with_kept_programs(&window, cx).err(), None);
}
