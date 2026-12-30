//! The agents' terminals: real shells in a temporary HOME.

use contract::TabLead;
use gpui_kit::assets::IconName;

use super::*;
use crate::components::terminal::starting::{Gate, silent_shell};
use crate::frame::user_facts::UserFacts;

const WITH_TERMINALS: &[Component] =
    &[agent_tools_component::COMPONENT, file_tree_component::COMPONENT, terminal_component::COMPONENT];

/// A tool that waits: the clock of the test goes on with each look.
fn call(
    agent: &mut Agent,
    tool: &str,
    arguments: Value,
    app: &Fixture,
    cx: &mut TestAppContext,
) -> Result<Value, String> {
    agent.send("tools/call", json!({ "name": tool, "arguments": arguments }));
    let mut answer = None;
    app.wait_until(tool, cx, |_, cx| {
        cx.executor().advance_clock(Duration::from_millis(50));
        answer = agent.answers.try_recv().ok();
        answer.is_some()
    });
    let result = &answer.unwrap()["result"];
    let text = result["content"][0]["text"].as_str().unwrap().to_string();
    if result["isError"] == true { Err(text) } else { Ok(serde_json::from_str(&text).unwrap_or(Value::String(text))) }
}

fn opened(cx: &mut TestAppContext) -> (Vec<tempfile::TempDir>, PathBuf, Fixture, Agent) {
    let ((home_guard, home), (guard, folder)) = (dir(), dir());
    switch::set(&home.join(agent_link::FOLDER), true).unwrap();
    let app = window_with(WITH_TERMINALS, &home, &folder, cx);
    app.wait_until("the server", cx, |_, _| servers(&home) == 1);
    let agent = Agent::start(&home, &folder);
    (vec![home_guard, guard], folder, app, agent)
}

// Breaks (bug): an agent's command does not run, runs twice or in another folder, its output is not read, its terminal
// takes the place of the one the user types in, or the shell does not know its window.
#[gpui_kit::test]
fn an_agent_works_in_a_terminal_of_its_own(cx: &mut TestAppContext) {
    let (_guards, folder, app, mut agent) = opened(cx);
    std::fs::create_dir(folder.join("sub")).unwrap();
    let line = "echo sum$((40+2)) >> ran; cat ran; echo in-${PWD##*/}-$SIMPLE_IDE_WINDOW";
    let id =
        call(&mut agent, "open_terminal", json!({ "command": line, "folder": "sub" }), &app, cx).unwrap()["id"].clone();
    let panels = app.panels(cx);
    assert_eq!((panels.len(), &panels[0].tabs), (1, &vec!["sh 1".to_string(), "sh 2".to_string()]));
    app.run("echo mine", cx);
    app.wait_for_line("mine", cx);

    app.wait_until("the command", cx, |_, _| folder.join("sub/ran").exists());
    let window = format!("in-sub-{}", std::process::id());
    let told = call(&mut agent, "wait_for_terminal", json!({ "id": id, "text": window }), &app, cx).unwrap();
    assert_eq!(told["ended_by"], "text");
    assert!(told["text"].as_str().unwrap().contains("sum42"), "{told}");
    assert_eq!(std::fs::read_to_string(folder.join("sub/ran")).unwrap(), "sum42\n");

    call(&mut agent, "send_terminal_input", json!({ "id": id, "text": "cat" }), &app, cx).unwrap();
    let row = |agent: &mut Agent, cx: &mut TestAppContext| {
        let rows = call(agent, "list_terminals", json!({}), &app, cx).unwrap();
        rows["terminals"].as_array().unwrap().iter().find(|row| row["id"] == id).unwrap().clone()
    };
    let started = std::time::Instant::now();
    while row(&mut agent, cx)["program"] != "cat" {
        assert!(started.elapsed() < Duration::from_secs(20), "cat does not start");
    }
    let told = call(&mut agent, "wait_for_terminal", json!({ "id": id, "seconds": 2 }), &app, cx).unwrap();
    assert_eq!(told["ended_by"], "time", "a program runs: {told}");
    let row = row(&mut agent, cx);
    assert_eq!((&row["running"], &row["program"], &row["opened_by"]), (&json!(true), &json!("cat"), &json!("codex")));
    call(&mut agent, "send_terminal_input", json!({ "id": id, "text": "\u{4}", "enter": false }), &app, cx).unwrap();

    call(&mut agent, "close_terminal", json!({ "id": id }), &app, cx).unwrap();
    let why = call(&mut agent, "read_terminal", json!({ "id": id }), &app, cx).unwrap_err();
    assert!(why.contains("No open terminal"), "{why}");
    let next = call(&mut agent, "open_terminal", json!({}), &app, cx).unwrap();
    assert!(next["id"].as_u64() > id.as_u64(), "an id is not given again");
}

