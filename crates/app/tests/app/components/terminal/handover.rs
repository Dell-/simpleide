//! The state line a restarting window leaves for the next one, as a value.

use terminal_component::test_support::{Hand, KeptSession, StateLine};

fn session(id: u32, label: &str, agent: &str, hand: Hand) -> KeptSession {
    KeptSession { id, shell_pid: 1000 + id, label: label.into(), agent: agent.into(), hand, given: false }
}

fn state(sessions: Vec<KeptSession>) -> StateLine {
    StateLine { protocol: 2, host_pid: 4321, socket: "terminal-host-4321-0".into(), sessions }
}

fn given(of: KeptSession) -> KeptSession {
    KeptSession { given: true, ..of }
}

const HEAD: &str = "1 2 4321 terminal-host-4321-0";

fn assert_comes_back(written: &StateLine) {
    let line = written.encode();
    assert_eq!(StateLine::decode(&line).as_ref(), Some(written), "{line:?}");
}

/// The valid line is checked beside each refusal: a reader that refuses everything must not pass.
fn assert_refused(bad: &str, good: &str) {
    assert!(StateLine::decode(good).is_some(), "the control line is refused: {good:?}");
    assert_eq!(StateLine::decode(bad), None, "{bad:?}");
}

#[test]
fn the_line_is_written_in_the_agreed_form() {
    let written = state(vec![
        session(3, "a 2 b", "", Hand::User),
        session(7, "\u{457}", "codex", Hand::Agent),
        given(session(8, "sh", "the user", Hand::Agent)),
        given(session(9, "sh", "the user", Hand::User)),
    ]);
    let line = format!(
        "{HEAD} 3 1003 5:a 2 b 0: u 7 1007 2:\u{457} 5:codex a 8 1008 2:sh 8:the user ag 9 1009 2:sh 8:the user ug"
    );
    assert_eq!(written.encode(), line);
    assert_eq!(StateLine::decode(&line), Some(written));
}

#[test]
fn every_text_and_every_hand_come_back() {
    let long = "\u{436}".repeat(64);
    let labels = ["a 2 b", "=", "a\\b", &long, "build", "build", "1:x u"];
    let sessions = (0..).zip(labels).map(|(id, label)| {
        let hand = if id % 2 == 0 { Hand::User } else { Hand::Agent };
        let of = session(id, label, if id < 4 { "" } else { "claude code" }, hand);
        KeptSession { given: id >= 4 && id % 2 == 0, ..of }
    });
    assert_comes_back(&state(sessions.collect()));
    assert_comes_back(&state(Vec::new()));
}

#[test]
fn the_longest_label_and_agent_name_and_the_most_sessions_come_back() {
    let (label, agent) = ("\u{457}".repeat(256), "\u{457}".repeat(64));
    assert_comes_back(&state((0..128).map(|id| session(id, &label, &agent, Hand::Agent)).collect()));
}

// Breaks (bug): a window that saves a line the next one cannot read, so its terminals restart.
#[test]
fn what_is_to_be_written_is_cut_to_what_is_read() {
    let long = session(1, &"a\u{7}".repeat(300), &"b\n".repeat(70), Hand::Agent);
    let cut = session(1, &"a".repeat(256), &"b".repeat(64), Hand::Agent);
    assert_eq!(state(vec![long]).bounded(), Some(state(vec![cut])));
    let many = |count| state((0..count).map(|id| session(id, "sh", "", Hand::User)).collect());
    assert_eq!(many(128).bounded(), Some(many(128)));
    assert_eq!(many(129).bounded(), None);
}

#[test]
fn a_repeated_id_and_a_129th_session_are_refused() {
    let many = |count| state((0..count).map(|id| session(id, "sh", "", Hand::User)).collect()).encode();
    assert_refused(&many(129), &many(128));
    let two = |second| format!("{HEAD} 3 10 2:sh 0: u {second} 11 2:sh 0: u");
    assert_refused(&two(3), &two(4));
}

