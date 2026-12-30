//! The tools for agents through the window: the agent is the bridge `simple-ide mcp` runs, fed by the test.

use std::io::{BufRead as _, BufReader, PipeWriter, Write as _, pipe};
use std::sync::mpsc::{Receiver, channel};

use ::frame::registry::Launch;
use agent_link::switch;
use contract::{Component, Opening};
use serde_json::{Value, json};

use super::*;
use crate::frame::process_init::window_only;
use crate::frame::user_facts::UserFacts;

#[cfg(unix)]
pub(crate) mod terminals;

const COMPONENTS: &[Component] =
    &[agent_tools_component::COMPONENT, file_tree_component::COMPONENT, editor_component::COMPONENT];

fn window_of(home: &Path, folder: &Path, cx: &mut TestAppContext) -> Fixture {
    window_with(COMPONENTS, home, folder, cx)
}

fn window_with(components: &'static [Component], home: &Path, folder: &Path, cx: &mut TestAppContext) -> Fixture {
    cx.executor().allow_parking();
    let launch = Launch::prepare(components, &Choices::all_on(), Arc::new(UserFacts::new(None, Some(home)))).unwrap();
    cx.update(|cx| {
        ::frame::test_support::init_prepared(cx, None, &launch);
        terminal_component::test_support::use_shell(cx, "/bin/sh");
        terminal_component::test_support::use_env(cx, &crate::temp_home::temp_home_env(home));
    });
    window_only(cx, Some(folder))
}

// Breaks (bug): a server, or a file of the window, of a part the user switched off; an unreadable file that leaves the
// part off or says nothing.
#[gpui_kit::test]
fn the_components_file_decides_whether_a_window_serves_agents(cx: &mut TestAppContext) {
    let (_home, home) = dir();
    let (_guard, folder) = dir();
    switch::set(&home.join(agent_link::FOLDER), true).unwrap();
    let mut open = |file: &str| {
        std::fs::write(workbench::components_file::path(&home), file).unwrap();
        let launch = Launch::from_file(COMPONENTS, Arc::new(UserFacts::new(None, Some(&home)))).unwrap();
        cx.executor().allow_parking();
        cx.update(|cx| ::frame::test_support::init_prepared(cx, None, &launch));
        let app = window_only(cx, Some(&folder));
        app.wait_until("folder accepted", cx, |app, cx| app.folder(cx).is_some());
        app.frame(cx);
        cx.run_until_parked();
        (servers(&home), app.notices(cx).len())
    };
    assert_eq!(open("agent-tools = off\n"), (0, 0));
    assert_eq!(open("format = 2\nagent-tools = off\n"), (1, 1));
}

/// The files of the running servers.
fn servers(home: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(home.join(agent_link::FOLDER)) else { return 0 };
    entries
        .filter(|entry| entry.as_ref().unwrap().path().extension().is_some_and(|extension| extension == "json"))
        .count()
}

struct Agent {
    to: PipeWriter,
    answers: Receiver<Value>,
}

impl Agent {
    fn start(home: &Path, within: &Path) -> Self {
        Self::start_as("codex", home, within)
    }

    fn start_as(name: &str, home: &Path, within: &Path) -> Self {
        let (input, to) = pipe().unwrap();
        let (from, mut output) = pipe().unwrap();
        let (dir, within) = (home.join(agent_link::FOLDER), within.to_path_buf());
        std::thread::spawn(move || agent_link::bridge(&dir, &within, None, input, &mut output, None));
        let (send, answers) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(from).lines().map_while(Result::ok) {
                let _ = send.send(serde_json::from_str(&line).unwrap());
            }
        });
        let mut agent = Self { to, answers };
        agent.send(
            "initialize",
            json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": name } }),
        );
        agent.answers.recv_timeout(Duration::from_secs(5)).expect("the window lets the agent in");
        agent
    }

    fn send(&mut self, method: &str, params: Value) {
        writeln!(self.to, "{}", json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params })).unwrap();
    }

    /// The text of the answer, `Err` when the tool says that it failed.
    fn call(&mut self, tool: &str, arguments: Value, app: &Fixture, cx: &mut TestAppContext) -> Result<String, String> {
        self.send("tools/call", json!({ "name": tool, "arguments": arguments }));
        let mut answer = None;
        app.wait_until(tool, cx, |_, _| {
            answer = self.answers.try_recv().ok();
            answer.is_some()
        });
        let result = &answer.unwrap()["result"];
        let text = result["content"][0]["text"].as_str().unwrap().to_string();
        if result["isError"] == true { Err(text) } else { Ok(text) }
    }
}