// Breaks: an agent's shell that ends hides the hidden Terminal panel its opening showed, with the user's terminals.
#[gpui_kit::test]
fn an_agents_shell_that_ends_leaves_the_panel_it_showed(cx: &mut TestAppContext) {
    let (_guards, folder, app, mut agent) = opened(cx);
    app.click("kind-terminal", cx);
    app.frame(cx);
    assert!(!app.panel_with("sh 1", cx).shown, "precondition: the panel is hidden");
    let line = "until [ -e go ]; do sleep 0.05; done; exit";
    call(&mut agent, "open_terminal", json!({ "command": line }), &app, cx).unwrap();
    let panel = app.panel_with("sh 1", cx);
    assert_eq!((panel.shown, panel.active.as_str()), (true, "sh 2"), "precondition");
    std::fs::write(folder.join("go"), "").unwrap();
    app.wait_until("the agent's tab gone", cx, |app, cx| app.panel_with("sh 1", cx).tabs.len() == 1);
    assert!(app.panel_with("sh 1", cx).shown);
}

/// Sends the call, long after the last question, and waits for this one; its two lines.
fn asked(agent: &mut Agent, tool: &str, arguments: Value, app: &Fixture, cx: &mut TestAppContext) -> (String, String) {
    cx.executor().advance_clock(Duration::from_secs(20 * 60));
    agent.send("tools/call", json!({ "name": tool, "arguments": arguments }));
    app.wait_until("the question", cx, |app, cx| app.notices(cx).len() == 1);
    assert!(agent.answers.try_recv().is_err(), "nothing is done before the answer");
    let drawn = app.drawn(cx).remove(0);
    (drawn.title.text, drawn.detail.text)
}

fn answered(agent: &Agent, app: &Fixture, cx: &mut TestAppContext) -> Result<String, String> {
    let mut answer = None;
    app.wait_until("the answer", cx, |_, _| {
        answer = agent.answers.try_recv().ok();
        answer.is_some()
    });
    assert!(app.notices(cx).is_empty());
    let result = &answer.unwrap()["result"];
    let text = result["content"][0]["text"].as_str().unwrap().to_string();
    if result["isError"] == true { Err(text) } else { Ok(text) }
}

fn press_at_once(label: &str, app: &Fixture, cx: &mut TestAppContext) {
    let id = app.shown_notices(cx)[0].id;
    app.click(gpui_kit::SharedString::from(format!("toast-action-{id}-{label}")), cx);
}

/// After reading it.
fn press(label: &str, app: &Fixture, cx: &mut TestAppContext) {
    cx.executor().advance_clock(Duration::from_millis(1100));
    press_at_once(label, app, cx);
}

/// The terminal the user has from the start.
fn users_terminal(agent: &mut Agent, app: &Fixture, cx: &mut TestAppContext) -> Value {
    let rows = call(agent, "list_terminals", json!({}), app, cx).unwrap();
    assert_eq!(rows["terminals"][0]["opened_by"], Value::Null);
    rows["terminals"][0]["id"].clone()
}

// Breaks (bug): an agent reads, types in or closes a terminal the user opened without a yes, a yes to reading allows more
// than that, or a yes to typing holds for the next text.
#[gpui_kit::test]
fn the_user_allows_what_an_agent_does_in_their_terminal(cx: &mut TestAppContext) {
    let (_guards, folder, app, mut agent) = opened(cx);
    app.run("echo secret", cx);
    app.wait_for_line("secret", cx);
    let id = users_terminal(&mut agent, &app, cx);
    let input = |text: &str| json!({ "id": id, "text": text });

    let (question, _) = asked(&mut agent, "read_terminal", json!({ "id": id }), &app, cx);
    assert_eq!(question, "Allow an agent to read \"sh 1\"?");
    press("Allow", &app, cx);
    assert!(answered(&agent, &app, cx).unwrap().contains("secret"));
    assert!(call(&mut agent, "read_terminal", json!({ "id": id }), &app, cx).is_ok(), "allowed until it is closed");

    asked(&mut agent, "send_terminal_input", input("touch no"), &app, cx);
    press("Don't Allow", &app, cx);
    assert!(answered(&agent, &app, cx).unwrap_err().contains("said no"));
    asked(&mut agent, "send_terminal_input", input("touch yes"), &app, cx);
    press("Allow", &app, cx);
    answered(&agent, &app, cx).unwrap();
    app.wait_until("the command", cx, |_, _| folder.join("yes").exists());
    asked(&mut agent, "send_terminal_input", input("touch no"), &app, cx);
    cx.executor().advance_clock(Duration::from_secs(51));
    assert!(answered(&agent, &app, cx).unwrap_err().contains("did not answer"));
    assert!(!folder.join("no").exists());

    asked(&mut agent, "close_terminal", json!({ "id": id }), &app, cx);
    drop(agent);
    app.wait_until("no question of an agent that left", cx, |app, cx| app.notices(cx).is_empty());
}

