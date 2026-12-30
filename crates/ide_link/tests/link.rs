//! The link as Claude Code uses it: found by its lock file, joined with the token, told what the editor shows.

use std::fs;
use std::io::ErrorKind;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use ide_link::{Change, ChatRequest, Link, Place, Reserved, Selection, Shown};
use serde_json::{Value, json};
use tungstenite::client::IntoClientRequest as _;
use tungstenite::{Error, Message, WebSocket};

#[cfg(unix)]
#[path = "link/hand.rs"]
mod hand;

struct Home {
    _guard: tempfile::TempDir,
    claude: PathBuf,
    folder: PathBuf,
}

fn home() -> Home {
    let guard = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(guard.path()).unwrap();
    let (claude, folder) = (root.join(".claude"), root.join("project"));
    fs::create_dir(&claude).unwrap();
    fs::create_dir(&folder).unwrap();
    Home { _guard: guard, claude, folder }
}

/// The port and the content of the one lock file.
fn lock(claude: &Path) -> (u16, Value) {
    let files: Vec<PathBuf> = fs::read_dir(claude.join("ide")).unwrap().map(|entry| entry.unwrap().path()).collect();
    let [file] = &files[..] else { panic!("one lock file, not {files:?}") };
    assert_eq!(file.extension().unwrap(), "lock");
    let port = file.file_stem().unwrap().to_str().unwrap().parse().unwrap();
    (port, serde_json::from_slice(&fs::read(file).unwrap()).unwrap())
}

fn connect(port: u16, token: Option<&str>) -> Result<WebSocket<TcpStream>, Error> {
    join(TcpStream::connect(("127.0.0.1", port)).unwrap(), port, token)
}

fn join(stream: TcpStream, port: u16, token: Option<&str>) -> Result<WebSocket<TcpStream>, Error> {
    stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut request = format!("ws://127.0.0.1:{port}").into_client_request().unwrap();
    request.headers_mut().insert("Sec-WebSocket-Protocol", "mcp".parse().unwrap());
    if let Some(token) = token {
        request.headers_mut().insert("X-Claude-Code-Ide-Authorization", token.parse().unwrap());
    }
    match tungstenite::client(request, stream) {
        Ok((client, _)) => Ok(client),
        Err(tungstenite::HandshakeError::Failure(error)) => Err(error),
        Err(other) => panic!("{other}"),
    }
}

fn joined(claude: &Path) -> WebSocket<TcpStream> {
    let (port, lock) = lock(claude);
    let mut client = connect(port, lock["authToken"].as_str()).expect("the token of the lock file is let in");
    send(&mut client, json!({ "jsonrpc": "2.0", "method": "ide_connected", "params": { "pid": 1 } }));
    client
}

fn send(client: &mut WebSocket<TcpStream>, message: Value) {
    client.send(Message::text(message.to_string())).unwrap();
}

fn next(client: &mut WebSocket<TcpStream>) -> Value {
    serde_json::from_str(client.read().unwrap().to_text().unwrap()).unwrap()
}

/// The next state that is not a repeat of `last`.
fn next_other_than(client: &mut WebSocket<TcpStream>, last: &Value) -> Value {
    loop {
        let params = next(client)["params"].take();
        if params != *last {
            return params;
        }
    }
}

fn shown(path: &str, text: Option<&str>) -> Shown {
    let selection = text.map(|text| Selection {
        start: Place { line: 2, character: 4 },
        end: Place { line: 3, character: 1 },
        text: Some(text.into()),
    });
    Shown { path: path.into(), selection }
}

// Breaks (bug): `/ide` does not list the program (a missing key, a folder it does not match), others can read the token,
// or a closed window stays in the list.
#[test]
fn the_lock_file_names_the_folder_and_goes_with_the_link() {
    let home = home();
    let link = Link::start(Reserved::new().unwrap(), &home.claude, &home.folder, |_| {}).unwrap();
    let (_, content) = lock(&home.claude);
    assert_eq!(content["pid"], std::process::id());
    assert_eq!(content["workspaceFolders"], json!([home.folder]));
    assert_eq!(content["ideName"], "Simple IDE");
    assert_eq!(content["transport"], "ws");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&home.claude.join("ide")), 0o700);
        let file = fs::read_dir(home.claude.join("ide")).unwrap().next().unwrap().unwrap().path();
        assert_eq!(mode(&file), 0o600);
    }
    drop(link);
    assert_eq!(fs::read_dir(home.claude.join("ide")).unwrap().count(), 0);
}

