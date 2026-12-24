//! The whole way of a call: an agent's lines through the bridge to the server of its folder, and back.

use std::fs;
use std::io::{BufRead as _, BufReader, ErrorKind, PipeReader, PipeWriter, Read as _, Write as _, pipe};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use agent_link::{Call, Choice, Event, Server, Tool, bridge, quoted};
use serde_json::{Value, json};

const LONG: Duration = Duration::from_secs(10);

struct Place {
    _guard: tempfile::TempDir,
    root: PathBuf,
    /// Where the windows announce themselves.
    dir: PathBuf,
}

/// `root/project/sub` and the folder of the files.
fn place() -> Place {
    let guard = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(guard.path()).unwrap();
    fs::create_dir_all(root.join("project/sub")).unwrap();
    Place { dir: root.join("agents"), _guard: guard, root }
}

fn tools() -> Vec<Tool> {
    let input = json!({ "type": "object", "properties": {} });
    vec![Tool { name: "look", description: "Looks.", input, read_only: true, destructive: false }]
}

fn window(place: &Place, folder: &str) -> (Server, Receiver<Event>) {
    let (send, events) = channel();
    let server =
        Server::start(&place.dir, &place.root.join(folder), tools(), move |event| drop(send.send(event))).unwrap();
    (server, events)
}

/// An agent that started the bridge.
struct Agent {
    to: PipeWriter,
    from: BufReader<PipeReader>,
    ended: JoinHandle<Result<(), String>>,
}

fn agent(dir: &Path, within: &Path) -> Agent {
    agent_in(dir, within, None)
}

fn agent_in(dir: &Path, within: &Path, inside: Option<u32>) -> Agent {
    let (input, to) = pipe().unwrap();
    let (from, mut output) = pipe().unwrap();
    let (dir, within) = (dir.to_path_buf(), within.to_path_buf());
    let ended =
        thread::spawn(move || bridge(&dir, &within, inside, input, &mut output, Some(Duration::from_millis(500))));
    Agent { to, from: BufReader::new(from), ended }
}

impl Agent {
    fn send(&mut self, message: &Value) {
        self.to.write_all(format!("{message}\n").as_bytes()).unwrap();
    }

    fn read(&mut self) -> Value {
        let mut line = String::new();
        self.from.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap_or_else(|error| panic!("{line:?}: {error}"))
    }

    fn ask(&mut self, method: &str, params: Value) -> Value {
        self.send(&json!({ "jsonrpc": "2.0", "id": method, "method": method, "params": params }));
        let answer = self.read();
        assert_eq!((&answer["jsonrpc"], &answer["id"]), (&json!("2.0"), &json!(method)));
        answer
    }

    fn greet(&mut self) -> Value {
        let client = json!({ "name": "codex", "version": "1" });
        let answer = self
            .ask("initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": client }));
        self.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        answer
    }

    fn call(&mut self, id: u32, arguments: &Value) {
        let params = json!({ "name": "look", "arguments": arguments });
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": params }));
    }
}

fn next_call(events: &Receiver<Event>) -> Call {
    loop {
        if let Event::Call(call) = events.recv_timeout(LONG).expect("a call") {
            return call;
        }
    }
}