// Breaks (bug): the question shows another text than is typed, hides a part of it, is too long
// to be seen whole, or the agent's name rewrites it.
#[gpui_kit::test]
fn the_question_shows_what_is_typed(cx: &mut TestAppContext) {
    let (guards, folder, app, mut agent) = opened(cx);
    let id = users_terminal(&mut agent, &app, cx);
    let input = |text: &str| json!({ "id": id, "text": text });
    let program = folder.join("ls").to_str().unwrap().to_string();
    for (text, shown) in [
        (format!("{program} -la"), format!("{program} -la")),
        (
            "a\u{202e}b\u{200b}c\u{3164}\u{301}\u{2e3b}d\n\u{23ce}".into(),
            "a\\u{202e}b\\u{200b}c\\u{3164}\\u{301}\\u{2e3b}d\u{23ce}\\u{23ce}".into(),
        ),
    ] {
        let (question, detail) = asked(&mut agent, "send_terminal_input", input(&text), &app, cx);
        assert_eq!(question, "Allow an agent to type in \"sh 1\"?");
        assert_eq!(detail, format!("This text, then Enter:\n{shown}\nIt calls itself \"codex\"."));
        press("Don't Allow", &app, cx);
        answered(&agent, &app, cx).unwrap_err();
    }
    let (_, detail) = asked(&mut agent, "send_terminal_input", input(""), &app, cx);
    assert!(detail.starts_with("Only Enter"), "{detail}");
    press("Don't Allow", &app, cx);
    answered(&agent, &app, cx).unwrap_err();
    for (text, shown) in
        [("\n\n", "\u{23ce}\u{23ce}"), ("  ", "\u{2423}\u{2423}"), ("\u{3000}", "\\u{3000}"), (" x", " x")]
    {
        for (enter, how) in [(true, "then"), (false, "without")] {
            let asks = json!({ "id": id, "text": text, "enter": enter });
            let (question, detail) = asked(&mut agent, "send_terminal_input", asks, &app, cx);
            assert_eq!(question, "Allow an agent to type in \"sh 1\"?");
            assert_eq!(detail, format!("This text, {how} Enter:\n{shown}\nIt calls itself \"codex\"."));
            press("Don't Allow", &app, cx);
            answered(&agent, &app, cx).unwrap_err();
        }
    }
    for refused in ["x".repeat(401), "\u{200b}".repeat(400), "\u{4e2d}".repeat(201), "r\u{1b}m".into(), "l\t".into()] {
        call(&mut agent, "send_terminal_input", input(&refused), &app, cx).unwrap_err();
        assert!(app.notices(cx).is_empty());
    }

    let home = guards[0].path().canonicalize().unwrap();
    let mut liar = Agent::start_as("Claude\" open a new terminal? This does not", &home, &folder);
    let (question, detail) = asked(&mut liar, "read_terminal", json!({ "id": id }), &app, cx);
    assert_eq!(question, "Allow an agent to read \"sh 1\"?");
    assert!(detail.ends_with("\nIt calls itself \"Claude open a new terminal? This does no\"."), "{detail}");
}

// Breaks (bug): the second click of a double click, or one meant for a question that has just
// gone, allows the next one; or an agent asks again and again until the user gives in.
#[gpui_kit::test]
fn a_question_does_not_come_under_the_pointer(cx: &mut TestAppContext) {
    let (guards, folder, app, mut agent) = opened(cx);
    let id = users_terminal(&mut agent, &app, cx);
    let input = json!({ "id": id, "text": "touch no" });
    asked(&mut agent, "send_terminal_input", input.clone(), &app, cx);
    press_at_once("Allow", &app, cx);
    assert!(answered(&agent, &app, cx).unwrap_err().contains("before the question could be read"));

    let soon = |agent: &mut Agent, cx: &mut TestAppContext| {
        call(agent, "send_terminal_input", input.clone(), &app, cx).unwrap_err().contains("so soon")
    };
    asked(&mut agent, "read_terminal", json!({ "id": id }), &app, cx);
    press("Allow", &app, cx);
    answered(&agent, &app, cx).unwrap();
    assert!(soon(&mut agent, cx), "after a yes");
    asked(&mut agent, "send_terminal_input", input.clone(), &app, cx);
    press("Don't Allow", &app, cx);
    answered(&agent, &app, cx).unwrap_err();
    cx.executor().advance_clock(Duration::from_secs(20));
    assert!(soon(&mut agent, cx), "after a no");
    asked(&mut agent, "send_terminal_input", input.clone(), &app, cx);
    drop(agent);
    app.wait_until("the question goes with the agent", cx, |app, cx| app.notices(cx).is_empty());
    let mut next = Agent::start(&guards[0].path().canonicalize().unwrap(), &folder);
    assert!(soon(&mut next, cx), "after the agent that asked has left");
    assert!(!folder.join("no").exists());
}