#[test]
fn a_field_that_is_not_what_the_line_holds_is_refused() {
    let good = format!("{HEAD} 3 10 2:\u{457} 0: u");
    for bad in [
        good.replacen('1', "2", 1),
        good.replacen("1 2 ", "1 x ", 1),
        good.replacen("4321 ", "x ", 1),
        good.replace(" 3 10 ", " x 10 "),
        good.replace(" 3 10 ", " 3 x "),
        good.replace(" 3 10 ", " 3 4294967296 "),
        good.replace("2:\u{457}", "1:\u{457}"),
        good.replace("2:\u{457}", "200:\u{457}"),
    ] {
        assert_refused(&bad, &good);
    }
}

#[test]
fn a_label_outside_its_bounds_is_refused() {
    let line = |label: &str, agent: &str| {
        format!("{HEAD} 3 10 {}:{label} {}:{agent} a", label.len(), agent.len())
    };
    let good = line("sh", "codex");
    assert_refused(&line("s\u{1b}h", "codex"), &good);
    assert_refused(&line("s\nh", "codex"), &good);
    assert_refused(&line(&"a".repeat(257), "codex"), &good);
    assert_refused(&line("", "codex"), &good);
}

// Breaks (bug): a name an older version wrote that costs every terminal its state.
#[test]
fn a_label_with_a_character_that_turns_the_writing_direction_is_read_without_it() {
    let line = |label: &str| format!("{HEAD} 3 1003 {}:{label} 0: u", label.len());
    let read = Some(state(vec![session(3, "sh", "", Hand::User)]));
    assert_eq!(StateLine::decode(&line("s\u{2068}h")), read);
    assert_refused(&line("\u{2068}"), &line("sh"));
    assert_refused(&line("s\u{2068}\u{7}h"), &line("sh"));
}

// Breaks (bug): a damaged field that gives an agent a terminal of the user, takes a hand from the user, or costs
// every terminal its state.
#[test]
fn a_damaged_agent_is_the_users_terminal_and_a_damaged_hand_is_the_users() {
    let line = |agent: &str, hand: &str| format!("{HEAD} 3 1003 2:sh {}:{agent} {hand}", agent.len());
    let comes_back = |agent: &str, hand| Some(state(vec![session(3, "sh", agent, hand)]));
    for damaged in ["", "co\u{7}dex", &"a".repeat(65)] {
        for (written, hand) in [("a", Hand::Agent), ("u", Hand::User), ("x", Hand::User)] {
            assert_eq!(StateLine::decode(&line(damaged, written)), comes_back("", hand), "{damaged:?} {written}");
        }
    }
    for written in ["x", "A", "aa", "", "g", "ga", "gu", "agg", "aG", "xg"] {
        assert_eq!(StateLine::decode(&line("codex", written)), comes_back("codex", Hand::User), "{written:?}");
    }
}

#[test]
fn a_socket_name_that_leaves_the_runtime_folder_is_refused() {
    let line = |socket: &str| format!("1 2 4321 {socket} 3 10 2:sh 0: u");
    for socket in ["../host", "a/host", "/tmp/host", "a\\host", "..", ""] {
        assert_refused(&line(socket), &line("terminal-host-4321-0"));
    }
}

#[test]
fn only_the_bytes_that_encode_writes_are_read() {
    let good = format!("{HEAD} 3 10 2:sh 0: u");
    for bad in [
        format!("{good} "),
        format!("{good}\n"),
        format!("{good} 4"),
        format!("{good} 4 11 2:sh 0: u x"),
        good.replace(" 3 10 ", " 03 10 "),
        good.replace(" 3 10 ", " +3 10 "),
        good.replace("2:sh", "02:sh"),
        good.replace("0: u", "0:u"),
        String::new(),
    ] {
        assert_refused(&bad, &good);
    }
}

/// What the window says of a restart and what it saves for one, with real shells in a real host.
#[cfg(all(unix, feature = "terminal"))]
mod window {
    use std::sync::Arc;

