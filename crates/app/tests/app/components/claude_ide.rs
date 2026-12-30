//! The link with Claude Code's `/ide` through the window: Claude Code's side is a plain WebSocket client.

use std::net::TcpStream;

use ::frame::registry::Launch;
use contract::Opening;
use serde_json::{Value, json};
use tungstenite::client::IntoClientRequest as _;
use tungstenite::{Message, WebSocket};

use super::*;
use crate::frame::process_init::window_only;
use crate::frame::user_facts::UserFacts;

const COMPONENTS: &[contract::Component] =
    &[claude_ide_component::COMPONENT, file_tree_component::COMPONENT, editor_component::COMPONENT];
const WITH_TERMINALS: &[contract::Component] =
    &[claude_ide_component::COMPONENT, file_tree_component::COMPONENT, terminal_component::COMPONENT];

mod change;
#[cfg(unix)]
mod restart;

fn window_of(home: &Path, folder: &Path, cx: &mut TestAppContext) -> Fixture {
    window_with(COMPONENTS, home, folder, cx)
}

fn window_with(
    components: &'static [contract::Component],
    home: &Path,
    folder: &Path,
    cx: &mut TestAppContext,
) -> Fixture {
    window_at(components, home, None, Some(folder), cx)
}

/// `window_with` that keeps the project's state between launches: it has the app's own folder.
fn window_keeping(
    components: &'static [contract::Component],
    home: &Path,
    folder: &Path,
    cx: &mut TestAppContext,
) -> Fixture {
    window_at(components, home, Some(&home.join(".simple-ide")), Some(folder), cx)
}

/// A window without a folder, launched as the components `file` in `app_home` has it.
#[cfg(unix)]
fn window_from_file(home: &Path, app_home: &Path, file: &str, cx: &mut TestAppContext) -> Fixture {
    std::fs::write(workbench::components_file::path(app_home), file).unwrap();
    let launch = Launch::from_file(WITH_TERMINALS, Arc::new(UserFacts::new(Some(home), Some(app_home)))).unwrap();
    opened(&launch, home, None, cx)
}

fn window_at(
    components: &'static [contract::Component],
    home: &Path,
    app_home: Option<&Path>,
    folder: Option<&Path>,
    cx: &mut TestAppContext,
) -> Fixture {
    let launch = Launch::prepare(components, &Choices::all_on(), Arc::new(UserFacts::new(Some(home), app_home))).unwrap();
    opened(&launch, home, folder, cx)
}

fn opened(launch: &Launch, home: &Path, folder: Option<&Path>, cx: &mut TestAppContext) -> Fixture {
    cx.executor().allow_parking();
    cx.update(|cx| {
        ::frame::test_support::init_prepared(cx, None, launch);
        terminal_component::test_support::use_shell(cx, "/bin/sh");
        terminal_component::test_support::use_env(cx, &crate::temp_home::temp_home_env(home));
    });
    window_only(cx, folder)
}

/// The lock files; none while there is no folder for them.
fn locks(home: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(home.join(".claude").join("ide")) else { return Vec::new() };
    entries.map(|entry| entry.unwrap().path()).collect()
}

/// Claude Code after the user chose the window in `/ide`.
fn connect(lock: &Path) -> WebSocket<TcpStream> {
    connect_as(1, lock)
}

/// The same, from the process `pid`.
fn connect_as(pid: u32, lock: &Path) -> WebSocket<TcpStream> {
    let port: u16 = lock.file_stem().unwrap().to_str().unwrap().parse().unwrap();
    let content: Value = serde_json::from_slice(&std::fs::read(lock).unwrap()).unwrap();
    let stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut request = format!("ws://127.0.0.1:{port}").into_client_request().unwrap();
    let token = content["authToken"].as_str().unwrap().parse().unwrap();
    request.headers_mut().insert("X-Claude-Code-Ide-Authorization", token);
    let (mut client, _) = tungstenite::client(request, stream).unwrap();
    send(&mut client, json!({ "jsonrpc": "2.0", "method": "ide_connected", "params": { "pid": pid } }));
    client
}

fn send(client: &mut WebSocket<TcpStream>, message: Value) {
    client.send(Message::text(message.to_string())).unwrap();
}

/// Reads until the chat's context holds `text` of the file `name`.
fn expect(client: &mut WebSocket<TcpStream>, name: &str, text: &str) {
    loop {
        let message: Value = serde_json::from_str(client.read().expect(name).to_text().unwrap()).unwrap();
        let params = &message["params"];
        if params["filePath"].as_str().is_some_and(|path| path.ends_with(name)) && params["text"] == text {
            return;
        }
    }
}

