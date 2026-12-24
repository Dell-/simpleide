//! The window's record; the codec's escapes and the layout's rules have tests of their own.

use super::*;
use crate::os::{self, Sameness};
use crate::window_layout::{Form, decode_body_bytes, encode_body_bytes};
use std::fs;
use std::time::{Duration, Instant};

const BODY: &str = "window = 1280 800\nmaximized = no\nside = 200\nsplit = row 10000 2\npanel = terminal 5000\n\
tab = bash 1\nrestore = s-1\nfuture-tab = z\ntab = bash 2\nrestore = s-2\nactive = 0\npanel = terminal 5000\n\
tab = bash 3\nrestore = s-3\nactive = 0\nfocus = 1 0\n";

const HEAD: &str = "format = 1\nfolder = /home/ann/my docs\nstate.terminal = host=/run/x.sock pid=7\n\
future-key = keep me\nstate.editor = a\nprocess = terminal 4242 99\n";

fn example() -> String {
    format!("{HEAD}{BODY}")
}

fn layout() -> WindowLayout {
    decode_body_bytes(BODY.as_bytes(), Form::Record).unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn written(dir: &Path, record: &WindowRecord) -> PathBuf {
    write(dir, 7, 8, record).expect("written")
}

// Break (bug): a newer version's data dropped by an older one; two `format` keys.
#[test]
fn a_record_round_trips_with_its_unknown_keys_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source");
    fs::write(&source, example()).unwrap();
    let record = read(&source).expect("readable");
    assert!(record.head.contains(&Entry::Unknown { key: "future-key".into(), value: b"keep me".to_vec() }));
    let path = written(dir.path(), &record);
    assert_eq!(path, dir.path().join("7-8"));
    let out = text(&fs::read(&path).unwrap());
    assert_eq!(out, example());
    let (head, _) = out.split_once("window = ").unwrap();
    assert_eq!(out.lines().filter(|line| line.starts_with("format")).count(), 1);
    assert!(!head.lines().any(|line| line.starts_with("size") || line.starts_with("maximized")));
}

// Break (bug): the record's own line handling splits a value.
#[test]
fn odd_values_survive_the_record() {
    let dir = tempfile::tempdir().unwrap();
    let mut layout = layout();
    let tab = match layout.root.as_mut().unwrap() {
        crate::window_layout::Node::Split(split) => match &mut split.children[0] {
            crate::window_layout::Node::Panel(panel) => &mut panel.tabs[0],
            _ => panic!("panel"),
        },
        _ => panic!("split"),
    };
    tab.label = "my=shell".into();
    tab.restore = Some("k = v \u{e9} \u{43e}".as_bytes().to_vec());
    let record = WindowRecord {
        folder: Some(PathBuf::from("/home/ann/my = docs \u{e9}")),
        head: vec![Entry::State { component: "terminal".into(), value: "a b=c \u{e9}  ".as_bytes().to_vec() }],
        layout,
    };
    let path = written(dir.path(), &record);
    assert_eq!(read(&path).unwrap(), record);
}

// Break (bug): a second, drifting encoding of the layout inside the record.
#[test]
fn the_layout_is_the_last_block_and_is_the_layouts_own_encoding() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source");
    fs::write(&source, example()).unwrap();
    let record = read(&source).unwrap();
    let out = text(&fs::read(written(dir.path(), &record)).unwrap());
    let (head, rest) = out.split_once("window = ").unwrap();
    let body = format!("window = {rest}");
    assert_eq!(body.as_bytes(), encode_body_bytes(&layout(), Form::Record));
    assert_eq!(decode_body_bytes(body.as_bytes(), Form::Record).unwrap(), layout());
    assert!(!body.contains("format") && !body.contains("state.") && !body.contains("future-key"));
    assert_eq!(head, HEAD);
}

// Break (bug): the layout's decoder takes the record's lines as the last tab's.
#[test]
fn head_lines_stay_in_the_head_and_layout_unknown_lines_stay_in_the_layout() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source");
    fs::write(&source, example()).unwrap();
    let record = read(&source).unwrap();
    assert_eq!(record.head.len(), 4);
    assert!(record.head.contains(&Entry::Process { component: "terminal".into(), pid: 4242, start: 99 }));
    assert_eq!(record.layout, layout());
    let kept = record.layout.panels().next().unwrap().tabs[0].restore_unknown.len();
    assert_eq!(kept, 1, "the unknown line written inside the block stays with its tab");
    assert!(record.layout.panels().last().unwrap().tabs.last().unwrap().restore_unknown.is_empty());
}

fn record_name(pid: u32, start: u64) -> String {
    format!("{pid}-{start}")
}

