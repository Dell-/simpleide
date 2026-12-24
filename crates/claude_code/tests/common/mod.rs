//! Test helpers of the crate's tests: `mod common;`.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fs;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use claude_code::home::ClaudeHome;

/// Copies the fixture folder `tests/fixtures/<version>/` into `dest` (an existing, empty folder) and returns a home
/// at `dest`. A test may change its copy; no fixture file is opened for writing.
pub fn copy_fixture_home(version: &str, dest: &Path) -> ClaudeHome {
    fn copy(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let target = to.join(entry.file_name());
            if entry.path().is_dir() {
                copy(&entry.path(), &target);
            } else {
                fs::copy(entry.path(), target).unwrap();
            }
        }
    }
    copy(&fixture_dir(version), dest);
    ClaudeHome::at(dest)
}

/// The committed fixture folder of a Claude Code version (read-only: tests copy it before changing anything).
pub fn fixture_dir(version: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(version)
}

/// Every file under `dir`: its path relative to `dir` and its bytes.
pub fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                out.insert(path.strip_prefix(root).unwrap().to_path_buf(), fs::read(&path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

// Times used by the builders below: the epoch seconds are written out by hand (2026-12-01 UTC).
pub const FIRST: &str = "2026-12-01T10:00:00.000Z";
pub const FIRST_SECS: u64 = 1_796_119_200;
pub const LAST: &str = "2026-12-01T10:30:00.000Z";
pub const LAST_SECS: u64 = 1_796_121_000;
pub const LATER: &str = "2026-12-01T11:00:00.000Z";
pub const LATER_SECS: u64 = 1_796_122_800;

/// A user record line (with its line break).
pub fn user_line(session: &str, time: &str, cwd: &str, text: &str) -> String {
    format!(
        "{{\"type\":\"user\",\"uuid\":\"u-{time}\",\"sessionId\":\"{session}\",\"timestamp\":\"{time}\",\"cwd\":\"{cwd}\",\"version\":\"2.1.341\",\"message\":{{\"role\":\"user\",\"content\":\"{text}\"}}}}\n"
    )
}

/// An assistant record line (with its line break).
pub fn assistant_line(session: &str, time: &str, cwd: &str, text: &str) -> String {
    format!(
        "{{\"type\":\"assistant\",\"uuid\":\"a-{time}\",\"sessionId\":\"{session}\",\"timestamp\":\"{time}\",\"cwd\":\"{cwd}\",\"version\":\"2.1.341\",\"message\":{{\"role\":\"assistant\",\"content\":\"{text}\"}}}}\n"
    )
}

/// A title record line: it carries no time.
pub fn title_line(session: &str, title: &str) -> String {
    format!("{{\"type\":\"ai-title\",\"sessionId\":\"{session}\",\"aiTitle\":\"{title}\"}}\n")
}

/// A transcript of `total` bytes that is sparse in the middle: `head` at the start, `tail` at the very end (after a
/// line break, as in a real file where the tail window starts inside an earlier line).
pub fn write_sparse(path: &Path, head: &str, tail: &str, total: u64) {
    let tail = format!("\n{tail}");
    let tail = tail.as_str();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut file = fs::File::create(path).unwrap();
    file.write_all(head.as_bytes()).unwrap();
    file.set_len(total).unwrap();
    file.seek(SeekFrom::Start(total - tail.len() as u64)).unwrap();
    file.write_all(tail.as_bytes()).unwrap();
}

/// The bytes this process has asked the kernel to read so far (`rchar` of `/proc/self/io`): the counting reader of
/// the tests that bound what `list` reads. Linux only; the tests that use it are ignored elsewhere.
pub fn bytes_read() -> u64 {
    let text = fs::read_to_string("/proc/self/io").expect("/proc/self/io is readable");
    let line = text.lines().find(|l| l.starts_with("rchar:")).expect("an rchar line");
    line["rchar:".len()..].trim().parse().unwrap()
}

/// Room for the measurement's own reads (`/proc/self/io`).
pub const SLACK: u64 = 4096;

static SERIAL: Mutex<()> = Mutex::new(());

/// Tests that count bytes share one process: each test of such a file holds this for its whole run.
pub fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Every file under `dir` as `snapshot` does, but a link is not followed: it is recorded as `-> <target>` (so a
/// delete that follows or replaces a link shows).
pub fn snapshot_exact(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let rel = path.strip_prefix(root).unwrap().to_path_buf();
            let meta = fs::symlink_metadata(&path).unwrap();
            if meta.file_type().is_symlink() {
                let target = fs::read_link(&path).unwrap();
                out.insert(rel, format!("-> {}", target.display()).into_bytes());
            } else if meta.is_dir() {
                walk(root, &path, out);
            } else {
                out.insert(rel, fs::read(&path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

/// `HOME`, `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_STATE_HOME`, `XDG_CACHE_HOME` as absolute, distinct folders under
/// `root`: every program a test starts gets them as `env` (no test may touch the user's HOME; the same helper as
/// `crates/terminal/tests/temp_home/mod.rs`).
pub fn temp_home_env(root: &Path) -> Vec<(String, String)> {
    let home = root.join("home");
    let at = |name: &str, folder: &str| (name.to_string(), home.join(folder).to_string_lossy().into_owned());
    vec![
        ("HOME".to_string(), home.to_string_lossy().into_owned()),
        at("XDG_CONFIG_HOME", ".config"),
        at("XDG_DATA_HOME", ".local/share"),
        at("XDG_STATE_HOME", ".local/state"),
        at("XDG_CACHE_HOME", ".cache"),
    ]
}

/// A registry file's text (`sessions/<pid>.json`) as Claude Code 2.1.346 writes it: `extra` is appended inside the
/// object (e.g. `,"status":"busy"`).
pub fn registry_json(pid: u32, session: &str, extra: &str) -> String {
    format!(
        "{{\"pid\":{pid},\"sessionId\":\"{session}\",\"cwd\":\"/p\",\"startedAt\":1797186051742,\"procStart\":\"100000\",\"version\":\"2.1.346\",\"kind\":\"interactive\"{extra}}}"
    )
}

/// Writes `sessions/<name>` under `home` with `text`.
pub fn write_session_file(home: &ClaudeHome, name: &str, text: &str) {
    let dir = home.dir().join("sessions");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(name), text).unwrap();
}

/// A session id for a test: `<c>` repeated in the UUID pattern.
pub fn uuid_of(c: char) -> String {
    let rep = |n: usize| c.to_string().repeat(n);
    format!("{}-{}-4{}-8{}-{}", rep(8), rep(4), rep(3), rep(3), rep(12))
}

/// The world of the `forget` tests: a home (a copy of the 2.1.341 fixture with a registry and the shared files), an
/// `app_home`, and Claude Code's temporary folder, all under one test folder; the open folder is `/p`. Two sessions
/// hold the same kinds of files: `session` (the one forgotten) and `other` (must stay).
pub struct World {
    pub _tmp: tempfile::TempDir,
    pub home: ClaudeHome,
    pub app: PathBuf,
    pub temp: PathBuf,
    pub folder: PathBuf,
    pub session: String,
    pub other: String,
}

fn put(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// The files of one session in a world, as paths relative to the three roots: `(home, app, temp)`.
pub fn session_files(id: &str) -> (Vec<String>, Vec<String>, Vec<String>) {
    (
        vec![
            format!("projects/-p/{id}.jsonl"),
            format!("projects/-p/{id}/x"),
            format!("file-history/{id}/starter.json"),
            format!("session-env/{id}/starter"),
        ],
        vec![format!("claude/threads/{id}.json"), format!("claude/threads/{id}.lock"), format!("claude/images/{id}/1.png")],
        vec![format!("-p/{id}/images/1.png")],
    )
}

impl World {
    /// `with_temp`: the home knows the temporary folder (else it is made by `at` alone).
    pub fn new(with_temp: bool) -> World {
        let tmp = tempfile::tempdir().unwrap();
        let home_dir = tmp.path().join("home");
        let app = tmp.path().join("app");
        let temp = tmp.path().join("tmp/claude-1");
        fs::create_dir_all(&home_dir).unwrap();
        let mut home = copy_fixture_home("2.1.341", &home_dir);
        if with_temp {
            home = home.with_temp(&temp);
        }
        let (session, other) = (uuid_of('a'), uuid_of('b'));
        for id in [&session, &other] {
            let (in_home, in_app, in_temp) = session_files(id);
            for rel in &in_home {
                let text = if rel.ends_with(".jsonl") { user_line(id, FIRST, "/p", "hello") } else { "x".to_string() };
                put(&home_dir.join(rel), &text);
            }
            for rel in &in_app {
                put(&app.join(rel), "app");
            }
            for rel in &in_temp {
                put(&temp.join(rel), "png");
            }
        }
        // What sessions share, and what is never a session's: the registry (with a key file), the history, the cache's
        // log, the per-process scratch folder of the temporary folder.
        put(&home_dir.join("history.jsonl"), "{\"display\":\"a\"}\n");
        put(&home_dir.join("sessions/7.json"), &registry_json(7, &other, ""));
        put(&home_dir.join("sessions/7.0000000000000000000000000000000000000000000000000000000000000001.key"), "{}");
        put(&home_dir.join("cache/mcp-logs/log.txt"), "log");
        put(&temp.join("s/1/scratchpad/note.txt"), "note");
        World { _tmp: tmp, home, app, temp, folder: PathBuf::from("/p"), session, other }
    }

    /// Every file of the three roots, not following links.
    pub fn snapshot(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut all = BTreeMap::new();
        for (tag, root) in [("home", self.home.dir()), ("app", self.app.as_path()), ("temp", self.temp.as_path())] {
            if root.exists() {
                for (rel, bytes) in snapshot_exact(root) {
                    all.insert(Path::new(tag).join(rel), bytes);
                }
            }
        }
        all
    }

    /// The snapshot without the files (and their folders) of `session`.
    pub fn without_session(&self, mut snap: BTreeMap<PathBuf, Vec<u8>>, include_temp: bool) -> BTreeMap<PathBuf, Vec<u8>> {
        let (h, a, t) = session_files(&self.session);
        for rel in h.iter().map(|r| Path::new("home").join(r)).chain(a.iter().map(|r| Path::new("app").join(r))) {
            snap.remove(&rel);
        }
        if include_temp {
            for rel in &t {
                snap.remove(&Path::new("temp").join(rel));
            }
        }
        snap
    }
}

// ---- the transcript reader and the conversation ----

use claude_code::conversation::{Conversation, Entry};
use claude_code::record::{Record, Span};
use claude_code::transcript::Reader;
use serde_json::{json, Value};

/// A session file of the fixture folder of `version`: `projects/-p/<last group of the id>.jsonl`.
pub fn fixture_session(version: &str, file: &str) -> PathBuf {
    fixture_dir(version).join("projects/-p").join(file)
}

/// The fixture sessions of 2.1.346 (the last group of their ids).
pub const ONE_PROMPT: &str = "00000000-0000-4000-8000-000000000001.jsonl";
pub const BANG: &str = "00000000-0000-4000-8000-00000000004c.jsonl";
pub const DENIED: &str = "00000000-0000-4000-8000-0000000000ab.jsonl";
pub const COMPACTED: &str = "00000000-0000-4000-8000-0000000000e3.jsonl";

/// The span of line `number` (1-based) of a file, found by splitting the raw bytes: the line's offset and its length
/// without the line break.
pub fn line_span(path: &Path, number: usize) -> Span {
    let bytes = fs::read(path).unwrap();
    let mut offset = 0usize;
    for (index, line) in bytes.split(|b| *b == b'\n').enumerate() {
        if index + 1 == number {
            return Span { offset: offset as u64, len: line.len() as u32 };
        }
        offset += line.len() + 1;
    }
    panic!("the file has no line {number}");
}

/// Every record of a file as the reader gives them: `tail`, then `before` until it returns nothing (bounded).
pub fn read_records(path: &Path, block: u64) -> Vec<Record> {
    let mut reader = Reader::with_block(path, block);
    let mut blocks = vec![reader.tail().unwrap()];
    for _ in 0..200 {
        let earlier = reader.before().unwrap();
        if earlier.is_empty() {
            blocks.reverse();
            return blocks.into_iter().flatten().collect();
        }
        blocks.push(earlier);
    }
    panic!("`before` never reached the start of the file");
}

/// The whole conversation of a file, built block by block from its end.
pub fn read_conversation(path: &Path) -> Conversation {
    let mut reader = Reader::open(path);
    let mut conversation = Conversation::from(reader.tail().unwrap());
    for _ in 0..200 {
        let earlier = reader.before().unwrap();
        if earlier.is_empty() {
            return conversation;
        }
        conversation.prepend(earlier);
    }
    panic!("`before` never reached the start of the file");
}

/// The user's messages of a conversation, as their texts.
pub fn messages(conversation: &Conversation) -> Vec<&str> {
    conversation
        .entries()
        .iter()
        .filter_map(|entry| match entry {
            Entry::Message { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

/// The entries of a conversation that are `Unknown`, as their kinds.
pub fn unknown_kinds(conversation: &Conversation) -> Vec<&str> {
    conversation
        .entries()
        .iter()
        .filter_map(|entry| match entry {
            Entry::Unknown { kind, .. } => Some(kind.as_str()),
            _ => None,
        })
        .collect()
}

/// One JSON line (with its line break) of a made record.
pub fn jline(value: &Value) -> String {
    format!("{value}\n")
}

/// A 2.1.346 `user` row with text: it has `promptSource` as a user's prompt does; `extra` adds or overrides keys.
pub fn user_346(text: &str, extra: Value) -> String {
    let mut row = json!({
        "type": "user", "uuid": "u-made", "sessionId": "s", "timestamp": FIRST, "cwd": "/p", "version": "2.1.346",
        "promptSource": "typed", "message": {"role": "user", "content": text}
    });
    merge(&mut row, extra);
    jline(&row)
}

/// `row` with the keys of `extra` set (a null value removes the key).
pub fn merge(row: &mut Value, extra: Value) {
    for (key, value) in extra.as_object().unwrap() {
        if value.is_null() {
            row.as_object_mut().unwrap().remove(key);
        } else {
            row[key] = value.clone();
        }
    }
}

/// An assistant row whose content is a list of the given blocks.
pub fn assistant_blocks(blocks: Value) -> String {
    jline(&json!({
        "type": "assistant", "uuid": "a-made", "sessionId": "s", "timestamp": LAST, "cwd": "/p", "version": "2.1.346",
        "message": {"role": "assistant", "content": blocks}
    }))
}

/// A made tool call (a `tool_use` block of an assistant row).
pub fn tool_call(id: &str, name: &str, input: Value) -> String {
    assistant_blocks(json!([{"type": "tool_use", "id": id, "name": name, "input": input}]))
}

/// A made tool result row of 2.1.346: it has `toolUseResult` and no `promptSource`.
pub fn tool_result(id: &str, body: &str) -> String {
    jline(&json!({
        "type": "user", "uuid": "r-made", "sessionId": "s", "timestamp": LATER, "cwd": "/p", "version": "2.1.346",
        "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": id, "content": body}]},
        "toolUseResult": body
    }))
}

/// The conversation of a made file with exactly these lines.
pub fn conversation_of(lines: &[String]) -> (tempfile::TempDir, PathBuf, Conversation) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.jsonl");
    fs::write(&path, lines.concat()).unwrap();
    let conversation = read_conversation(&path);
    (dir, path, conversation)
}