// Breaks (bug): any local program, or a web page, can read what the user selects.
#[test]
fn a_client_without_the_token_is_refused() {
    let home = home();
    let _link = Link::start(Reserved::new().unwrap(), &home.claude, &home.folder, |_| {}).unwrap();
    let (port, content) = lock(&home.claude);
    let mut wrong = content["authToken"].as_str().unwrap().to_string();
    wrong.replace_range(..1, if wrong.starts_with('0') { "1" } else { "0" });
    for token in [None, Some(""), Some(wrong.as_str())] {
        match connect(port, token) {
            Err(Error::Http(answer)) => assert_eq!(answer.status(), 401, "{token:?}"),
            other => panic!("{token:?} was not refused: {other:?}"),
        }
    }
}

// Breaks (bug): Claude Code gives up while it connects: no answer to `initialize`, another id or revision, or a request
// that is not known is left without an answer. Or a change that cannot be shown is answered with a result, which accepts
// or rejects it for the user, or nobody hears that it is not shown.
#[test]
fn the_requests_are_answered_and_a_change_that_is_not_described_is_refused_and_reported() {
    let home = home();
    let (_link, requests) = asking(&home);
    let mut client = joined(&home.claude);
    let params =
        json!({ "protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": { "name": "x", "version": "1" } });
    send(&mut client, json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": params }));
    let answer = next(&mut client);
    assert_eq!((&answer["id"], &answer["result"]["protocolVersion"]), (&json!(0), &json!("2025-11-25")));
    send(&mut client, json!({ "jsonrpc": "2.0", "id": "b", "method": "tools/list" }));
    assert_eq!(next(&mut client), json!({ "jsonrpc": "2.0", "id": "b", "result": { "tools": [] } }));
    call(&mut client, 1, "closeAllDiffTabs", json!({}));
    assert_eq!(next(&mut client)["error"]["code"], -32601);
    assert!(matches!(heard(&requests), ChatRequest::CloseAll { .. }));
    for wrong in [
        json!({}),
        json!({ "old_file_path": "a", "new_file_path": "a", "new_file_contents": "", "tab_name": "t" }),
        json!({ "old_file_path": "/a", "new_file_path": "/b", "new_file_contents": "", "tab_name": "t" }),
    ] {
        call(&mut client, 2, "openDiff", wrong.clone());
        assert_eq!(next(&mut client)["error"]["code"], -32601, "{wrong}");
        assert!(matches!(heard(&requests), ChatRequest::NotShown), "{wrong}");
    }
}

/// A link that passes on what its chats ask.
fn asking(home: &Home) -> (Link, Receiver<ChatRequest>) {
    let (report, requests) = channel();
    let link = Link::start(Reserved::new().unwrap(), &home.claude, &home.folder, move |request| {
        let _ = report.send(request);
    });
    (link.unwrap(), requests)
}

fn heard(requests: &Receiver<ChatRequest>) -> ChatRequest {
    requests.recv_timeout(Duration::from_secs(10)).expect("a request of the chat")
}

fn call(client: &mut WebSocket<TcpStream>, id: u32, tool: &str, arguments: Value) {
    let params = json!({ "name": tool, "arguments": arguments });
    send(client, json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": params }));
}

/// Has the chat ask about the file with this text, and gives what the window hears.
fn asked(client: &mut WebSocket<TcpStream>, requests: &Receiver<ChatRequest>, id: u32, text: &str) -> Change {
    let file = json!("/p/a.rs");
    let tab = format!("tab {id}");
    let arguments = json!({ "old_file_path": file, "new_file_path": file, "new_file_contents": text, "tab_name": tab });
    call(client, id, "openDiff", arguments);
    let ChatRequest::Show(change) = heard(requests) else { panic!("not a change") };
    assert_eq!((change.path.as_path(), &*change.text, &change.tab), (Path::new("/p/a.rs"), text, &tab));
    change
}

// Breaks (bug): a change accepts itself: with the text of another one, when nobody answers, or when its tab is over; or a
// large file ends the connection.
#[test]
fn a_change_is_answered_by_the_user_alone() {
    let home = home();
    let (_link, requests) = asking(&home);
    let mut client = joined(&home.claude);
    let large = "line \"with\" \u{fffd}\n".repeat(200_000);
    let first = asked(&mut client, &requests, 1, &large);
    let second = asked(&mut client, &requests, 2, "two\n");
    let third = asked(&mut client, &requests, 3, "three\n");
    let texts = |id: u32, texts: &[&str]| {
        let content: Vec<Value> = texts.iter().map(|text| json!({ "type": "text", "text": text })).collect();
        json!({ "jsonrpc": "2.0", "id": id, "result": { "content": content } })
    };
    drop(third);
    let answer = next(&mut client);
    assert_eq!((&answer["id"], &answer["error"]["code"]), (&json!(3), &json!(-32601)), "the first message: {answer}");
    second.reply.reject();
    assert_eq!(next(&mut client), texts(2, &["DIFF_REJECTED"]));
    first.reply.accept(large.as_str().into());
    assert!(next(&mut client) == texts(1, &["FILE_SAVED", &large]));

    let fourth = asked(&mut client, &requests, 4, "four\n");
    call(&mut client, 5, "close_tab", json!({ "tab_name": "tab 4" }));
    assert_eq!(next(&mut client)["id"], 5);
    let ChatRequest::Close { chat, tab } = heard(&requests) else { panic!("not the end of a tab") };
    assert_eq!((chat, tab), (fourth.chat, fourth.tab.clone()));
    drop(client);
    assert!(matches!(heard(&requests), ChatRequest::CloseAll { chat } if chat == fourth.chat));
}

// Breaks (bug): a chat that connects after the selection was made knows nothing of it, or a later one does not arrive.
#[test]
fn every_client_gets_the_state_when_it_joins_and_each_change() {
    let home = home();
    let link = Link::start(Reserved::new().unwrap(), &home.claude, &home.folder, |_| {}).unwrap();
    link.show(Some(&shown("a.rs", Some("fn a()\n}"))));
    let mut first = joined(&home.claude);
    let selected = json!({
        "filePath": "a.rs",
        "text": "fn a()\n}",
        "selection": { "start": { "line": 2, "character": 4 }, "end": { "line": 3, "character": 1 }, "isEmpty": false },
    });
    assert_eq!(next(&mut first), json!({ "jsonrpc": "2.0", "method": "selection_changed", "params": selected }));
    let mut second = joined(&home.claude);
    assert_eq!(next(&mut second)["params"], selected);

    link.show(Some(&shown("b.rs", None)));
    let start = json!({ "line": 0, "character": 0 });
    let opened =
        json!({ "filePath": "b.rs", "text": "", "selection": { "start": start, "end": start, "isEmpty": true } });
    for client in [&mut first, &mut second] {
        assert_eq!(next_other_than(client, &selected), opened);
    }
    let mut long = shown("b.rs", Some(""));
    long.selection.as_mut().unwrap().text = None;
    link.show(Some(&long));
    let place_only = json!({ "filePath": "b.rs", "text": "", "selection": selected["selection"] });
    assert_eq!(next_other_than(&mut first, &opened), place_only, "a selection too long to send");
    link.show(None);
    // Claude Code 2.1.356 passes over a null range and keeps the selection told before.
    let nothing = json!({ "text": "", "selection": opened["selection"] });
    assert_eq!(next_other_than(&mut first, &place_only), nothing);
}

// Breaks (bug): Claude Code, which listens only a moment after it says that it is connected, never hears of a selection
// made before `/ide`.
#[test]
fn a_new_client_gets_the_state_again_a_moment_later() {
    let home = home();
    let link = Link::start(Reserved::new().unwrap(), &home.claude, &home.folder, |_| {}).unwrap();
    link.show(Some(&shown("a.rs", None)));
    let before = Instant::now();
    let mut client = joined(&home.claude);
    let first = next(&mut client);
    for (repeat, after) in [("first", 500), ("second", 2000)] {
        assert_eq!(next(&mut client), first);
        assert!(
            before.elapsed() >= Duration::from_millis(after),
            "the {repeat} repeat came after {:?}",
            before.elapsed()
        );
    }
}

// Breaks (bug): a closed window leaves its chats connected to nothing, or the close hangs on them.
#[test]
fn dropping_the_link_ends_the_connections() {
    let home = home();
    let link = Link::start(Reserved::new().unwrap(), &home.claude, &home.folder, |_| {}).unwrap();
    link.show(Some(&shown("a.rs", None)));
    let mut client = joined(&home.claude);
    next(&mut client);
    drop(link);
    match client.read() {
        Err(Error::Io(error)) => {
            assert!(!matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut), "{error}")
        }
        Err(_) => {}
        Ok(message) => panic!("still connected: {message:?}"),
    }
}

// Breaks (bug): Add to Chat reaches every chat or not the one the user wrote in last, tells other lines, or is offered with
// no chat to take it.
#[test]
fn a_mention_goes_to_the_chat_used_last() {
    let home = home();
    let link = Link::start(Reserved::new().unwrap(), &home.claude, &home.folder, |_| {}).unwrap();
    let becomes = |expected: bool| {
        let started = Instant::now();
        while link.has_chat() != expected {
            assert!(started.elapsed() < Duration::from_secs(5), "has_chat stays {}", !expected);
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    assert!(!link.has_chat());
    let mut first = joined(&home.claude);
    becomes(true);
    let mut second = joined(&home.claude);
    send(&mut second, json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }));
    next(&mut second);
    let mentioned = |params: Value| json!({ "jsonrpc": "2.0", "method": "at_mentioned", "params": params });

    link.mention(Path::new("/p/a.rs"), Some((4, 9)), Vec::new());
    let lines = mentioned(json!({ "filePath": "/p/a.rs", "lineStart": 4, "lineEnd": 9 }));
    assert_eq!(next(&mut second), lines, "the one that connected last");

    let prompt = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "closeAllDiffTabs" } });
    send(&mut first, prompt);
    assert_eq!(next(&mut first)["id"], 2, "the first message of this chat: the mention before was not for it");
    std::thread::sleep(Duration::from_millis(100));
    link.mention(Path::new("/p/sub"), None, Vec::new());
    assert_eq!(next(&mut first), mentioned(json!({ "filePath": "/p/sub" })));
    drop((first, second));
    becomes(false);
}