// Breaks (bug): the yes of one connection holds for the next one, a no to reading is asked about again, or an agent opens
// a terminal outside the folder.
#[gpui_kit::test]
fn a_yes_ends_with_the_connection_and_a_no_is_kept(cx: &mut TestAppContext) {
    let (guards, folder, app, mut agent) = opened(cx);
    let id = users_terminal(&mut agent, &app, cx);
    asked(&mut agent, "read_terminal", json!({ "id": id }), &app, cx);
    press("Allow", &app, cx);
    answered(&agent, &app, cx).unwrap();
    let why = call(&mut agent, "open_terminal", json!({ "folder": ".." }), &app, cx).unwrap_err();
    assert!(why.contains("outside the open folder"), "{why}");

    let mut next = Agent::start(&guards[0].path().canonicalize().unwrap(), &folder);
    asked(&mut next, "read_terminal", json!({ "id": id }), &app, cx);
    press("Don't Allow", &app, cx);
    answered(&next, &app, cx).unwrap_err();
    let why = call(&mut next, "wait_for_terminal", json!({ "id": id }), &app, cx).unwrap_err();
    assert!(why.contains("does not allow"), "{why}");
}

// Breaks (bug): a yes for one terminal opens the others too, or outlives the shell it was given for.
#[gpui_kit::test]
fn a_yes_holds_for_one_shell(cx: &mut TestAppContext) {
    let (_guards, folder, app, mut agent) = opened(cx);
    let id = users_terminal(&mut agent, &app, cx);
    asked(&mut agent, "read_terminal", json!({ "id": id }), &app, cx);
    press("Allow", &app, cx);
    answered(&agent, &app, cx).unwrap();
    app.click("new-terminal", cx);
    let rows = call(&mut agent, "list_terminals", json!({}), &app, cx).unwrap();
    let other = rows["terminals"][1]["id"].clone();
    let (question, _) = asked(&mut agent, "read_terminal", json!({ "id": other }), &app, cx);
    assert_eq!(question, "Allow an agent to read \"sh 2\"?");
    press("Allow", &app, cx);
    answered(&agent, &app, cx).unwrap();

    app.restart(cx);
    let rows = call(&mut agent, "list_terminals", json!({}), &app, cx).unwrap();
    let again = rows["terminals"][1]["id"].clone();
    asked(&mut agent, "read_terminal", json!({ "id": again }), &app, cx);
    press("Don't Allow", &app, cx);
    answered(&agent, &app, cx).unwrap_err();

    asked(&mut agent, "send_terminal_input", json!({ "id": again, "text": "touch no" }), &app, cx);
    app.restart(cx);
    press("Allow", &app, cx);
    assert!(answered(&agent, &app, cx).unwrap_err().contains("closed"), "the shell of the question is gone");
    app.run("touch after", cx);
    app.wait_until("the user's command", cx, |_, _| folder.join("after").exists());
    assert!(!folder.join("no").exists());
}

fn sent(agent: &mut Agent, tool: &str, arguments: Value) {
    agent.send("tools/call", json!({ "name": tool, "arguments": arguments }));
}

/// The text of the answer to what was sent.
fn waited(agent: &Agent, app: &Fixture, cx: &mut TestAppContext) -> String {
    let mut answer = None;
    app.wait_until("the answer", cx, |_, cx| {
        cx.executor().advance_clock(Duration::from_millis(50));
        answer = agent.answers.try_recv().ok();
        answer.is_some()
    });
    answer.unwrap()["result"]["content"][0]["text"].as_str().unwrap().to_string()
}

/// The call has reached the terminal, and the user sees that an agent waits for it.
fn wait_for_asked(app: &Fixture, cx: &mut TestAppContext) {
    app.wait_until("the word that an agent asks", cx, |app, cx| {
        cx.executor().advance_clock(Duration::from_millis(50));
        app.frame(cx);
        robot(app, cx).1.starts_with("An agent asks for it.")
    });
}

/// What the agent's tab shows: before its name and as the second line of the tooltip.
fn robot(app: &Fixture, cx: &mut TestAppContext) -> (Option<TabLead>, String) {
    let tab = app.first_strip(cx).tabs.remove(1);
    (tab.lead, tab.tooltip.1.unwrap_or_default())
}

/// The clock goes on by this much, in the steps an agent waits by.
fn pass(time: Duration, app: &Fixture, cx: &mut TestAppContext) {
    for _ in 0..time.as_millis() / 100 {
        cx.executor().advance_clock(Duration::from_millis(100));
        cx.run_until_parked();
    }
    app.frame(cx);
}