// Breaks (bug): the tools run before the user switched them on, the switch does not start or end them, the choice is
// forgotten, or the user does not see who is connected.
#[gpui_kit::test]
fn the_user_switches_the_tools_on_and_off(cx: &mut TestAppContext) {
    let ((_home, home), (_guard, folder)) = (dir(), dir());
    let agents = home.join(agent_link::FOLDER);
    let app = window_of(&home, &folder, cx);
    std::thread::sleep(Duration::from_millis(50));
    cx.run_until_parked();
    assert!(!agents.exists(), "switched off, nothing is written");

    app.click("agent-tools", cx);
    app.frame(cx);
    assert!(app.shows("agent-tools-box", cx) && !app.shows("copy-claude", cx));
    app.click("agent-tools-switch", cx);
    app.wait_until("the server", cx, |_, _| servers(&home) == 1);
    assert!(switch::is_on(&agents));
    app.wait_until("how to connect", cx, |app, cx| app.shows("copy-claude", cx));
    app.click("copy-claude", cx);
    let copied = cx.read_from_clipboard().and_then(|item| item.text()).unwrap();
    assert!(copied.starts_with("claude mcp add --scope user simple-ide -- ") && copied.ends_with(" mcp"), "{copied}");

    let agent = Agent::start(&home, &folder);
    app.wait_until("the mark of a connection", cx, |app, cx| app.shows("agent-connected", cx));
    drop(agent);
    app.wait_until("no mark", cx, |app, cx| !app.shows("agent-connected", cx));

    app.click("agent-tools-switch", cx);
    app.wait_until("no server", cx, |_, _| servers(&home) == 0);
    assert!(!switch::is_on(&agents));
}

// Breaks (bug): the box stays over the window while a window key takes the keyboard away, or takes it back.
#[gpui_kit::test]
fn a_window_key_closes_the_box_and_acts(cx: &mut TestAppContext) {
    const WITH_TERMINAL: &[Component] = &[agent_tools_component::COMPONENT, terminal_component::COMPONENT];
    let ((_home, home), (_guard, folder)) = (dir(), dir());
    let app = window_with(WITH_TERMINAL, &home, &folder, cx);
    app.wait_for_shells(cx);
    app.click("agent-tools", cx);
    app.frame(cx);
    assert!(app.shows("agent-tools-box", cx));

    app.keys("ctrl-~", cx);
    app.wait_for_shells(cx);
    app.frame(cx);
    assert!(!app.shows("agent-tools-box", cx));
    assert_eq!(app.active_tab(cx).as_deref(), Some("sh 2"));
    assert!(app.terminal_focused(cx));
}