// Break (bug): a live window's record claimed as a crash leftover.
#[cfg(target_os = "linux")]
#[test]
fn the_listing_returns_only_records_of_gone_processes() {
    let dir = tempfile::tempdir().unwrap();
    let me = std::process::id();
    let my_start = os::process_start(me).unwrap();
    let mut child = std::process::Command::new("sleep").arg("30").spawn().unwrap();
    let (child_pid, child_start) = (child.id(), os::process_start(child.id()).unwrap());
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(os::same_process(child_pid, child_start), Sameness::Gone);
    let touch = |name: String| fs::write(dir.path().join(name), example()).unwrap();
    touch(record_name(me, my_start));
    touch(record_name(child_pid, child_start));
    touch(record_name(me, my_start + 1));
    touch("not-a-record".into());
    touch(format!("{}.tmp", record_name(child_pid, child_start)));
    fs::create_dir(dir.path().join("claimed-5")).unwrap();
    fs::create_dir(dir.path().join(record_name(child_pid, child_start + 1))).unwrap();
    let mut gone = list_gone(dir.path()).unwrap();
    gone.sort();
    let mut expected = vec![dir.path().join(record_name(child_pid, child_start)), dir.path().join(record_name(me, my_start + 1))];
    expected.sort();
    assert_eq!(gone, expected);
    assert!(dir.path().join(record_name(me, my_start)).exists(), "left in place");
}

// Break (bug): both windows showing the same leftovers.
#[test]
fn of_two_claimers_exactly_one_wins() {
    let dir = tempfile::tempdir().unwrap();
    let started = Instant::now();
    for round in 0..100 {
        let path = dir.path().join(format!("{round}-1"));
        fs::write(&path, example()).unwrap();
        let wins: usize = std::thread::scope(|scope| {
            let path = &path;
            let claimers: Vec<_> = [101, 102].map(|pid| scope.spawn(move || claim(path, pid))).into();
            claimers.into_iter().map(|c| c.join().unwrap().unwrap().is_some() as usize).sum()
        });
        assert_eq!(wins, 1, "round {round}");
        assert!(!path.exists());
        assert!(started.elapsed() < Duration::from_secs(30));
    }
    assert!(dir.path().join("claimed-101").exists() || dir.path().join("claimed-102").exists());
}

// Break (bug): a half-written record.
#[cfg(unix)]
#[test]
fn a_failed_write_leaves_the_old_record_intact() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source");
    fs::write(&source, example()).unwrap();
    let record = read(&source).unwrap();
    let path = written(dir.path(), &record);
    let before = fs::read(&path).unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o500)).unwrap();
    let probe = fs::write(dir.path().join("probe"), b"x");
    if probe.is_ok() {
        eprintln!("SKIPPED: the test process can write into a read-only folder (root)");
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        return;
    }
    let mut changed = record.clone();
    changed.folder = Some(PathBuf::from("/elsewhere"));
    let result = write(dir.path(), 7, 8, &changed);
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    assert!(result.is_err());
    assert_eq!(fs::read(&path).unwrap(), before);
}

// Break (bug): data loss on a downgrade.
#[test]
fn an_unreadable_or_wrong_format_record_is_reported_and_left_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let cases = [
        ("format = 2\nwindow = 1 1\nmaximized = no\nside = 0\n".to_string(), "newer format"),
        ("folder = /x\n".to_string(), "no format line"),
        (format!("format = 1\nformat = 1\n{BODY}"), "second format line"),
        ("format = 1\nnot a pair\n".to_string(), "garbage"),
        ("format = 1\nfolder = /x\n".to_string(), "no layout"),
        (format!("format = 1\n{}", BODY.replace("window = 1280 800", "window = 0 0")), "bad layout"),
    ];
    for (index, (content, why)) in cases.iter().enumerate() {
        let path = dir.path().join(format!("r{index}"));
        fs::write(&path, content).unwrap();
        assert!(matches!(read(&path), Err(RecordError::Unreadable { .. })), "{why}");
        assert_eq!(fs::read(&path).unwrap(), content.as_bytes(), "{why}: left in place");
    }
    assert!(matches!(read(&dir.path().join("missing")), Err(RecordError::Io(_))));
}

// Hostile input stays bounded: a huge file and a head with many lines are refused.
#[test]
fn hostile_records_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let big = dir.path().join("big");
    fs::write(&big, format!("format = 1\n{}{BODY}", "state.x = y\n".repeat(MAX_HEAD_ENTRIES + 1))).unwrap();
    assert!(matches!(read(&big), Err(RecordError::Unreadable { .. })));
    let huge = dir.path().join("huge");
    let mut content = example().into_bytes();
    content.extend(std::iter::repeat_n(b'#', MAX_RECORD_BYTES));
    fs::write(&huge, content).unwrap();
    assert!(matches!(read(&huge), Err(RecordError::Unreadable { .. })));
}