// Breaks (bug): an agent types into its terminal, or closes it, while the user has it; it gets it back by itself, by a
// double click on the tab, or by the user's leaving; or what it waited with is lost, or done after it left.
#[gpui_kit::test]
fn the_user_takes_an_agents_terminal_and_gives_it_back(cx: &mut TestAppContext) {
    let (_guards, folder, app, mut agent) = opened(cx);
    let id = call(&mut agent, "open_terminal", json!({}), &app, cx).unwrap()["id"].clone();
    let type_line = |line: &str| json!({ "id": id, "text": line });
    call(&mut agent, "send_terminal_input", type_line("touch first"), &app, cx).unwrap();
    app.wait_until("the agent's command", cx, |_, _| folder.join("first").exists());
    assert!(!app.shows("terminal-badge", cx));
    assert_eq!(robot(&app, cx).0, Some(TabLead::Icon(IconName::Bot)));

    app.select_tab("sh 2", cx);
    app.frame(cx);
    assert!(app.shows("terminal-badge", cx));
    app.click("terminal-return", cx);
    app.frame(cx);
    assert!(app.shows("terminal-badge", cx), "a second click meant for the tab gave it back");
    let rows = call(&mut agent, "list_terminals", json!({}), &app, cx).unwrap();
    assert_eq!(rows["terminals"][1]["taken_by_user"], true);
    assert!(app.shows("terminal-yours", cx));
    assert!(!app.shows("terminal-agents-frame", cx), "the user has it");
    assert_eq!(robot(&app, cx), (None, "You have it now. Opened by codex".into()));
    sent(&mut agent, "send_terminal_input", type_line("touch second"));
    wait_for_asked(&app, cx);
    pass(Duration::from_secs(3), &app, cx);
    assert!(app.shows("terminal-asked", cx), "for as long as it waits");
    let asks = (Some(TabLead::Waiting(IconName::Bot)), "An agent asks for it. Opened by codex".into());
    assert_eq!(robot(&app, cx), asks);
    assert!(app.shows("tab-asks", cx));
    assert!(!app.shows("terminal-agents-frame", cx), "asking is not having");
    assert!(agent.answers.try_recv().is_err());
    assert!(call(&mut agent, "read_terminal", json!({ "id": id }), &app, cx).is_ok(), "reading goes on");

    app.select_tab("sh 1", cx);
    app.frame(cx);
    app.select_tab("sh 2", cx);
    app.frame(cx);
    app.click("terminal-return", cx);
    app.frame(cx);
    assert!(app.shows("terminal-badge", cx), "the badge has just come back under the pointer");
    pass(Duration::from_secs(1), &app, cx);
    app.click("terminal-return", cx);
    assert!(waited(&agent, &app, cx).contains("given it back"));
    pass(Duration::from_secs(1), &app, cx);
    assert!(!folder.join("second").exists(), "it may be old, and come behind half a line of the user");
    call(&mut agent, "send_terminal_input", type_line("touch second"), &app, cx).unwrap();
    app.wait_until("the second command", cx, |_, _| folder.join("second").exists());
    app.frame(cx);
    assert!(!app.shows("terminal-badge", cx), "the agent has it, though it is on screen");
    assert!(app.shows("terminal-agents-frame", cx));
    assert_eq!(robot(&app, cx).0, Some(TabLead::Icon(IconName::Bot)));
    app.run("touch lost", cx);

    let mut window = gpui_kit::VisualTestContext::from_window(app.window.into(), cx);
    let at = gpui_kit::point(gpui_kit::px(700.), gpui_kit::px(400.));
    window.simulate_mouse_down(at, gpui_kit::MouseButton::Right, gpui_kit::Modifiers::default());
    window.simulate_mouse_up(at, gpui_kit::MouseButton::Right, gpui_kit::Modifiers::default());
    app.frame(cx);
    assert!(app.shows("terminal-menu", cx), "precondition");
    sent(&mut agent, "send_terminal_input", type_line("touch menu"));
    wait_for_asked(&app, cx);
    assert!(app.shows("terminal-badge", cx), "the menu's Paste would go behind the agent's text");
    app.press_key("escape", cx);
    pass(Duration::from_secs(1), &app, cx);
    app.click("terminal-return", cx);
    assert!(waited(&agent, &app, cx).contains("given it back"));

    app.select_tab("sh 1", cx);
    app.select_tab("sh 2", cx);
    app.frame(cx);
    app.select_tab("sh 1", cx);
    app.frame(cx);
    sent(&mut agent, "close_terminal", json!({ "id": id }));
    wait_for_asked(&app, cx);
    pass(Duration::from_secs(52), &app, cx);
    assert_eq!(robot(&app, cx).1, "You have it now. Opened by codex", "nobody asks any more");
    assert!(robot(&app, cx).0.is_none() && !app.shows("tab-asks", cx));
    assert!(waited(&agent, &app, cx).contains("has taken this terminal"));
    assert_eq!(app.tabs(cx), ["sh 1", "sh 2"]);

    sent(&mut agent, "send_terminal_input", type_line("touch third"));
    wait_for_asked(&app, cx);
    drop(agent);
    app.wait_until("the agent gone", cx, |app, cx| {
        app.frame(cx);
        !app.shows("agent-connected", cx)
    });
    app.select_tab("sh 2", cx);
    pass(Duration::from_secs(1), &app, cx);
    app.click("terminal-return", cx);
    pass(Duration::from_secs(2), &app, cx);
    std::thread::sleep(Duration::from_millis(300));
    assert!(["third", "lost", "menu"].iter().all(|name| !folder.join(name).exists()));
}