// Breaks (bug): an agent gets another file or selection than the user sees, cannot show a file, or reaches a file outside
// the open folder, by its path or through a link; a closed window is still announced.
#[gpui_kit::test]
fn an_agent_sees_the_open_file_and_shows_another(cx: &mut TestAppContext) {
    let ((_home, home), (_guard, root)) = (dir(), dir());
    let folder = root.join("project");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("a.txt"), "hello\nworld\n").unwrap();
    std::fs::write(folder.join("b.txt"), "one\ntwo\n").unwrap();
    std::fs::write(root.join("secret.txt"), "secret").unwrap();
    switch::set(&home.join(agent_link::FOLDER), true).unwrap();
    let app = window_of(&home, &folder, cx);
    app.wait_until("the server", cx, |_, _| servers(&home) == 1);
    let mut agent = Agent::start(&home, &folder);

    let told: Value = serde_json::from_str(&agent.call("get_workspace", json!({}), &app, cx).unwrap()).unwrap();
    assert_eq!(told["folder"], folder.to_str().unwrap());
    let nothing: Value = serde_json::from_str(&agent.call("get_open_file", json!({}), &app, cx).unwrap()).unwrap();
    assert_eq!(nothing["path"], Value::Null);

    app.open_file(folder.join("a.txt").to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("hello\nworld\n", cx);
    app.type_key("shift-end", None, cx);
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    let shown: Value = serde_json::from_str(&agent.call("get_open_file", json!({}), &app, cx).unwrap()).unwrap();
    let selection = json!({ "start": { "line": 1, "column": 1 }, "end": { "line": 1, "column": 6 }, "text": "hello" });
    assert_eq!(shown, json!({ "path": folder.join("a.txt").to_str().unwrap(), "selection": selection }));

    agent.call("open_file", json!({ "path": "b.txt", "line": 2 }), &app, cx).unwrap();
    app.wait_for_editor_text("one\ntwo\n", cx);

    let mut outside = vec!["../none.txt".to_string(), "none/../../secret.txt".to_string(), "/none/none".to_string()];
    outside.extend(["../secret.txt".to_string(), root.join("secret.txt").to_str().unwrap().to_string()]);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.join("secret.txt"), folder.join("link.txt")).unwrap();
        outside.push("link.txt".into());
    }
    for path in outside {
        let why = agent.call("open_file", json!({ "path": path }), &app, cx).unwrap_err();
        assert!(why.contains("outside the open folder"), "{path}: {why}");
    }
    for wrong in
        [json!({}), json!({ "path": "none.txt" }), json!({ "path": "." }), json!({ "path": "b.txt", "line": 0 })]
    {
        assert!(agent.call("open_file", wrong.clone(), &app, cx).is_err(), "{wrong}");
    }

    // Another window switched the tools off.
    switch::set(&home.join(agent_link::FOLDER), false).unwrap();
    let why = agent.call("get_open_file", json!({}), &app, cx).unwrap_err();
    assert!(why.contains("switched"), "{why}");
    app.wait_until("no server", cx, |_, _| servers(&home) == 0);

    switch::set(&home.join(agent_link::FOLDER), true).unwrap();
    app.click("agent-tools", cx);
    app.wait_until("the server again", cx, |_, _| servers(&home) == 1);

    // Closing the box and opening it again shows what another window switched.
    for on in [false, true] {
        switch::set(&home.join(agent_link::FOLDER), on).unwrap();
        app.click("agent-tools", cx);
        app.click("agent-tools", cx);
        app.wait_until("the switch of the other window", cx, |_, _| servers(&home) == usize::from(on));
    }
    cx.update_window(app.window.into(), |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();
    assert_eq!(servers(&home), 0);
}