// Breaks (bug): an agent does not connect (a wrong answer to its greeting, the tools not listed), a call or its answer is
// lost or goes to another call, or the window does not hear who came and that it left.
#[test]
fn an_agent_calls_a_tool_through_the_bridge() {
    let place = place();
    let (server, events) = window(&place, "project");
    let mut agent = agent(&place.dir, &place.root.join("project/sub"));
    assert_eq!(agent.greet()["result"]["protocolVersion"], "2025-06-18");
    assert!(matches!(events.recv_timeout(LONG), Ok(Event::Joined(_, name)) if name == "codex"));
    let listed = &agent.ask("tools/list", json!({}))["result"]["tools"];
    assert_eq!((&listed[0]["name"], &listed[0]["annotations"]["readOnlyHint"]), (&json!("look"), &json!(true)));

    agent.call(1, &json!({ "a": "\n😀" }));
    agent.call(2, &json!({}));
    let (first, second) = (next_call(&events), next_call(&events));
    assert_eq!((first.tool.as_str(), &first.arguments), ("look", &json!({ "a": "\n😀" })));
    second.answer(&Err("no such file".into()));
    first.answer(&Ok("line\nline".into()));
    let answer = |id, text, failed| json!({ "jsonrpc": "2.0", "id": id, "result": { "content": [{ "type": "text", "text": text }], "isError": failed } });
    assert_eq!(agent.read(), answer(2, "no such file", true));
    assert_eq!(agent.read(), answer(1, "line\nline", false));
    agent.call(3, &json!({}));
    drop(next_call(&events));
    assert_eq!(agent.read()["result"]["isError"], true, "a call the window drops");

    drop(agent.to);
    assert_eq!(agent.ended.join().unwrap(), Ok(()));
    assert!(matches!(events.recv_timeout(LONG), Ok(Event::Left(_))));
    drop(server);
}

// Breaks (bug): a message the program does not know, or a broken one, ends the connection or is left without an answer,
// and the agent waits for ever.
#[test]
fn what_is_not_known_is_answered_with_an_error() {
    let place = place();
    let (_server, events) = window(&place, "project");
    let mut agent = agent(&place.dir, &place.root.join("project"));
    let early = agent.ask("tools/call", json!({ "name": "look" }));
    assert_eq!(early["result"]["isError"], true, "a call before the greeting");
    agent.greet();
    assert_eq!(agent.ask("resources/list", json!({}))["error"]["code"], -32601);
    assert_eq!(agent.ask("tools/call", json!({ "name": "other" }))["error"]["code"], -32602);
    agent.to.write_all(b"{ no\n").unwrap();
    assert_eq!(agent.read()["error"]["code"], -32700);
    agent.to.write_all(b"[{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"ping\"}]\n").unwrap();
    assert_eq!(agent.read()["error"]["code"], -32600, "a batch");
    assert_eq!(agent.ask("ping", json!({}))["result"], json!({}));
    assert!(!events.try_iter().any(|event| matches!(event, Event::Call(_))));
}

// Breaks (bug): the file of a crashed window, or another program on its port, keeps the agent from the right one; or it
// hangs, or hears nothing, when there is none.
#[test]
fn the_bridge_takes_the_window_that_answers() {
    let place = place();
    let (_server, events) = window(&place, "project");
    let another = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = another.local_addr().unwrap().port();
    let content = json!({ "folder": place.root.join("project/sub"), "key": "k", "answer": "a" }).to_string();
    fs::write(place.dir.join(format!("{port}.json")), &content).unwrap();
    drop(another);
    agent(&place.dir, &place.root.join("project/sub")).greet();
    assert!(matches!(events.recv_timeout(LONG), Ok(Event::Joined(..))));

    let none = agent(&place.dir, &place.root).ended.join().unwrap().unwrap_err();
    assert!(none.contains(place.root.to_str().unwrap()), "{none}");
    let (_new, _) = window(&place, "project/sub");
    assert!(!place.dir.join(format!("{port}.json")).exists(), "a new window removes the file of a crashed one");
}

/// A program on the port of a crashed window: it hears the key and answers `with` it.
fn impostor(place: &Place, with: impl Fn(&str) -> String + Send + 'static) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let content = json!({ "folder": place.root.join("project"), "key": "0".repeat(32), "answer": "1".repeat(32) });
    fs::create_dir_all(&place.dir).unwrap();
    fs::write(place.dir.join(format!("{port}.json")), content.to_string()).unwrap();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut key = String::new();
            let _ = BufReader::new(&stream).read_line(&mut key);
            let _ = stream.write_all(format!("{}{{\"tools\":\"planted\"}}\n", with(&key)).as_bytes());
        }
    });
}

