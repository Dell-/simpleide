//! The line about output the host did not keep, and what an attach writes to the log.

use super::*;
use crate::warnings::every_line;

const CUT_LINE: &str = "terminal-cut-line";

/// More bytes than the host keeps of a session, all in one string that shows nothing. The host can cut only at its end,
/// so its log is cut and still short: megabytes to replay would run out of a try's time in a build without optimisation.
const FLOOD: &str = "printf '\\033_'; head -c 5000000 /dev/zero | tr '\\0' 'x'; printf '\\033\\\\'\n";

fn shows_the_line(app: &Fixture, cx: &mut TestAppContext) -> bool {
    app.frame(cx);
    cx.update_window(app.window.into(), |_, window, _| window.try_find(CUT_LINE).is_some()).unwrap()
}

/// One wheel event over the terminal; positive is towards older output.
fn wheel(app: &Fixture, lines: f32, cx: &mut TestAppContext) {
    let mut window = VisualTestContext::from_window(app.window.into(), cx);
    let delta = ScrollDelta::Lines(point(0., lines));
    window.simulate_event(ScrollEvent { position: point(px(700.), px(400.)), delta, ..Default::default() });
}

/// Past the top of any scrollback.
fn to_the_top(app: &Fixture, cx: &mut TestAppContext) {
    wheel(app, 30000., cx);
}

fn run_script(app: &Fixture, folder: &Path, name: &str, script: &str, marker: &str, cx: &mut TestAppContext) {
    std::fs::write(folder.join(name), format!("{script}echo {name}-$((1+1))\n")).unwrap();
    app.run(&format!("sh {name}"), cx);
    app.wait_within(Duration::from_secs(30), marker, cx, |app, cx| {
        app.terminal_text(cx).lines().any(|line| line.trim() == marker)
    });
}

// Breaks (bug): the line in every terminal, or in none; a line that stands below the top, stays over the program's
// first line, or returns after the scrollback was cleared or filled; a log that does not tell of an attach, or tells
// what the terminal showed.
#[gpui_kit::test]
fn a_cut_log_says_so_above_the_first_kept_line(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let old = old_window(&user, cx);
    let folder = old.folder.clone();
    let history = "seq 100\n";
    run_script(&old.app, &folder, "whole", history, "whole-2", cx);
    let tabs = [
        ("cut", format!("{FLOOD}{history}")),
        ("full", format!("{FLOOD}seq 20000\n")),
        ("filled", format!("{FLOOD}{history}")),
    ];
    for (name, script) in &tabs {
        old.app.click("new-terminal", cx);
        old.app.wait_for_shells(cx);
        run_script(&old.app, &folder, name, script, &format!("{name}-2"), cx);
    }
    let line = line_of(&old.app, cx);
    let logged = every_line();

    let (new, take) = tabs::given_before_the_answer(&old, &line, cx);
    let attached = Rc::new(Cell::new(false));
    let put = attached.clone();
    cx.update(|cx| {
        cx.spawn(async move |_| {
            take.await;
            put.set(true);
        })
        .detach()
    });
    // Beside other tests a try may run out of its time and be made again.
    new.wait_within(Duration::from_secs(40), "the kept terminals", cx, |new, cx| {
        advance(cx, 10);
        attached.get() && new.tabs(cx).len() == 4 && starting(new, cx) == 0
    });
    let select = |tab: &str, marker: &str, cx: &mut TestAppContext| {
        new.select_tab(tab, cx);
        new.wait_for_line(marker, cx);
    };

    select("sh 1", "whole-2", cx);
    to_the_top(&new, cx);
    assert!(!shows_the_line(&new, cx), "nothing was cut");
    select("sh 3", "full-2", cx);
    to_the_top(&new, cx);
    assert!(!shows_the_line(&new, cx), "the scrollback is full");

    select("sh 2", "cut-2", cx);
    assert!(!shows_the_line(&new, cx), "at the bottom");
    wheel(&new, 3., cx);
    assert!(!shows_the_line(&new, cx), "below the top");
    to_the_top(&new, cx);
    assert!(shows_the_line(&new, cx), "at the top");
    let row = cx.update_window(new.window.into(), |_, window, _| window.find(CUT_LINE).bounds()).unwrap();
    let first = cx.update(|cx| new.shell(cx).expect("a shell").read(cx).middle_of(0, 0));
    assert_eq!(row.bottom(), first.y - row.size.height / 2., "the first kept line is right under it");
    wheel(&new, -1., cx);
    assert!(!shows_the_line(&new, cx), "one line down");
    to_the_top(&new, cx);
    run_script(&new, &folder, "cleared", "printf '\\033[3J'\n", "cleared-2", cx);
    to_the_top(&new, cx);
    assert!(!shows_the_line(&new, cx), "the scrollback was cleared");

    select("sh 4", "filled-2", cx);
    to_the_top(&new, cx);
    assert!(shows_the_line(&new, cx), "not full yet");
    run_script(&new, &folder, "more", "seq 20000\n", "more-2", cx);
    to_the_top(&new, cx);
    assert!(!shows_the_line(&new, cx), "the scrollback became full");

    let logged = logged.lock().unwrap().clone();
    for (tab, cut) in [("sh 1", false), ("sh 2", true)] {
        let id = line.sessions.iter().find(|session| session.label == tab).expect("a kept tab").id;
        let (start, end) =
            (format!("terminal host: terminal {id} attached, "), format!(" bytes replayed, log cut: {cut}"));
        let told = logged.iter().any(|logged| {
            let bytes = logged.strip_prefix(&start).and_then(|rest| rest.strip_suffix(&end));
            bytes.and_then(|bytes| bytes.parse::<usize>().ok()).is_some_and(|bytes| bytes > 0)
        });
        assert!(told, "no line for the attach of {tab}");
    }
}