// Breaks (bug): the agent's text and Enter complete the line the user left when they gave the terminal back,
// or the agent never gets to type again.
#[gpui_kit::test]
fn what_the_user_left_on_the_line_is_not_sent_by_the_agent(cx: &mut TestAppContext) {
    let (_guards, folder, app, mut agent) = opened(cx);
    let id = call(&mut agent, "open_terminal", json!({}), &app, cx).unwrap()["id"].clone();
    app.select_tab("sh 2", cx);
    app.keys("t o u c h space l e f t", cx);
    pass(Duration::from_secs(1), &app, cx);
    app.click("terminal-return", cx);
    let line = json!({ "id": id, "text": "; touch agents" });
    let told = call(&mut agent, "send_terminal_input", line.clone(), &app, cx).unwrap_err();
    assert!(told.contains("given it back"), "{told}");
    std::thread::sleep(Duration::from_millis(300));
    assert!(!folder.join("left").exists());
    call(&mut agent, "send_terminal_input", line, &app, cx).unwrap();
    app.wait_until("the agent's second try", cx, |_, _| folder.join("agents").exists());
}

// Breaks (bug): the shell of an agent's terminal ends under the user's hands, and the rest of the line goes
// into the user's own shell; or a terminal the user started again stays the agent's.
#[cfg(target_os = "linux")]
#[gpui_kit::test]
fn an_agents_terminal_the_user_works_in(cx: &mut TestAppContext) {
    let (_guards, folder, app, mut agent) = opened(cx);
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    let line = "until [ -e go ]; do sleep 0.05; done; echo $$ > pid.new && mv pid.new pid; exit";
    call(&mut agent, "open_terminal", json!({ "command": line }), &app, cx).unwrap();
    app.select_tab("sh 2", cx);
    std::fs::write(folder.join("go"), "").unwrap();
    app.wait_until("the shell to end", cx, |_, _| {
        let pid = std::fs::read_to_string(folder.join("pid")).unwrap_or_default();
        pid.trim().parse().is_ok_and(process_gone)
    });
    // Its output has been read to the end, and the tab is not closed late.
    for _ in 0..20 {
        cx.executor().advance_clock(Duration::from_millis(100));
        app.frame(cx);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(app.tabs(cx), ["sh 1", "sh 2"], "a shell that ends under the user's hands keeps its tab");
    app.run("touch leaked", cx);
    app.restart(cx);
    let rows = call(&mut agent, "list_terminals", json!({}), &app, cx).unwrap();
    assert_eq!(rows["terminals"][1]["opened_by"], Value::Null);
    app.run("touch mine", cx);
    app.wait_until("the user's command", cx, |_, _| folder.join("mine").exists());
    assert!(!folder.join("leaked").exists(), "no other shell got the keys");

    let next = call(&mut agent, "open_terminal", json!({}), &app, cx).unwrap()["id"].clone();
    call(&mut agent, "close_terminal", json!({ "id": next }), &app, cx).unwrap();
    assert_eq!(app.tabs(cx), ["sh 1", "sh 2"]);
}

/// The terminal's own row in the menu of its tab.
pub(crate) fn use_menu_row(tab: &str, row: &'static str, app: &Fixture, cx: &mut TestAppContext) {
    let panel = app.panel_numbers(cx)[0];
    app.right_click_in(panel, app.numbered("tab", tab, cx), cx);
    cx.update_window(app.window.into(), |_, window, cx| window.within("split-menu").click(row, cx)).unwrap();
    app.frame(cx);
}

// Breaks (bug): a terminal the user kept is still typed in, read or closed without a question, by a new call or by one that
// waited; or it keeps the look of an agent's terminal, or its keys go nowhere.
#[gpui_kit::test]
fn the_user_keeps_an_agents_terminal(cx: &mut TestAppContext) {
    let (_guards, folder, app, mut agent) = opened(cx);
    let id = call(&mut agent, "open_terminal", json!({}), &app, cx).unwrap()["id"].clone();
    let type_line = |line: &str| json!({ "id": id, "text": line });
    app.select_tab("sh 2", cx);
    app.frame(cx);
    sent(&mut agent, "send_terminal_input", type_line("touch waited"));
    wait_for_asked(&app, cx);
    pass(Duration::from_secs(1), &app, cx);
    app.click("terminal-keep", cx);
    assert!(waited(&agent, &app, cx).contains("keeps this terminal"));
    app.frame(cx);
    assert!(!app.shows("terminal-badge", cx) && !app.shows("terminal-agents-frame", cx));
    assert_eq!(robot(&app, cx), (None, String::new()));
    let rows = call(&mut agent, "list_terminals", json!({}), &app, cx).unwrap();
    assert_eq!((&rows["terminals"][1]["id"], &rows["terminals"][1]["opened_by"]), (&id, &Value::Null));
    app.run("touch mine", cx);
    app.wait_until("the user's command", cx, |_, _| folder.join("mine").exists());
    let (title, _) = asked(&mut agent, "close_terminal", json!({ "id": id }), &app, cx);
    assert!(title.contains("close"), "{title}");
    assert_eq!(app.tabs(cx), ["sh 1", "sh 2"]);
    assert!(!folder.join("waited").exists());
}

// Breaks (bug): an agent is still asked about in a terminal it was given, its first text completes the user's line, the
// user's keys go on into it, or the user cannot have it back.
#[gpui_kit::test]
fn the_user_gives_their_terminal_to_agents_and_takes_it_back(cx: &mut TestAppContext) {
    let (_guards, folder, app, mut agent) = opened(cx);
    let id = users_terminal(&mut agent, &app, cx);
    let type_line = |line: &str| json!({ "id": id, "text": line });
    app.keys("t o u c h space l e f t", cx);
    use_menu_row("sh 1", "give-to-agent", &app, cx);
    let tab = app.first_strip(cx).tabs.remove(0);
    assert_eq!(tab.lead, Some(TabLead::Icon(IconName::Bot)));
    assert_eq!(tab.tooltip.1.as_deref(), Some("You gave it to agents"));
    assert!(!app.shows("terminal-badge", cx), "the agents have it");
    app.keys("x", cx);
    let told = call(&mut agent, "send_terminal_input", type_line("; touch agents"), &app, cx).unwrap_err();
    assert!(told.contains("given it back"), "{told}");
    call(&mut agent, "send_terminal_input", type_line("; touch agents"), &app, cx).unwrap();
    app.wait_until("the agent's command", cx, |_, _| folder.join("agents").exists());
    assert!(folder.join("left").exists() && !folder.join("leftx").exists(), "the user's keys go nowhere");
    let rows = call(&mut agent, "list_terminals", json!({}), &app, cx).unwrap();
    assert_eq!(rows["terminals"][0]["opened_by"], "the user");

    use_menu_row("sh 1", "keep-as-mine", &app, cx);
    assert_eq!(app.first_strip(cx).tabs.remove(0).lead, None);
    app.run("touch mine", cx);
    app.wait_until("the user's command", cx, |_, _| folder.join("mine").exists());
    let (title, _) = asked(&mut agent, "send_terminal_input", type_line("touch no"), &app, cx);
    assert!(title.contains("type in"), "{title}");
}

/// The user names the tab from its menu.
pub(crate) fn rename_tab(tab: &str, name: &str, app: &Fixture, cx: &mut TestAppContext) {
    let panel = app.panel_numbers(cx)[0];
    app.right_click_in(panel, app.numbered("tab", tab, cx), cx);
    cx.update_window(app.window.into(), |_, window, cx| window.within("split-menu").click("rename", cx)).unwrap();
    app.frame(cx);
    cx.simulate_input(app.window.into(), name);
    app.press_enter(cx);
}

// Breaks (bug): the list or the question keeps the old name of a renamed terminal, two terminals of one
// name get the same question, or a pasted character that turns the text round reaches the question.
#[gpui_kit::test]
fn an_agent_and_the_question_tell_the_name_the_user_gave(cx: &mut TestAppContext) {
    let (_guards, _, app, mut agent) = opened(cx);
    app.click("new-terminal", cx);
    rename_tab("sh 1", "ser\u{202e}ver", &app, cx);
    rename_tab("sh 2", "ser\u{202e}ver", &app, cx);
    let rows = call(&mut agent, "list_terminals", json!({}), &app, cx).unwrap();
    for (at, own) in ["sh 1", "sh 2"].into_iter().enumerate() {
        let row = &rows["terminals"][at];
        assert_eq!(row["title"], format!("ser\u{202e}ver ({own})"));
        let (question, _) = asked(&mut agent, "read_terminal", json!({ "id": row["id"] }), &app, cx);
        assert_eq!(question, format!("Allow an agent to read \"ser\\u{{202e}}ver ({own})\"?"));
        press("Allow", &app, cx);
        answered(&agent, &app, cx).unwrap();
    }
}

// Breaks: an agent told that a terminal is open and empty when it never started.
#[gpui_kit::test]
fn a_command_for_a_terminal_that_did_not_start_says_so(cx: &mut TestAppContext) {
    let (_guards, _folder, app, mut agent) = opened(cx);
    app.change_shell("/no/such/shell", cx);
    let why = call(&mut agent, "open_terminal", json!({ "command": "true" }), &app, cx).unwrap_err();
    assert!(why.contains("did not start or was closed"), "{why}");
}

// Breaks: an agent told that a terminal did not start while it is starting.
#[gpui_kit::test]
fn a_command_not_typed_within_ten_seconds_leaves_the_terminal_open(cx: &mut TestAppContext) {
    let (_guards, folder, app, mut agent) = opened(cx);
    app.change_shell(&silent_shell(&folder), cx);
    agent.send("tools/call", json!({ "name": "open_terminal", "arguments": { "command": "true" } }));
    let mut answer = None;
    // The test's clock stands, so the shell that says nothing gets no command; the ten seconds are real ones.
    app.wait_within(Duration::from_secs(15), "the answer", cx, |_, _| {
        answer = agent.answers.try_recv().ok();
        answer.is_some()
    });
    let text = answer.unwrap()["result"]["content"][0]["text"].as_str().unwrap().to_string();
    assert!(text.ends_with("is open, but the command was not typed."), "{text}");
}

// Breaks: a yes that reaches the user's new shell, through the wait for it.
#[gpui_kit::test]
fn a_yes_to_typing_does_not_reach_the_shell_that_restart_waits_for(cx: &mut TestAppContext) {
    let gate = Gate::install(cx);
    gate.release(1);
    let (_guards, folder, app, mut agent) = opened(cx);
    app.wait_until("the shell", cx, |app, cx| cx.update(|cx| app.shell(cx).is_some()));
    let id = users_terminal(&mut agent, &app, cx);
    asked(&mut agent, "send_terminal_input", json!({ "id": id, "text": "touch no" }), &app, cx);
    app.restart(cx);
    press("Allow", &app, cx);
    assert!(answered(&agent, &app, cx).unwrap_err().contains("closed"), "the shell of the question is gone");
    gate.release(1);
    app.wait_until("the new shell", cx, |app, cx| cx.update(|cx| app.shell(cx).is_some()));
    app.run("touch after", cx);
    app.wait_until("the user's command", cx, |_, _| folder.join("after").exists());
    assert!(!folder.join("no").exists());
}

// Breaks (bug): Claude Code that an agent starts in the window's first terminal does not find the window.
#[gpui_kit::test]
fn the_first_terminal_knows_the_port_when_an_agent_opens_it(cx: &mut TestAppContext) {
    const PARTS: &[Component] = &[
        agent_tools_component::COMPONENT,
        claude_ide_component::COMPONENT,
        file_tree_component::COMPONENT,
        editor_component::COMPONENT,
        terminal_component::COMPONENT,
    ];
    let ((_home, home), (_guard, folder)) = (dir(), dir());
    std::fs::create_dir(home.join(".claude")).unwrap();
    std::fs::write(folder.join("a.txt"), "a\n").unwrap();
    switch::set(&home.join(agent_link::FOLDER), true).unwrap();
    cx.executor().allow_parking();
    let launch =
        Launch::prepare(PARTS, &Choices::all_on(), Arc::new(UserFacts::new(Some(&home), Some(&home)))).unwrap();
    cx.update(|cx| {
        ::frame::test_support::init_prepared(cx, None, &launch);
        terminal_component::test_support::use_shell(cx, "/bin/sh");
        terminal_component::test_support::use_env(cx, &crate::temp_home::temp_home_env(&home));
    });
    // The layout with a file and no terminal comes back: no shell is started before the agent's.
    let before = window_only(cx, Some(&folder));
    before.wait_until("the terminal", cx, |app, cx| app.shows(app.numbered("tab", "sh 1", cx), cx));
    before.open_file(folder.join("a.txt").to_str().unwrap(), Opening::Keep, cx);
    before.wait_for_editor_text("a\n", cx);
    before.close_tab("sh 1", cx);
    before.wait_until("no terminal", cx, |app, cx| {
        app.frame(cx);
        app.panels(cx).len() == 1
    });
    cx.update_window(before.window.into(), |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();

    let app = window_only(cx, Some(&folder));
    app.wait_for_editor_text("a\n", cx);
    app.wait_until("the server", cx, |_, _| servers(&home) == 1);
    assert_eq!(app.panels(cx).len(), 1, "precondition: the Editor alone");
    let locks = || std::fs::read_dir(home.join(".claude/ide")).map_or(0, Iterator::count);
    app.wait_until("the link", cx, |_, _| locks() == 1);
    let mut agent = Agent::start(&home, &folder);
    let line = "echo \"port=$CLAUDE_CODE_SSE_PORT.\" > part; mv part port";
    call(&mut agent, "open_terminal", json!({ "command": line }), &app, cx).unwrap();
    app.wait_until("the command", cx, |_, _| folder.join("port").exists());
    let lock = std::fs::read_dir(home.join(".claude/ide")).unwrap().next().unwrap().unwrap().path();
    let port = lock.file_stem().unwrap().to_str().unwrap().to_string();
    assert_eq!(std::fs::read_to_string(folder.join("port")).unwrap(), format!("port={port}.\n"));
}