// Breaks (bug): a chat is not found by the shell it runs in, a shell without a chat takes the mention, or the window does not
// hear which one took it.
#[cfg(target_os = "linux")]
#[test]
fn a_mention_goes_to_the_first_shell_that_runs_a_chat() {
    let home = home();
    let (told, heard) = std::sync::mpsc::channel();
    let hears = move |request| {
        if let ide_link::ChatRequest::Mentioned { shell } = request {
            told.send(shell).unwrap();
        }
    };
    let link = Link::start(Reserved::new().unwrap(), &home.claude, &home.folder, hears).unwrap();
    let mut child = std::process::Command::new("sleep").arg("60").spawn().unwrap();
    let join_as = |pid: u32| {
        let (port, lock) = lock(&home.claude);
        let mut client = connect(port, lock["authToken"].as_str()).unwrap();
        send(&mut client, json!({ "jsonrpc": "2.0", "method": "ide_connected", "params": { "pid": pid } }));
        send(&mut client, json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }));
        assert_eq!(next(&mut client)["id"], 1);
        client
    };
    let mut under = join_as(child.id());
    let mut last = join_as(1);
    // The child's own process, then the one it was started from; a shell without a chat before them.
    for shell in [child.id(), std::process::id()] {
        link.mention(Path::new("/p/a.rs"), None, vec![u32::MAX, shell, 1]);
        assert_eq!(next(&mut under)["method"], "at_mentioned");
        assert_eq!(heard.recv_timeout(Duration::from_secs(5)), Ok(shell));
    }
    link.mention(Path::new("/p/b.rs"), None, vec![u32::MAX]);
    assert_eq!(next(&mut last)["params"]["filePath"], "/p/b.rs", "none of the shells: the chat used last");
    assert!(heard.try_recv().is_err());
    child.kill().unwrap();
    child.wait().unwrap();
}

// Breaks (bug): `claude` that starts before the link is ready is turned away, and stays without the window.
#[test]
fn a_client_that_comes_before_the_link_starts_gets_in_once_it_does() {
    let home = home();
    let reserved = Reserved::new().unwrap();
    let port = reserved.port();
    let early = TcpStream::connect(("127.0.0.1", port)).expect("the port is open from the first moment");
    let _link = Link::start(reserved, &home.claude, &home.folder, |_| {}).unwrap();
    let (announced, content) = lock(&home.claude);
    assert_eq!(announced, port);
    let mut client = join(early, port, content["authToken"].as_str()).expect("the waiting client is let in");
    send(&mut client, json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }));
    assert_eq!(next(&mut client)["id"], 1);
}