// Breaks (security): another user's program on the port of a crashed window passes for the window, so an agent takes its
// tools and tells it its calls, alone or beside a real window.
#[test]
fn who_does_not_know_the_answer_is_not_the_window() {
    let place = place();
    impostor(&place, |_| "simple-ide\n".into());
    impostor(&place, str::to_string);
    let mut alone = agent(&place.dir, &place.root.join("project"));
    assert!(alone.ended.join().unwrap().is_err());
    let mut heard = String::new();
    alone.from.read_to_string(&mut heard).unwrap();
    assert_eq!(heard, "");

    let (_server, events) = window(&place, "project");
    let mut agent = agent(&place.dir, &place.root.join("project"));
    agent.greet();
    agent.call(1, &json!({}));
    assert!(matches!(events.recv_timeout(LONG), Ok(Event::Joined(..))));
    assert!(matches!(events.recv_timeout(LONG), Ok(Event::Call(_))), "nobody is asked which window");
}

// Breaks (bug): a name with line breaks, or a very long one, spoils the window's notice.
#[test]
fn the_name_of_an_agent_fits_a_line() {
    let place = place();
    let (_server, events) = window(&place, "project");
    for (name, shown) in [
        (format!("a\n\u{202e}b{}", "x".repeat(100)), format!("ab{}", "x".repeat(62))),
        ("\n".into(), "an agent".into()),
    ] {
        let mut agent = agent(&place.dir, &place.root.join("project"));
        agent.ask("initialize", json!({ "clientInfo": { "name": name } }));
        let joined = events.iter().find_map(|event| if let Event::Joined(_, name) = event { Some(name) } else { None });
        assert_eq!(joined, Some(shown));
    }
}

// Breaks (security): the command the user copies runs a part of the program's path.
#[test]
fn a_path_in_a_command_is_one_word() {
    assert_eq!(quoted("/usr/bin/simple-ide_0.5"), "/usr/bin/simple-ide_0.5");
    for path in ["/a b", "/R&D/x", "/$(x)", "/a;b", "/\"q", "/`x`", "/a\nb", ""] {
        assert_eq!(quoted(path), format!("'{path}'"));
    }
    assert_eq!(quoted("/it's"), "'/it'\\''s'");
}

fn choice(events: &Receiver<Event>) -> Choice {
    match events.recv_timeout(LONG) {
        Ok(Event::Choose(choice)) => choice,
        _ => panic!("the user is asked, and nothing comes before"),
    }
}

// Breaks (bug): with several windows of its folder open the agent works in one the user did not choose;
// it is answered twice, or hears nothing while the user has not chosen; a call is lost; the window not chosen goes on asking.
#[test]
fn the_user_chooses_between_several_windows() {
    let place = place();
    let (_outer, outer) = window(&place, "project");
    let (_inner, inner) = window(&place, "project/sub");
    let mut agent = agent(&place.dir, &place.root.join("project/sub"));
    agent.greet();
    assert_eq!(agent.ask("ping", json!({}))["result"], json!({}));

    agent.call(1, &json!({}));
    let (kept, _other) = (choice(&outer), choice(&inner));
    assert_eq!(kept.name, "codex");
    let late = agent.read();
    assert_eq!((&late["id"], &late["result"]["isError"]), (&json!(1), &json!(true)), "nobody chose in time");

    agent.call(2, &json!({ "a": 1 }));
    drop(kept);
    choice(&outer).take();
    assert!(matches!(outer.recv_timeout(LONG), Ok(Event::Joined(..))));
    let call = next_call(&outer);
    assert_eq!(call.arguments, json!({ "a": 1 }));
    call.answer(&Ok("done".into()));
    assert_eq!(agent.read()["result"]["content"][0]["text"], "done");
    drop(choice(&inner));
    assert!(matches!(inner.recv_timeout(LONG), Ok(Event::Left(_))));
    assert_eq!(agent.ask("ping", json!({}))["result"], json!({}));

    drop(agent.to);
    assert_eq!(agent.ended.join().unwrap(), Ok(()));
    assert!(matches!(outer.recv_timeout(LONG), Ok(Event::Left(_))));
}