    use ::terminal::protocol::PROTOCOL;
    use ::terminal::HostLink;
    use contract::{
        Done, Handing, Impact, Keeps, RestartFacts, TerminalError, TerminalInput, TerminalOpening, dispatch_pair,
    };
    use gpui_kit::Task;
    use terminal_component::test_support::WINDOW_STATE;

    use super::super::host_failures::Broken;
    use super::super::host_gone::{TABS, shell_pids, socket_of, taken as taken_lines, two_shells};
    use super::super::hosted::{User, WITHOUT_HOST};
    use super::super::starting::advance;
    use crate::frame::process_init::window_only;
    use super::super::*;
    use super::{Hand, KeptSession, StateLine};
    use crate::components::agent_tools::terminals::rename_tab;
    use crate::frame::layout_keep_labels::kept_file;

    const BECAUSE: &str = "This update changes the terminal host, so the terminals restart:";

    // Breaks (bug): "1 terminals", or a number that nobody knows.
    #[test]
    fn the_terminals_left_running_are_counted_in_words() {
        let words = [Some(1), Some(3), None].map(WINDOW_STATE.kept_running);
        assert_eq!(words, ["1 terminal kept running", "3 terminals kept running", "terminals kept running"]);
    }

    fn row(component: &str, version: u32) -> Keeps {
        Keeps { component: component.into(), version }
    }

    /// What the product's next build keeps of the terminals.
    fn keeps(version: u32) -> Vec<Keeps> {
        vec![row("terminal", version), row("terminal-host", version)]
    }

    fn facts(app: &Fixture, keeps: &[Keeps], cx: &mut TestAppContext) -> RestartFacts {
        let restart = app.window_restart(cx);
        let task = cx.update(|cx| restart.facts(keeps, cx));
        finish(app, task, cx)
    }