// Breaks (bug): the user types in one file, an agent shows another in its place, and the next keys are lost; or it closes
// the view in which the user compares the file with the disk.
#[gpui_kit::test]
fn an_agent_does_not_take_the_text_the_user_types_in(cx: &mut TestAppContext) {
    let ((_home, home), (_guard, folder)) = (dir(), dir());
    std::fs::write(folder.join("a.txt"), "hello\n").unwrap();
    std::fs::write(folder.join("b.txt"), "one\n").unwrap();
    switch::set(&home.join(agent_link::FOLDER), true).unwrap();
    let app = window_of(&home, &folder, cx);
    app.wait_until("the server", cx, |_, _| servers(&home) == 1);
    let mut agent = Agent::start(&home, &folder);
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.open_file(folder.join("b.txt").to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("one\n", cx);
    app.type_key("x", Some("x"), cx);
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();

    let why = agent.call("open_file", json!({ "path": "a.txt", "line": 1 }), &app, cx).unwrap_err();
    assert!(why.contains("b.txt"), "{why}");
    app.type_key("y", Some("y"), cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("xyone\n"));
    agent.call("open_file", json!({ "path": "b.txt", "line": 1 }), &app, cx).unwrap();
    app.type_key("z", Some("z"), cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("xyzone\n"));

    // The user went to another program: the file comes with the focus, not beside a tab that keeps it unseen.
    gpui_kit::VisualTestContext::from_window(app.window.into(), cx).deactivate_window();
    agent.call("open_file", json!({ "path": "a.txt" }), &app, cx).unwrap();
    app.wait_for_editor_text("hello\n", cx);
    app.type_key("w", Some("w"), cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("whello\n"));
}

// Breaks (bug): the user opened the file through a link, and it counts as another file than the one they type in.
#[cfg(unix)]
#[gpui_kit::test]
fn an_agent_opens_the_file_the_user_has_open_through_a_link(cx: &mut TestAppContext) {
    let ((_home, home), (_guard, folder)) = (dir(), dir());
    std::fs::write(folder.join("a.txt"), "one\ntwo\n").unwrap();
    std::os::unix::fs::symlink("a.txt", folder.join("link.txt")).unwrap();
    switch::set(&home.join(agent_link::FOLDER), true).unwrap();
    let app = window_of(&home, &folder, cx);
    app.wait_until("the server", cx, |_, _| servers(&home) == 1);
    let mut agent = Agent::start(&home, &folder);
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.open_file(folder.join("link.txt").to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("one\ntwo\n", cx);
    app.type_key("x", Some("x"), cx);
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    agent.call("open_file", json!({ "path": "link.txt", "line": 2 }), &app, cx).unwrap();
    assert_eq!(app.active_tab(cx).as_deref(), Some("link.txt"));
}

// Breaks (bug): the user hides the Editor while the focus is in its text, and an agent is told that they still type there.
#[gpui_kit::test]
fn an_agent_opens_a_file_when_the_user_has_hidden_the_editor(cx: &mut TestAppContext) {
    let ((_home, home), (_guard, folder)) = (dir(), dir());
    std::fs::write(folder.join("a.txt"), "hello\n").unwrap();
    std::fs::write(folder.join("b.txt"), "one\n").unwrap();
    switch::set(&home.join(agent_link::FOLDER), true).unwrap();
    let app = window_of(&home, &folder, cx);
    app.wait_until("the server", cx, |_, _| servers(&home) == 1);
    let mut agent = Agent::start(&home, &folder);
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.open_file(folder.join("b.txt").to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("one\n", cx);
    app.type_key("x", Some("x"), cx);
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    agent.call("open_file", json!({ "path": "a.txt" }), &app, cx).expect_err("precondition: the user types in b.txt");

    app.click("kind-editor", cx);
    app.frame(cx);
    assert_eq!(app.editor_icon(cx), KindState::Hidden, "precondition");
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    let open: Value = serde_json::from_str(&agent.call("get_open_file", json!({}), &app, cx).unwrap()).unwrap();
    assert_eq!(open, json!({ "path": null, "selection": null }), "a hidden Editor shows the user nothing");
    agent.call("open_file", json!({ "path": "a.txt" }), &app, cx).unwrap();
    app.wait_for_editor_text("hello\n", cx);
}

// Breaks (bug): two windows have the agent's folder open and this one does not ask, goes on asking when
// the user chose the other one, or does not take the agent when the user presses here.
#[gpui_kit::test]
fn the_user_chooses_this_window_among_several(cx: &mut TestAppContext) {
    let ((_home, home), (_guard, folder)) = (dir(), dir());
    let agents = home.join(agent_link::FOLDER);
    switch::set(&agents, true).unwrap();
    let app = window_of(&home, &folder, cx);
    app.wait_until("the server", cx, |_, _| servers(&home) == 1);
    let (tell, heard) = channel();
    let _other = agent_link::Server::start(&agents, &folder, Vec::new(), move |event| drop(tell.send(event))).unwrap();
    let ask = |app: &Fixture, cx: &mut TestAppContext| {
        let mut agent = Agent::start(&home, &folder);
        agent.send("tools/call", json!({ "name": "get_workspace", "arguments": {} }));
        app.wait_until("the question", cx, |app, cx| app.notices(cx) == ["Use this window for codex?"]);
        assert!(!app.shows("agent-connected", cx));
        agent
    };

    let _first = ask(&app, cx);
    let agent_link::Event::Choose(choice) = heard.recv_timeout(Duration::from_secs(5)).unwrap() else {
        panic!("a question")
    };
    choice.take();
    app.wait_until("no question", cx, |app, cx| app.notices(cx).is_empty());

    let second = ask(&app, cx);
    app.frame(cx);
    let button = (0..9)
        .map(|id| format!("toast-action-{id}-Use This Window"))
        .find(|id| app.shows(gpui_kit::SharedString::from(id.clone()), cx));
    app.click(gpui_kit::SharedString::from(button.expect("the button")), cx);
    app.wait_until("the connection", cx, |app, cx| app.shows("agent-connected", cx));
    let mut answer = None;
    app.wait_until("the answer", cx, |_, _| {
        answer = second.answers.try_recv().ok();
        answer.is_some()
    });
    assert_eq!(answer.unwrap()["result"]["isError"], false);
}
