//! What Terminal says of the shells of a window that is gone. It looks at their host and takes nothing.

use contract::{Left, LeftRow, LeftState};

use super::super::deliberate_end::{Kept, kept, run_into_the_write_limit};
use super::holds::held;
use super::late::take_host;
use super::*;

fn line_now(kept: &Kept, cx: &mut TestAppContext) -> StateLine {
    StateLine::decode(&held(&kept.app, cx).expect("a state").text).expect("a line")
}

/// The records' text of a window with "sh 1", which runs a `sleep`, and "sh 2" at its prompt; then its link is cut.
fn gone_window(cx: &mut TestAppContext) -> (Kept, StateLine) {
    let kept = kept(cx);
    kept.app.click("new-terminal", cx);
    written(&kept.app, &kept.folder, "echo $$", "second", cx);
    let line = line_now(&kept, cx);
    run_into_the_write_limit(&kept, cx);
    (kept, line)
}

fn process(pid: u32) -> Process {
    Process { pid, start: workbench::record::process_start(pid).expect("a living process") }
}

fn asked(kept: &Kept, text: String, process: Process, cx: &mut TestAppContext) -> Left {
    let state = LeftState { text, process, launch: Arc::new(kept.user.facts()) };
    let answer = Rc::new(RefCell::new(None));
    let put = answer.clone();
    cx.update(|cx| {
        let left = (WINDOW_STATE.left.expect("Terminal says what is left"))(state, cx);
        cx.spawn(async move |_| *put.borrow_mut() = Some(left.await)).detach();
    });
    kept.app.wait_until("what is left", cx, |_, _| answer.borrow().is_some());
    answer.take().expect("an answer")
}

fn row(label: &str, detail: Option<&str>, note: Option<&str>) -> LeftRow {
    let shared = |text: &str| text.to_string().into();
    LeftRow { label: shared(label), detail: detail.map(shared), note: note.map(shared) }
}

fn not_known(label: &str) -> LeftRow {
    row(label, None, Some("program not known"))
}

// Breaks (bug): a question that names no terminal or no program, a row for a shell that is gone, a look that takes
// the host from the one who is to have it.
#[gpui_kit::test]
fn each_living_shell_is_a_row_with_its_name_and_program_and_the_host_is_not_taken(cx: &mut TestAppContext) {
    let (kept, line) = gone_window(cx);
    let mut recorded = line.clone();
    let mut ended = recorded.sessions[0].clone();
    (ended.id, ended.label) = (99, "closed since".into());
    recorded.sessions.push(ended);

    let left = asked(&kept, recorded.encode(), process(kept.host), cx);

    let rows = vec![row("sh 1", Some("sleep"), None), row("sh 2", None, Some("no program"))];
    assert_eq!(left, Left { count: Some(2), rows, stays: None });
    // Panics unless the host gives its two shells.
    let taker = take_host(&kept.user, &line);
    taker.end_all();
}

// Breaks (bug): a program left behind a prompt told as none.
#[gpui_kit::test]
fn a_shell_with_a_program_in_the_background_says_so(cx: &mut TestAppContext) {
    let kept = kept(cx);
    kept.app.click("new-terminal", cx);
    written(&kept.app, &kept.folder, "sleep 1000 & echo $!", "behind", cx);
    let line = line_now(&kept, cx);

    let left = asked(&kept, line.encode(), process(kept.host), cx);

    assert_eq!(left.rows[1], row("sh 2", Some("sleep"), Some(", in the background")));
}

// Breaks (bug): terminals of a host that hangs that are left out of the question, or counted as if seen.
#[gpui_kit::test]
fn a_host_that_does_not_answer_leaves_the_names_with_the_programs_not_known(cx: &mut TestAppContext) {
    let (kept, line) = gone_window(cx);
    let stopped = Stopped::pid(kept.host);

    let left = asked(&kept, line.encode(), process(kept.host), cx);
    let unnamed = asked(&kept, String::new(), process(kept.host), cx);
    drop(stopped);

    let rows = vec![not_known("sh 1"), not_known("sh 2")];
    assert_eq!(left, Left { count: None, rows, stays: None });
    let stays = Some("Where they stood is not known".into());
    assert_eq!(unnamed, Left { count: None, rows: vec![not_known("unnamed")], stays });
}

// Breaks (bug): a Bring Back offered for shells that this launch cannot take or place.
#[gpui_kit::test]
fn shells_that_cannot_come_back_say_why(cx: &mut TestAppContext) {
    let (kept, line) = gone_window(cx);

    let other = StateLine { protocol: PROTOCOL + 1, ..line.clone() };
    let other = asked(&kept, other.encode(), process(kept.host), cx);
    let elsewhere = StateLine { host_pid: line.host_pid + 1, ..line.clone() };
    let elsewhere = asked(&kept, elsewhere.encode(), process(kept.host), cx);

    assert_eq!(other.stays, Some("Another version of simple-ide started them".into()));
    assert_eq!(other.rows.iter().map(|row| row.label.as_ref()).collect::<Vec<_>>(), ["sh 1", "sh 2"]);
    assert_eq!(elsewhere.stays, Some("Where they stood is not known".into()));
    let rows = vec![row("unnamed", Some("sleep"), None), row("unnamed", None, Some("no program"))];
    assert_eq!((elsewhere.count, elsewhere.rows), (Some(2), rows));
}

// Breaks (bug): another program's host, under a pid used again, told as the gone window's.
#[gpui_kit::test]
fn a_process_that_started_at_another_time_has_no_rows(cx: &mut TestAppContext) {
    let (kept, line) = gone_window(cx);
    let used_again = Process { start: process(kept.host).start + 1, ..process(kept.host) };

    let left = asked(&kept, line.encode(), used_again, cx);

    assert_eq!(left, Left { count: Some(0), rows: Vec::new(), stays: None });
}