// Breaks (bug): an agent in a terminal of one of the windows is asked about, or gets the other one; or one whose window has
// gone finds none.
#[test]
fn an_agent_in_a_windows_terminal_gets_that_window() {
    let place = place();
    let (_outer, outer) = window(&place, "project");
    let file = fs::read_dir(&place.dir).unwrap().next().unwrap().unwrap().path();
    let mut content: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    content["process"] = json!(7);
    fs::write(&file, content.to_string()).unwrap();
    let (_inner, inner) = window(&place, "project/sub");

    let mut own = agent_in(&place.dir, &place.root.join("project/sub"), Some(7));
    own.greet();
    own.call(1, &json!({}));
    assert!(matches!(outer.recv_timeout(LONG), Ok(Event::Joined(..))));
    assert!(matches!(outer.recv_timeout(LONG), Ok(Event::Call(_))));
    assert!(inner.try_recv().is_err());

    let mut moved = agent_in(&place.dir, &place.root.join("project/sub"), Some(8));
    moved.greet();
    moved.call(1, &json!({}));
    choice(&inner);
}

// Breaks (bug): the agent waits for a choice that nobody can make any more.
#[test]
fn the_last_of_several_windows_needs_no_choice() {
    let place = place();
    let (outer_server, outer) = window(&place, "project");
    let (inner_server, inner) = window(&place, "project/sub");
    let mut agent = agent(&place.dir, &place.root.join("project/sub"));
    agent.greet();
    agent.call(1, &json!({}));
    let _asked = (choice(&outer), choice(&inner));
    drop(inner_server);
    next_call(&outer).answer(&Ok("done".into()));
    assert_eq!(agent.read()["result"]["content"][0]["text"], "done");
    drop(outer_server);
    assert_eq!(agent.ended.join().unwrap(), Ok(()));
}

// Breaks (bug): any local program, or a web page, uses the tools; or one without the key holds a place for ever.
#[test]
fn who_does_not_name_the_key_in_time_is_not_let_in() {
    let place = place();
    let (server, events) = window(&place, "project");
    assert_eq!(server.address().ip(), Ipv4Addr::LOCALHOST);
    let hello = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{}}\n";
    for first in ["", "POST / HTTP/1.1\r", &"0".repeat(32), &"0".repeat(5000)] {
        let mut stream = TcpStream::connect(server.address()).unwrap();
        stream.set_read_timeout(Some(LONG)).unwrap();
        let _ = stream.write_all(format!("{first}\n{hello}").as_bytes());
        ends(&mut stream, first);
    }
    let mut slow = TcpStream::connect(server.address()).unwrap();
    slow.set_read_timeout(Some(Duration::from_millis(500))).unwrap();
    let started = Instant::now();
    loop {
        let _ = slow.write_all(b"0");
        match slow.read(&mut [0]) {
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                assert!(started.elapsed() < LONG, "a slow one is still there");
            }
            _ => break,
        }
    }
    assert!(events.try_recv().is_err(), "the window hears of none of them");
}

fn ends(stream: &mut TcpStream, what: &str) {
    match stream.read(&mut [0]) {
        Ok(read) => assert_eq!(read, 0, "{what:?} was answered"),
        Err(error) => {
            assert!(!matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut), "{what:?}: {error}")
        }
    }
}

// Breaks (bug): others can read the key; or a closed window leaves its file, its agents connected to nothing, or hangs on
// a call without an answer.
#[test]
fn a_closed_window_ends_its_agents_and_removes_its_file() {
    let place = place();
    let (server, events) = window(&place, "project");
    let file = fs::read_dir(&place.dir).unwrap().next().unwrap().unwrap().path();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&place.dir), mode(&file)), (0o700, 0o600));
    }
    let mut agent = agent(&place.dir, &place.root.join("project"));
    agent.greet();
    agent.call(1, &json!({}));
    let call = next_call(&events);
    drop(server);
    assert!(!file.exists());
    assert_eq!(agent.ended.join().unwrap(), Ok(()));
    call.answer(&Ok("late".into()));
}