    fn finish<T: 'static>(app: &Fixture, task: Task<T>, cx: &mut TestAppContext) -> T {
        let answer = Rc::new(RefCell::new(None));
        let put = answer.clone();
        cx.update(|cx| cx.spawn(async move |_| *put.borrow_mut() = Some(task.await)).detach());
        // Counted in steps, not in seconds: the old window's own wait runs on the clock that each step advances, so a
        // slow PC must not take steps away from it.
        for _ in 0..600 {
            advance(cx, 50);
            app.frame(cx);
            if let Some(answer) = answer.take() {
                return answer;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("no answer after 30 s of the app's clock: {:?}", app.terminal_text(cx));
    }

    fn impact(app: &Fixture, keeps: &[Keeps], cx: &mut TestAppContext) -> Impact {
        let impacts = facts(app, keeps, cx).impacts;
        let [("terminal", impact)] = &impacts[..] else { panic!("Terminal's answer alone: {impacts:?}") };
        impact.clone()
    }

    fn saved(app: &Fixture, keeps: &[Keeps], cx: &mut TestAppContext) -> Option<(StateLine, Vec<u32>)> {
        let kept = cx.update(|cx| (WINDOW_STATE.save)(keeps, app.app.read(cx).parts(), cx))?;
        let line = StateLine::decode(&kept.text).unwrap_or_else(|| panic!("unreadable: {:?}", kept.text));
        Some((line, kept.processes))
    }

    fn taken(app: &Fixture, cx: &mut TestAppContext) -> bool {
        cx.update(|cx| (WINDOW_STATE.taken)(app.app.read(cx).parts(), cx))
    }

    fn user_session(id: u32, shell_pid: u32, label: &str) -> KeptSession {
        KeptSession { id, shell_pid, label: label.into(), agent: String::new(), hand: Hand::Agent, given: false }
    }

    // Breaks (bug): a record for a host that will be ended; "keep" said without a record.
    #[gpui_kit::test]
    fn shells_of_one_host_are_kept_by_a_program_of_the_same_protocol(cx: &mut TestAppContext) {
        let (_guard, folder) = dir();
        let (broken, app) = two_shells(&folder, cx);
        let pids = shell_pids(&app, &folder, cx);
        let [host] = broken.user.hosts()[..] else { panic!("one host") };

        let kept = facts(&app, &keeps(PROTOCOL), cx);
        assert_eq!(kept.impacts, [("terminal", Impact::Kept)]);
        assert_eq!((kept.kept, kept.rows, kept.because), (2, vec![], vec![]));
        let sessions = vec![user_session(1, pids[0], "sh 1"), user_session(2, pids[1], "sh 2")];
        let line = StateLine { protocol: PROTOCOL, host_pid: host, socket: socket_of(&broken, host), sessions };
        assert_eq!(saved(&app, &keeps(PROTOCOL), cx), Some((line, vec![host])));
        assert!(!taken(&app, cx));

        let other_host = vec![row("terminal", PROTOCOL), row("terminal-host", PROTOCOL + 1)];
        for other in [keeps(PROTOCOL + 1), other_host] {
            let ends = facts(&app, &other, cx);
            assert_eq!(ends.impacts, [("terminal", Impact::EndsBecause(BECAUSE))], "{other:?}");
            assert_eq!((ends.kept, ends.because), (0, vec![BECAUSE.to_string()]), "{other:?}");
            assert_eq!(saved(&app, &other, cx), None, "{other:?}");
        }

        // A build that says nothing of the shells, or of the program that runs them.
        let half = [row("terminal", PROTOCOL), row("terminal", PROTOCOL + 1), row("terminal-host", PROTOCOL)];
        for silent in std::iter::once(Vec::new()).chain(half.map(|row| vec![row])) {
            let ends = facts(&app, &silent, cx);
            assert_eq!(ends.impacts, [("terminal", Impact::Ends)], "{silent:?}");
            assert_eq!((ends.kept, ends.because, ends.off), (0, vec![], None), "{silent:?}");
            assert_eq!(saved(&app, &silent, cx), None, "{silent:?}");
        }
    }

    fn switch_off(user: &User, id: &str) {
        ::frame::choices::switch(&user.root.join(".simple-ide"), &[(id, false)]).unwrap();
    }

    fn begin_with(app: &Fixture, shown: &RestartFacts, cx: &mut TestAppContext) -> Handing {
        let restart = app.window_restart(cx);
        let task = cx.update(|cx| restart.begin(shown, cx));
        finish(app, task, cx).expect("a hand-over starts")
    }

    // Breaks (bug): shells offered to a window that will have no host, so this one stays open beside it; shells that
    // end before the yes; a program that ignores the hang-up left behind.
    #[gpui_kit::test]
    fn with_the_host_switched_off_the_shells_end_at_the_restart_and_not_before(cx: &mut TestAppContext) {
        let (_guard, folder) = dir();
        std::fs::write(folder.join("go"), "trap '' HUP\necho $$ > pid\nexec sleep 1000\n").unwrap();
        let (broken, app) = two_shells(&folder, cx);
        app.wait_for_shells(cx);
        app.run("sh go", cx);
        let file = folder.join("pid");
        app.wait_until("the program", cx, |_, _| std::fs::read_to_string(&file).is_ok_and(|pid| pid.ends_with('\n')));
        let program: u32 = std::fs::read_to_string(&file).unwrap().trim().parse().unwrap();
        let [host] = broken.user.hosts()[..] else { panic!("one host") };
        switch_off(&broken.user, "terminal-host");

        let shown = facts(&app, &keeps(PROTOCOL), cx);
        assert_eq!(shown.keeps, [row("terminal", PROTOCOL)]);
        assert_eq!(shown.impacts, [("terminal", Impact::EndsWithout("terminal-host"))]);
        assert_eq!(shown.off.as_deref(), Some("Background terminals"));
        assert_eq!((shown.kept, shown.rows.is_empty(), &shown.because[..]), (0, false, &[][..]));
        // Through an update of another protocol the reason is the same.
        let update = facts(&app, &keeps(PROTOCOL + 1), cx);
        assert_eq!((update.impacts, update.off, update.because), (shown.impacts.clone(), shown.off.clone(), vec![]));
        // Cancel: nothing was begun.
        advance(cx, 2000);
        assert_eq!(broken.user.hosts(), [host]);
        assert!(workbench::record::process_start(program).is_ok(), "the program runs on");

        let handing = begin_with(&app, &shown, cx);
        assert_eq!(handing.record(), None);
        let done = cx.update(|cx| handing.done(cx));
        let answer = Rc::new(RefCell::new(None));
        let put = answer.clone();
        cx.update(|cx| cx.spawn(async move |_| *put.borrow_mut() = Some(done.await)).detach());
        app.wait_closed(cx);
        cx.run_until_parked();
        assert_eq!(answer.take(), Some(Done::Closed));
        // The test's handle holds the closed window's parts, and the host's link with them, until an update ends.
        cx.update(|_| drop(app));
        let started = Instant::now();
        while !broken.user.hosts().is_empty() || broken.user.sockets() != 0 {
            assert!(started.elapsed() < Duration::from_secs(10), "host {host} is still there");
            std::thread::sleep(Duration::from_millis(10));
        }
        wait_until_gone(program, Duration::from_secs(5));
    }

    // Breaks (bug): a Terminal that is switched off offered its shells.
    #[gpui_kit::test]
    fn with_terminal_switched_off_neither_row_is_left(cx: &mut TestAppContext) {
        let (_guard, folder) = dir();
        let (broken, app) = two_shells(&folder, cx);
        app.wait_for_shells(cx);
        switch_off(&broken.user, "terminal");

        let shown = facts(&app, &keeps(PROTOCOL), cx);
        assert_eq!((shown.keeps, shown.impacts), (vec![], vec![("terminal", Impact::EndsWithout("terminal"))]));
        assert_eq!(shown.off.as_deref(), Some("Terminal"));
        assert_eq!(saved(&app, &[], cx), None);
    }

    // Breaks (bug, running programs end unasked): the choices read again after the question.
    #[gpui_kit::test]
    fn a_switch_after_the_look_leaves_the_shells_alive(cx: &mut TestAppContext) {
        let (_guard, folder) = dir();
        let (broken, app) = two_shells(&folder, cx);
        app.wait_for_shells(cx);
        let shown = facts(&app, &keeps(PROTOCOL), cx);
        assert_eq!(shown.impacts, [("terminal", Impact::Kept)]);
        switch_off(&broken.user, "terminal-host");

        let handing = begin_with(&app, &shown, cx);

        assert!(handing.record().is_some(), "the shells are handed over");
    }

    // Breaks (bug): "keep" said of a shell that is on no host.
    #[gpui_kit::test]
    fn a_window_without_a_host_ends_its_shells_at_a_restart(cx: &mut TestAppContext) {
        let user = User::new();
        user.launch_parts(WITHOUT_HOST, Arc::new(user.facts()), &Choices::all_on(), cx);
        let (_guard, folder) = dir();
        let app = window_only(cx, Some(&folder));
        app.wait_for_shells(cx);

        assert_eq!(impact(&app, &keeps(PROTOCOL), cx), Impact::Ends);
        assert_eq!(saved(&app, &keeps(PROTOCOL), cx), None);
        assert!(!taken(&app, cx));

        switch_off(&user, "terminal");
        let shown = facts(&app, &keeps(PROTOCOL), cx);
        assert_eq!(shown.impacts, [("terminal", Impact::EndsWithout("terminal"))]);
        assert_eq!(shown.off.as_deref(), Some("Terminal"));
    }

    // Breaks (bug): a restart that waits for a new window to take shells that are gone or another's already.
    #[gpui_kit::test]
    fn shells_that_another_link_took_are_taken_and_not_kept(cx: &mut TestAppContext) {
        let (_guard, folder) = dir();
        let (broken, app) = two_shells(&folder, cx);
        app.wait_for_shells(cx);
        let [host] = broken.user.hosts()[..] else { panic!("one host") };
        let until = Instant::now() + Duration::from_secs(10);
        let socket = socket_of(&broken, host);
        let _other = HostLink::adopt(&broken.runtime(), &socket, host, until, &|| true).expect("another window");
        app.wait_until("the shells to be taken", cx, |app, cx| {
            advance(cx, 10);
            app.not_started(cx).is_some()
        });

        assert_eq!(impact(&app, &keeps(PROTOCOL), cx), Impact::Ends);
        assert_eq!(saved(&app, &keeps(PROTOCOL), cx), None);
        assert!(taken(&app, cx));
    }

    // Breaks (bug): terminals that come back under each other's names, or under a session's name that is over.
    #[gpui_kit::test]
    fn the_line_holds_each_tabs_kept_name_also_twice(cx: &mut TestAppContext) {
        let (_guard, folder) = dir();
        std::fs::write(folder.join("t.sh"), "printf '\\033]0;\u{2733} release work\\007'\n").unwrap();
        let (_broken, app) = two_shells(&folder, cx);
        rename_tab("sh 1", "a 2 b", &app, cx);
        rename_tab("sh 2", "a 2 b", &app, cx);
        app.click("new-terminal", cx);
        app.run("sh t.sh", cx);
        app.wait_until("the session's name", cx, |app, cx| app.tabs(cx).contains(&"release work".to_string()));

        let (line, _) = saved(&app, &keeps(PROTOCOL), cx).expect("a line");
        let labels: Vec<&str> = line.sessions.iter().map(|session| session.label.as_str()).collect();
        assert_eq!(labels, ["a 2 b", "a 2 b", "sh 3"]);
    }

    // Breaks (bug): a line no window can read for a long agent name; the user's half-typed line run by the agent.
    #[gpui_kit::test]
    fn the_line_says_who_opened_a_terminal_and_who_has_it(cx: &mut TestAppContext) {
        let (_guard, folder) = dir();
        let (_broken, app) = two_shells(&folder, cx);
        let terminals = app.ports(cx).terminals;
        let (_issuer, permit) = dispatch_pair();
        let by = Some(format!("co\u{7}{}", "x".repeat(70)));
        let opening = TerminalOpening { folder: folder.clone(), input: TerminalInput::Typed("true".into()), by };
        let (target, _receipt) = cx.update(|cx| terminals.open(opening, permit, cx)).expect("a terminal");
        cx.run_until_parked();
        app.wait_for_shells(cx);
        app.frame(cx);
        let agents = |cx: &mut TestAppContext| {
            let (line, _) = saved(&app, &keeps(PROTOCOL), cx).expect("a line");
            let last = line.sessions.last().unwrap().clone();
            (line.sessions.len(), last.agent, last.hand)
        };
        let name = format!("co{}", "x".repeat(62));
        assert_eq!(agents(cx), (3, name.clone(), Hand::Agent));

        app.select_tab("sh 3", cx);
        app.frame(cx);
        assert!(app.shows("terminal-yours", cx));
        assert_eq!(agents(cx), (3, name.clone(), Hand::User));

        advance(cx, 600);
        app.frame(cx);
        app.click("terminal-return", cx);
        app.frame(cx);
        assert_eq!(agents(cx), (3, name.clone(), Hand::User), "given back and no agent told yet");

        cx.update(|cx| assert_eq!(terminals.paste(&target, "x", cx), Err(TerminalError::GivenBack)));
        assert_eq!(agents(cx), (3, name, Hand::Agent));
    }

    fn begin(app: &Fixture, cx: &mut TestAppContext) -> Result<Handing, String> {
        let restart = app.window_restart(cx);
        let task = cx.update(|cx| restart.begin(&RestartFacts { keeps: keeps(PROTOCOL), ..Default::default() }, cx));
        finish(app, task, cx)
    }

    /// A second link takes the window's shells, as a new window's does; returns once the old link has heard it.
    fn take(broken: &Broken, app: &Fixture, cx: &mut TestAppContext) -> Arc<HostLink> {
        let [host] = broken.user.hosts()[..] else { panic!("one host") };
        let until = Instant::now() + Duration::from_secs(10);
        let socket = socket_of(broken, host);
        let (link, _) = HostLink::adopt(&broken.runtime(), &socket, host, until, &|| true).expect("a second link");
        app.wait_until("the shells to be taken", cx, taken);
        // The views hear of their shells' end on their own threads.
        for _ in 0..50 {
            std::thread::sleep(Duration::from_millis(10));
            advance(cx, 100);
        }
        link
    }

    fn every_tab_says_taken(app: &Fixture, cx: &mut TestAppContext) {
        for tab in TABS {
            app.select_tab(tab, cx);
            app.wait_until(tab, cx, |app, cx| app.not_started(cx) == Some(taken_lines(tab)));
        }
        assert_eq!(app.tabs(cx), TABS);
    }

    // Breaks (bug): a flash of "taken over by another program"; a slow close.
    #[gpui_kit::test]
    fn a_window_whose_shells_were_handed_over_closes_quietly(cx: &mut TestAppContext) {
        let (_guard, folder) = dir();
        let (broken, app) = two_shells(&folder, cx);
        app.wait_for_shells(cx);
        let handing = begin(&app, cx).expect("a hand-over starts");
        let kept = std::fs::read(kept_file(&folder)).expect("a kept layout");

        let _link = take(&broken, &app, cx);
        facts(&app, &keeps(PROTOCOL), cx);
        advance(cx, 5000);
        assert_eq!(app.tabs(cx), TABS);
        assert_eq!(std::fs::read(kept_file(&folder)).unwrap(), kept);
        assert!(taken(&app, cx));
        for tab in TABS {
            app.select_tab(tab, cx);
            assert_eq!(app.not_started(cx), None, "{tab}");
            assert!(cx.update(|cx| app.shell(cx)).is_some(), "{tab}: the last frame is gone");
        }

        let started = Instant::now();
        let done = cx.update(|cx| handing.done(cx));
        let answer = Rc::new(RefCell::new(None));
        let put = answer.clone();
        cx.update(|cx| cx.spawn(async move |_| *put.borrow_mut() = Some(done.await)).detach());
        app.wait_closed(cx);
        assert!(started.elapsed() < Duration::from_secs(1), "{:?}", started.elapsed());
        assert_eq!(answer.take(), Some(Done::Closed));
    }

    // Breaks (bug): terminals frozen without a word.
    #[gpui_kit::test]
    fn shells_taken_during_a_hand_over_that_failed_are_told_at_its_end(cx: &mut TestAppContext) {
        let (_guard, folder) = dir();
        let (broken, app) = two_shells(&folder, cx);
        app.wait_for_shells(cx);
        let handing = begin(&app, cx).expect("a hand-over starts");
        let _link = take(&broken, &app, cx);
        cx.update(|cx| handing.failed(cx));
        cx.run_until_parked();
        every_tab_says_taken(&app, cx);
    }

    // Breaks (bug): terminals frozen without a word.
    #[gpui_kit::test]
    fn shells_taken_after_a_hand_over_that_could_not_begin_are_told_at_once(cx: &mut TestAppContext) {
        let (_guard, folder) = dir();
        let (broken, app) = two_shells(&folder, cx);
        app.wait_for_shells(cx);
        let records = broken.user.root.join("state/simple-ide/windows");
        // The window's own record has made the folder by now.
        std::fs::remove_dir_all(&records).unwrap();
        std::fs::write(records, "in the way").unwrap();
        assert!(begin(&app, cx).is_err());
        let _link = take(&broken, &app, cx);
        every_tab_says_taken(&app, cx);
    }

    // Breaks (bug): terminals frozen without a word.
    #[gpui_kit::test]
    fn shells_taken_after_a_window_stayed_are_told_at_once(cx: &mut TestAppContext) {
        let (_guard, folder) = dir();
        let (broken, app) = two_shells(&folder, cx);
        app.wait_for_shells(cx);
        let handing = begin(&app, cx).expect("a hand-over starts");
        let done = cx.update(|cx| handing.done(cx));
        // Past the wait for the take, by the test's clock: in small steps it may outlast `finish`'s real limit.
        advance(cx, 6000);
        assert_eq!(finish(&app, done, cx), Done::Stayed { knows: false });
        let _link = take(&broken, &app, cx);
        every_tab_says_taken(&app, cx);
    }
}