// Breaks (bug): `/ide` does not find the window, a chat hears nothing of the selection (made before it connected or
// after), or the closed window stays in the list.
#[gpui_kit::test]
fn claude_code_finds_the_window_and_gets_the_file_and_the_selection(cx: &mut TestAppContext) {
    let (_home, home) = dir();
    std::fs::create_dir(home.join(".claude")).unwrap();
    let (_guard, folder) = dir();
    std::fs::write(folder.join("a.txt"), "hello\nworld\n").unwrap();
    let app = window_of(&home, &folder, cx);
    app.wait_until("the lock file", cx, |_, _| locks(&home).len() == 1);
    app.open_file(folder.join("a.txt").to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("hello\nworld\n", cx);
    cx.executor().advance_clock(Duration::from_millis(200));

    let mut client = connect(&locks(&home)[0]);
    expect(&mut client, "a.txt", "");
    app.type_key("shift-end", None, cx);
    cx.executor().advance_clock(Duration::from_millis(200));
    expect(&mut client, "a.txt", "hello");

    cx.update_window(app.window.into(), |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();
    assert_eq!(locks(&home), Vec::<PathBuf>::new());
}

// Breaks (bug): the chat keeps the file and the selection of an Editor the user has hidden.
#[gpui_kit::test]
fn a_hidden_editors_selection_is_not_given_to_claude_code(cx: &mut TestAppContext) {
    let (_home, home) = dir();
    std::fs::create_dir(home.join(".claude")).unwrap();
    let (_guard, folder) = dir();
    std::fs::write(folder.join("a.txt"), "hello\n").unwrap();
    let app = window_of(&home, &folder, cx);
    app.wait_until("the lock file", cx, |_, _| locks(&home).len() == 1);
    app.open_file(folder.join("a.txt").to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("hello\n", cx);
    app.type_key("shift-end", None, cx);
    cx.executor().advance_clock(Duration::from_millis(200));
    let mut client = connect(&locks(&home)[0]);
    expect(&mut client, "a.txt", "hello");

    app.click("kind-editor", cx);
    app.frame(cx);
    assert_eq!(app.editor_icon(cx), KindState::Hidden, "precondition");
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    loop {
        let message = client.read().expect("the chat hears that nothing is shown");
        let message: Value = serde_json::from_str(message.to_text().unwrap()).unwrap();
        if message["method"] == "selection_changed" && message["params"]["filePath"].is_null() {
            assert_eq!(message["params"]["text"], "");
            break;
        }
    }
}

// Breaks (bug): a user without Claude Code gets its folder made in the HOME.
#[gpui_kit::test]
fn without_claude_code_nothing_is_written(cx: &mut TestAppContext) {
    let (_home, home) = dir();
    let (_guard, folder) = dir();
    let app = window_of(&home, &folder, cx);
    assert_eq!(app.folder(cx), Some(folder));
    std::thread::sleep(Duration::from_millis(50));
    cx.run_until_parked();
    // `.local` holds the frame's kept layout.
    let made = std::fs::read_dir(&home).unwrap().map(|entry| entry.unwrap().file_name());
    assert_eq!(made.filter(|name| name != ".local").collect::<Vec<_>>(), Vec::<std::ffi::OsString>::new());
}

/// What the shell of the shown terminal has in its environment.
fn environment(app: &Fixture, folder: &Path, name: &str, cx: &mut TestAppContext) -> Vec<String> {
    app.run(&format!("env > {name}.part; mv {name}.part {name}"), cx);
    app.wait_until(name, cx, |_, _| folder.join(name).exists());
    std::fs::read_to_string(folder.join(name)).unwrap().lines().map(str::to_string).collect()
}

fn told_port(environment: &[String]) -> &str {
    environment.iter().find_map(|line| line.strip_prefix("CLAUDE_CODE_SSE_PORT=")).expect("the variable is set")
}

// Breaks (bug): `claude` in a terminal is not told its window's port, from the first shell or after Restart Terminal, or gets
// that of another window; or the token stands in the environment of every program.
#[gpui_kit::test]
fn the_shells_know_the_port_of_their_window(cx: &mut TestAppContext) {
    let (_home, home) = dir();
    std::fs::create_dir(home.join(".claude")).unwrap();
    let ((_first, first), (_second, second)) = (dir(), dir());
    let mut ports = Vec::new();
    for folder in [&first, &second] {
        let app = window_with(WITH_TERMINALS, &home, folder, cx);
        app.wait_until("the lock file", cx, |_, _| locks(&home).len() == ports.len() + 1);
        let shell = environment(&app, folder, "started", cx);
        let port = told_port(&shell).to_string();
        let lock = home.join(".claude/ide").join(format!("{port}.lock"));
        let content: Value = serde_json::from_slice(&std::fs::read(&lock).unwrap()).unwrap();
        assert_eq!(content["workspaceFolders"], json!([folder]));
        let token = content["authToken"].as_str().unwrap();
        assert!(!shell.iter().any(|line| line.contains(token)));
        app.restart(cx);
        assert_eq!(told_port(&environment(&app, folder, "restarted", cx)), port);
        ports.push(port);
    }
    assert_ne!(ports[0], ports[1]);
}

// Breaks (bug): the terminals that come back with the window know no port.
#[gpui_kit::test]
fn a_terminal_brought_back_knows_the_port(cx: &mut TestAppContext) {
    let (_home, home) = dir();
    std::fs::create_dir(home.join(".claude")).unwrap();
    let (_guard, folder) = dir();
    for name in ["first", "second"] {
        let app = window_keeping(WITH_TERMINALS, &home, &folder, cx);
        app.wait_until("the lock file", cx, |_, _| locks(&home).len() == 1);
        let port = told_port(&environment(&app, &folder, name, cx)).to_string();
        assert_eq!(locks(&home)[0].file_stem().unwrap().to_str(), Some(port.as_str()), "{name}");
        if name == "first" {
            app.split(app.panels(cx)[0].id, cx);
        }
        app.frame(cx);
        cx.update_window(app.window.into(), |_, window, _| window.remove_window()).unwrap();
        cx.run_until_parked();
    }
    assert!(folder.join(".side/layout").exists());
}

// Breaks (bug): in a window without a link `claude` connects to the editor the program was started from.
#[gpui_kit::test]
fn without_a_link_the_shells_are_told_no_port(cx: &mut TestAppContext) {
    let (_home, home) = dir();
    let (_guard, folder) = dir();
    let app = window_with(WITH_TERMINALS, &home, &folder, cx);
    // The port of the first moment is taken back once the folder is known to be missing.
    app.wait_until("no port", cx, |app, cx| {
        let _ = std::fs::remove_file(folder.join("env"));
        app.restart(cx);
        told_port(&environment(app, &folder, "env", cx)).is_empty()
    });
}

/// Reads until a mention comes, and gives its file's name and its lines.
fn mentioned(client: &mut WebSocket<TcpStream>) -> (String, Value, Value) {
    loop {
        let message: Value = serde_json::from_str(client.read().expect("a mention").to_text().unwrap()).unwrap();
        if message["method"] == "at_mentioned" {
            let params = &message["params"];
            let path = Path::new(params["filePath"].as_str().unwrap());
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            return (name, params["lineStart"].clone(), params["lineEnd"].clone());
        }
    }
}

// Breaks (bug): Add to Chat is offered without a chat, is missing in the menu of the text, a file or a folder, stands on the
// open folder itself, or tells the chat another file or other lines than the selected ones.
#[gpui_kit::test]
fn add_to_chat_tells_the_chat_the_file_and_the_selected_lines(cx: &mut TestAppContext) {
    let (_home, home) = dir();
    std::fs::create_dir(home.join(".claude")).unwrap();
    let (_guard, folder) = dir();
    std::fs::create_dir(folder.join("sub")).unwrap();
    std::fs::write(folder.join("a.txt"), "one\ntwo\nthree\nfour\n").unwrap();
    let app = window_of(&home, &folder, cx);
    app.wait_until("the lock file", cx, |_, _| locks(&home).len() == 1);
    app.wait_until("the tree", cx, |app, cx| app.shows(("row", 1usize), cx));
    let use_last = |app: &Fixture, cx: &mut TestAppContext| {
        for key in ["up", "enter"] {
            app.type_key(key, None, cx);
            app.frame(cx);
        }
        cx.run_until_parked();
    };

    app.right_click_row("a.txt", cx);
    let last = |app: &Fixture, cx: &mut TestAppContext| app.menu_levels(cx)[0].last().cloned().unwrap();
    let row = last(&app, cx);
    assert_eq!((row.label.as_str(), row.reason.as_deref()), ("Add to Chat", Some("no Claude Code chat is connected")));
    app.type_key("escape", None, cx);

    let mut client = connect(&locks(&home)[0]);
    for name in ["a.txt", "sub"] {
        app.wait_until("the chat", cx, |app, cx| {
            app.right_click_row(name, cx);
            last(app, cx).enabled
        });
        use_last(&app, cx);
        assert_eq!(mentioned(&mut client), (name.to_string(), Value::Null, Value::Null));
    }

    app.open_file(folder.join("a.txt").to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("one\ntwo\nthree\nfour\n", cx);
    for (keys, lines) in [(&["down"][..], None), (&["home", "shift-down", "shift-down"], Some((1, 2)))] {
        for key in keys {
            app.type_key(key, None, cx);
        }
        app.frame(cx);
        // On the second line: a click in the selection keeps it, and without one it moves the cursor there.
        let (_, area) = app.cursor_and_area(cx).expect("the text is laid out");
        let (x, y) = (f32::from(area.left()), f32::from(area.top()));
        app.right_at((x + 60., y + 1.5 * theme::EDITOR_LINE_HEIGHT), cx);
        app.frame(cx);
        use_last(&app, cx);
        let (start, end) = lines.map_or((Value::Null, Value::Null), |(start, end)| (json!(start), json!(end)));
        assert_eq!(mentioned(&mut client), ("a.txt".to_string(), start, end));
    }
}

/// A program that runs in the terminal that has the keys, as `claude` does, connected to the window.
fn chat_in_terminal(app: &Fixture, home: &Path, name: &str, cx: &mut TestAppContext) -> WebSocket<TcpStream> {
    let folder = app.folder(cx).unwrap();
    std::fs::write(folder.join("chat.sh"), "echo $$ > $1.part\nmv $1.part $1\nexec sleep 300\n").unwrap();
    app.run(&format!("sh chat.sh {name}"), cx);
    app.wait_until(name, cx, |_, _| folder.join(name).exists());
    let pid = std::fs::read_to_string(folder.join(name)).unwrap().trim().parse().unwrap();
    let mut client = connect_as(pid, &locks(home)[0]);
    // Answered in order: the window knows the chat then.
    send(&mut client, json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }));
    while serde_json::from_str::<Value>(client.read().unwrap().to_text().unwrap()).unwrap()["id"] != 1 {}
    client
}

// Breaks (bug): Add to Chat goes to a chat the user does not look at: the one that connected or sent a
// prompt last; or it goes to a hidden terminal, which stays hidden.
#[cfg(target_os = "linux")]
#[gpui_kit::test]
fn add_to_chat_goes_to_the_terminal_the_user_looks_at(cx: &mut TestAppContext) {
    let (_home, home) = dir();
    std::fs::create_dir(home.join(".claude")).unwrap();
    let (_guard, folder) = dir();
    std::fs::write(folder.join("a.txt"), "one\n").unwrap();
    let app = window_with(WITH_TERMINALS, &home, &folder, cx);
    app.wait_until("the lock file", cx, |_, _| locks(&home).len() == 1);
    app.wait_until("the tree", cx, |app, cx| app.shows(("row", 0usize), cx));
    let add = |app: &Fixture, cx: &mut TestAppContext| {
        app.right_click_row("a.txt", cx);
        for key in ["up", "enter"] {
            app.type_key(key, None, cx);
            app.frame(cx);
        }
        cx.run_until_parked();
    };
    let mut first = chat_in_terminal(&app, &home, "one", cx);
    app.click("new-terminal", cx);
    let mut second = chat_in_terminal(&app, &home, "two", cx);

    // On screen, though the other chat was used last.
    app.select_tab("sh 1", cx);
    app.frame(cx);
    add(&app, cx);
    assert_eq!(mentioned(&mut first).0, "a.txt");
    app.select_tab("sh 2", cx);
    app.frame(cx);
    add(&app, cx);
    assert_eq!(mentioned(&mut second).0, "a.txt");

    // No chat on screen: the terminal chosen last of those that have one, and it comes to the screen.
    app.select_tab("sh 1", cx);
    app.frame(cx);
    app.click("new-terminal", cx);
    app.frame(cx);
    assert_eq!(app.active_tab(cx).as_deref(), Some("sh 3"));
    add(&app, cx);
    assert_eq!(mentioned(&mut first).0, "a.txt");
    app.wait_until("the terminal of the chat", cx, |app, cx| app.active_tab(cx).as_deref() == Some("sh 1"));

    // Both on screen: the one that had the focus last.
    let beside = app.panels(cx)[0].id;
    app.select_tab("sh 2", cx);
    app.frame(cx);
    app.split(beside, cx);
    let mut third = chat_in_terminal(&app, &home, "three", cx);
    add(&app, cx);
    assert_eq!(mentioned(&mut third).0, "a.txt");
    app.select_tab("sh 2", cx);
    app.frame(cx);
    add(&app, cx);
    assert_eq!(mentioned(&mut second).0, "a.txt");
}
