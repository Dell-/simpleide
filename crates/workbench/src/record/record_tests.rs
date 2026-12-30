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
        layout: Some(layout),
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
    assert_eq!(record.layout, Some(layout()));
    let kept = record.layout.as_ref().unwrap().panels().next().unwrap().tabs[0].restore_unknown.len();
    assert_eq!(kept, 1, "the unknown line written inside the block stays with its tab");
    assert!(record.layout.as_ref().unwrap().panels().last().unwrap().tabs.last().unwrap().restore_unknown.is_empty());
}

fn record_name(pid: u32, start: u64) -> String {
    format!("{pid}-{start}")
}

// Break (bug): a live window's record claimed as a crash leftover.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_sweep_reaches_only_the_files_of_gone_processes() {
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
    touch(format!("{}.tmp", record_name(me, my_start)));
    fs::create_dir(dir.path().join("claimed-5")).unwrap();
    fs::create_dir(dir.path().join(record_name(child_pid, child_start + 1))).unwrap();
    assert!(sweep(dir.path(), None).unwrap().is_empty());
    let kept = |name: String| dir.path().join(name).exists();
    assert!(!kept(record_name(child_pid, child_start)));
    assert!(!kept(format!("{}.tmp", record_name(child_pid, child_start))));
    assert!(!kept(record_name(me, my_start + 1)));
    assert!(kept(record_name(me, my_start)) && kept(format!("{}.tmp", record_name(me, my_start))));
    assert!(kept("not-a-record".into()) && kept("claimed-5".into()));
    assert!(kept(record_name(child_pid, child_start + 1)), "a folder");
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
            let claimers: Vec<_> = [101, 102].map(|pid| scope.spawn(move || claim(path, pid, 5))).into();
            claimers.into_iter().map(|c| c.join().unwrap().unwrap().is_some() as usize).sum()
        });
        assert_eq!(wins, 1, "round {round}");
        assert!(!path.exists());
        assert!(started.elapsed() < Duration::from_secs(30));
    }
    assert!(dir.path().join("claimed-101-5").exists() || dir.path().join("claimed-102-5").exists());
}

fn newer() -> WindowRecord {
    WindowRecord { folder: Some("/newer".into()), head: Vec::new(), layout: None }
}

// Break (bug): a record its window has written again since the launch read it, moved away from that window.
#[test]
fn a_record_is_claimed_only_while_it_is_the_one_that_was_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = written(dir.path(), &newer());
    let seen = WindowRecord { folder: Some("/seen".into()), ..newer() };
    assert_eq!(claim_read(&path, &seen, 101, 5).unwrap(), None);
    assert!(path.exists() && !dir.path().join("claimed-101-5").exists(), "the file was moved");

    let claimed = dir.path().join("claimed-101-5").join("7-8");
    assert_eq!(claim_read(&path, &newer(), 101, 5).unwrap(), Some(claimed.clone()));
    assert!(claimed.exists() && !path.exists());
    assert_eq!(claim_read(&path, &newer(), 102, 5).unwrap(), None, "gone");
}

// Break (bug): a record changed between the look and the rename stays claimed, or is put over a newer one.
#[test]
fn a_claimed_file_that_is_another_record_goes_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = written(dir.path(), &newer());
    let bytes = fs::read(&path).unwrap();
    let seen = WindowRecord { folder: Some("/seen".into()), ..newer() };
    let claimed = claim(&path, 101, 5).unwrap().unwrap();
    assert_eq!(keep_if_same(claimed.clone(), &seen).unwrap(), None);
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert!(!claimed.exists());

    let claimed = claim(&path, 101, 5).unwrap().unwrap();
    fs::write(&path, example()).unwrap();
    assert_eq!(keep_if_same(claimed.clone(), &seen).unwrap(), None);
    assert_eq!(fs::read_to_string(&path).unwrap(), example(), "the newer record was written over");
    assert!(!claimed.exists(), "the older copy stays");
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

// Break: the record's format broken for a window that has no layout to keep.
#[test]
fn a_record_without_a_layout_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source");
    fs::write(&source, HEAD).unwrap();
    let record = read(&source).expect("readable");
    assert_eq!(record.layout, None);
    let path = written(dir.path(), &record);
    assert_eq!(text(&fs::read(&path).unwrap()), HEAD);
    assert_eq!(read(&path).unwrap(), record);
}

#[cfg(unix)]
fn mode_of(path: &Path) -> u32 {
    std::os::unix::fs::PermissionsExt::mode(&fs::metadata(path).unwrap().permissions()) & 0o777
}

// Break: a record others can read, or a write that goes through somebody's link. The umask is the process's, so
// the test runs itself again in a process of its own.
#[cfg(unix)]
#[test]
fn a_written_record_is_private_and_never_follows_a_link() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    if std::env::var_os("RECORD_UMASK").is_none() {
        let child = std::process::Command::new("sh")
            .args(["-c", "umask 0002; exec \"$0\" \"$@\""])
            .arg(std::env::current_exe().unwrap())
            .args(["--exact", "record::record_tests::a_written_record_is_private_and_never_follows_a_link"])
            .env("RECORD_UMASK", "0002")
            .output()
            .unwrap();
        let out = text(&child.stdout);
        assert!(child.status.success() && out.contains("1 passed"), "{out}{}", text(&child.stderr));
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let record = WindowRecord { folder: None, head: Vec::new(), layout: None };
    let path = written(dir.path(), &record);
    assert_eq!(mode_of(&path), 0o600, "new");

    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(mode_of(&written(dir.path(), &record)), 0o600, "over a record of mode 0644");

    let target = dir.path().join("target");
    fs::write(&target, "theirs").unwrap();
    symlink(&target, dir.path().join("7-8.tmp")).unwrap();
    let path = written(dir.path(), &record);
    assert_eq!(fs::read_to_string(&target).unwrap(), "theirs");
    assert!(fs::symlink_metadata(&path).unwrap().is_file());
    assert_eq!(mode_of(&path), 0o600, "over a link");
}

/// `read_named` on a thread of its own, so that a read that waits fails the test instead of hanging it.
#[cfg(unix)]
fn read_in_time(dir: &Path, name: &str, folder: &str) -> Result<WindowRecord, RecordError> {
    let (sender, receiver) = std::sync::mpsc::channel();
    let (dir, name, folder) = (dir.to_path_buf(), name.to_string(), PathBuf::from(folder));
    std::thread::spawn(move || {
        let _ = sender.send(read_named(&dir, &name, &folder));
    });
    receiver.recv_timeout(Duration::from_secs(10)).expect("the read ends at once")
}

// Break: a file that makes the app connect elsewhere; a launch that never draws.
#[cfg(unix)]
#[test]
fn read_named_reads_only_the_named_record_of_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let folder = "/home/ann/my docs";
    let put = |name: &str, content: &[u8]| fs::write(dir.path().join(name), content).unwrap();
    put("12-34", example().as_bytes());
    let record = read_in_time(dir.path(), "12-34", folder).expect("the named record");
    assert_eq!(record.folder, Some(PathBuf::from(folder)));
    assert_eq!(record.layout, Some(layout()));

    std::os::unix::fs::symlink(dir.path().join("12-34"), dir.path().join("1-1")).unwrap();
    fs::create_dir(dir.path().join("1-2")).unwrap();
    assert!(std::process::Command::new("mkfifo").arg(dir.path().join("1-3")).status().unwrap().success());
    let mut oversized = example().into_bytes();
    oversized.extend(std::iter::repeat_n(b'#', MAX_RECORD_BYTES));
    put("1-4", &oversized);
    put("1-5", example().replace("folder = /home/ann/my docs\n", "").as_bytes());
    for name in ["+12-+34", "012-34", "12-34.tmp", "12", "record"] {
        put(name, example().as_bytes());
    }
    fs::create_dir(dir.path().join("sub")).unwrap();
    let cases = [
        ("1-1", folder, "a link"),
        ("1-2", folder, "a folder"),
        ("1-3", folder, "a named pipe"),
        ("1-4", folder, "an oversized file"),
        ("1-5", folder, "a record of no folder"),
        ("1-6", folder, "no such file"),
        ("+12-+34", folder, "signed numbers"),
        ("012-34", folder, "a leading zero"),
        ("12-34.tmp", folder, "a temporary file"),
        ("12", folder, "one number"),
        ("record", folder, "no numbers"),
        ("sub/../12-34", folder, "a path"),
        ("12-34", "/home/ann/other", "another folder"),
        ("12-34", "/home/ann/my docs/", "another spelling of the folder"),
    ];
    for (name, folder, why) in cases {
        assert!(read_in_time(dir.path(), name, folder).is_err(), "{why}");
    }
}

// Break: a live window's process called gone, or no reason to show when a start time cannot be read.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_process_is_told_by_its_pid_and_start_time() {
    let me = std::process::id();
    let start = process_start(me).expect("own start time");
    assert!(same_process(me, start));
    assert!(!same_process(me, start + 1));
    assert_eq!(process_start(u32::MAX).expect_err("no such process").kind(), io::ErrorKind::NotFound);
}
