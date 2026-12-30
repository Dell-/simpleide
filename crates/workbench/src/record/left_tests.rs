//! The one list of what gone windows left.

#![cfg(any(target_os = "linux", target_os = "macos"))]

use super::*;
use crate::os;
use std::fs;
use std::process::{Child, Command};
use std::time::{Duration, SystemTime};

/// A `sleep` that ends with the test.
struct Living(Child, u64);

impl Living {
    fn new() -> Self {
        let child = Command::new("sleep").arg("30").spawn().unwrap();
        let start = os::process_start(child.id()).unwrap();
        Living(child, start)
    }

    fn id(&self) -> (u32, u64) {
        (self.0.id(), self.1)
    }
}

impl Drop for Living {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn me() -> (u32, u64) {
    let pid = std::process::id();
    (pid, os::process_start(pid).unwrap())
}

/// A window that is gone: the test's own pid under a start time it does not have.
fn gone(n: u64) -> (u32, u64) {
    let (pid, start) = me();
    (pid, start + n)
}

fn record_text(folder: &str, processes: &[(u32, u64)], extra: &str) -> String {
    let lines: String = processes.iter().map(|(pid, start)| format!("process = terminal {pid} {start}\n")).collect();
    format!("format = 1\nfolder = {folder}\n{lines}{extra}")
}

/// The record file of the window `writer`, last written `age` seconds ago.
fn put(dir: &Path, writer: (u32, u64), age: u64, text: &str) -> PathBuf {
    let path = dir.join(format!("{}-{}", writer.0, writer.1));
    fs::write(&path, text).unwrap();
    let file = fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(SystemTime::now() - Duration::from_secs(age)).unwrap();
    path
}

fn claimed(record: &Path, claimer: (u32, u64)) -> PathBuf {
    claim(record, claimer.0, claimer.1).unwrap().expect("claimed")
}

fn processes(left: &Left) -> Vec<(u32, u64)> {
    let mut found: Vec<_> = left
        .record
        .head
        .iter()
        .filter_map(|entry| match entry {
            Entry::Process { pid, start, .. } => Some((*pid, *start)),
            _ => None,
        })
        .collect();
    found.sort();
    found
}

fn sorted(mut processes: Vec<(u32, u64)>) -> Vec<(u32, u64)> {
    processes.sort();
    processes
}

// Break (bug): a crash of the asking window hides its leftover for ever, or a living one's is offered twice; a
// claimer told by its pid alone.
#[test]
fn a_claim_of_a_gone_claimer_is_listed_and_of_a_living_one_is_not() {
    let dir = tempfile::tempdir().unwrap();
    let (first, second) = (Living::new(), Living::new());
    let gone_claim = claimed(&put(dir.path(), gone(1), 0, &record_text("/a", &[first.id()], "")), gone(2));
    assert_eq!(gone_claim.parent().unwrap(), dir.path().join(format!("claimed-{}-{}", gone(2).0, gone(2).1)));
    claimed(&put(dir.path(), gone(3), 0, &record_text("/b", &[second.id()], "")), me());
    let found = left(dir.path()).unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].files, [gone_claim]);
    assert_eq!(processes(&found[0]), [first.id()]);
}

// Break (bug): a living window's host listed as left over, or a process that has gone offered to be ended.
#[test]
fn only_living_processes_that_nobody_holds_are_listed() {
    let dir = tempfile::tempdir().unwrap();
    let (free, held) = (Living::new(), Living::new());
    put(dir.path(), me(), 0, &record_text("/live", &[held.id()], ""));
    put(dir.path(), gone(1), 0, &record_text("/a", &[free.id(), gone(9), held.id()], "state.terminal = s\n"));
    put(dir.path(), gone(2), 0, &record_text("/b", &[gone(9), held.id()], ""));
    put(dir.path(), gone(3), 0, &record_text("/c", &[], "state.terminal = s\n"));
    let found = left(dir.path()).unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].record.folder, Some(PathBuf::from("/a")));
    assert_eq!(processes(&found[0]), [free.id()]);
    assert!(found[0].record.head.contains(&Entry::State { component: "terminal".into(), value: b"s".to_vec() }));
}

// Break (bug): one host asked about twice; an older state shown for it; a process of an older file left in no list.
#[test]
fn files_that_name_one_process_are_one_leftover_and_the_newest_comes_first() {
    let dir = tempfile::tempdir().unwrap();
    let (shared, extra, alone) = (Living::new(), Living::new(), Living::new());
    let old = put(dir.path(), gone(1), 30, &record_text("/old", &[shared.id(), extra.id()], ""));
    let lone = put(dir.path(), gone(2), 20, &record_text("/lone", &[alone.id()], ""));
    let new = claimed(&put(dir.path(), gone(3), 10, &record_text("/new", &[shared.id()], "")), gone(4));
    let found = left(dir.path()).unwrap();
    let files: Vec<_> = found.iter().map(|left| left.files.clone()).collect();
    assert_eq!(files, [vec![new, old], vec![lone]]);
    assert_eq!(found[0].record.folder, Some(PathBuf::from("/new")));
    assert_eq!(processes(&found[0]), sorted(vec![shared.id(), extra.id()]));
}

// Break (bug): two groups that a later file joins stay two leftovers of one process.
#[test]
fn a_file_that_names_two_processes_joins_their_files() {
    let dir = tempfile::tempdir().unwrap();
    let (first, second) = (Living::new(), Living::new());
    let one = put(dir.path(), gone(1), 10, &record_text("/one", &[first.id()], ""));
    let two = put(dir.path(), gone(2), 20, &record_text("/two", &[second.id()], ""));
    let both = put(dir.path(), gone(3), 30, &record_text("/both", &[first.id(), second.id()], ""));
    let found = left(dir.path()).unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].files, [one, two, both]);
    assert_eq!(processes(&found[0]), sorted(vec![first.id(), second.id()]));
}

const BACK: &str = "back = terminal\n";

// Break (bug): the answer is lost when the claimed file goes back.
#[test]
fn a_record_that_says_back_says_so_after_a_claim_and_a_put_back() {
    let dir = tempfile::tempdir().unwrap();
    let shell = Living::new();
    let path = put(dir.path(), gone(1), 0, &record_text("/a", &[shell.id()], BACK));
    assert_eq!(left(dir.path()).unwrap()[0].back, ["terminal"]);
    let taken = claimed(&path, gone(2));
    assert_eq!(put_back(&taken).unwrap(), Some(path.clone()));
    assert!(!taken.exists());
    assert_eq!(left(dir.path()).unwrap()[0].back, ["terminal"]);
    assert_eq!(put_back(&taken).unwrap(), None, "gone already");
}

// Break (bug): a `back` that is good for ever, so a window that dies while it takes dies at every start.
#[test]
fn back_counts_only_in_the_newest_file_and_only_among_the_records() {
    let dir = tempfile::tempdir().unwrap();
    let shell = Living::new();
    let asked = record_text("/a", &[shell.id()], BACK);
    let silent = record_text("/a", &[shell.id()], "");
    let back = || {
        let found = left(dir.path()).unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        found[0].back.clone()
    };
    let used = claimed(&put(dir.path(), gone(1), 20, &asked), gone(2));
    assert!(back().is_empty(), "a gone claimer's file, alone");
    let newer = put(dir.path(), gone(3), 10, &silent);
    assert!(back().is_empty(), "beside a newer record");
    fs::remove_file(&used).unwrap();
    fs::remove_file(&newer).unwrap();
    put(dir.path(), gone(1), 20, &asked);
    assert_eq!(back(), ["terminal"]);
    put(dir.path(), gone(3), 10, &silent);
    assert!(back().is_empty(), "an older record's word");
}

// Break (bug): a claim of a claimed file lands in a folder inside a folder, which nobody lists.
#[test]
fn a_file_of_a_gone_claimer_is_claimed_beside_its_folder() {
    let dir = tempfile::tempdir().unwrap();
    let first = claimed(&put(dir.path(), gone(1), 0, &record_text("/a", &[], "")), gone(2));
    let second = claimed(&first, gone(3));
    assert_eq!(second, dir.path().join(format!("claimed-{}-{}", gone(3).0, gone(3).1)).join(first.file_name().unwrap()));
}

// Break (bug): a file under a record's name that hangs the list or is read through.
#[test]
fn a_link_a_pipe_and_an_oversized_file_are_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let shell = Living::new();
    let text = record_text("/a", &[shell.id()], "");
    let good = put(dir.path(), gone(1), 0, &text);
    let at = |writer: (u32, u64)| dir.path().join(format!("{}-{}", writer.0, writer.1));
    let target = dir.path().join("target");
    fs::write(&target, &text).unwrap();
    std::os::unix::fs::symlink(&target, at(gone(2))).unwrap();
    assert!(Command::new("mkfifo").arg(at(gone(3))).status().unwrap().success());
    let mut oversized = text.clone().into_bytes();
    oversized.extend(std::iter::repeat_n(b'#', MAX_RECORD_BYTES));
    fs::write(at(gone(4)), oversized).unwrap();
    fs::write(at(gone(5)), "not a record\n").unwrap();
    fs::write(dir.path().join(format!("{}-{}.tmp", gone(6).0, gone(6).1)), &text).unwrap();
    let (sender, receiver) = std::sync::mpsc::channel();
    let folder = dir.path().to_path_buf();
    std::thread::spawn(move || sender.send(left(&folder)));
    let found = receiver.recv_timeout(Duration::from_secs(10)).expect("the list ends at once").unwrap();
    let files: Vec<_> = found.iter().map(|left| left.files.clone()).collect();
    assert_eq!(files, [vec![good]]);
}

/// What stays of `paths` after a sweep that keeps `keep`.
fn swept(dir: &Path, keep: Option<&Path>, paths: &[&PathBuf]) -> Vec<bool> {
    let failed = sweep(dir, keep).unwrap();
    assert!(failed.is_empty(), "{failed:?}");
    paths.iter().map(|path| path.exists()).collect()
}

// Break (bug): the sweep of a launch deletes the only way back to a running process, or claims that stay for ever.
#[test]
fn a_sweep_removes_a_file_only_when_nothing_is_lost_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let (living, recorded, taken) = (Living::new(), Living::new(), Living::new());
    let put = |n, processes: &[_]| put(dir.path(), gone(n), 0, &record_text("/a", processes, ""));
    put_live(dir.path(), recorded.id());
    let claim_of_dead = claimed(&put(1, &[gone(9)]), gone(2));
    let claim_of_living = claimed(&put(3, &[living.id()]), gone(4));
    claimed(&put(5, &[taken.id()]), me());
    let orphan = put(6, &[living.id()]);
    let dead = put(7, &[gone(9)]);
    let stale = put(8, &[recorded.id(), gone(9)]);
    let partly = put(10, &[recorded.id(), living.id()]);
    let beside_a_claim = put(11, &[taken.id()]);
    let still_read = put(12, &[]);
    let unreadable = dir.path().join(format!("{}-{}", gone(13).0, gone(13).1));
    fs::write(&unreadable, "not a record\n").unwrap();
    let paths = [&claim_of_living, &orphan, &partly, &beside_a_claim, &still_read];
    assert_eq!(swept(dir.path(), Some(&still_read), &paths), [true; 5]);
    let removed = [&claim_of_dead, &dead, &stale, &unreadable];
    assert_eq!(removed.map(|path| path.exists()), [false; 4]);
    assert!(!claim_of_dead.parent().unwrap().exists(), "the gone claimer's folder goes with its last file");
    assert!(claim_of_living.parent().unwrap().exists());
}

fn put_live(dir: &Path, process: (u32, u64)) {
    put(dir, me(), 0, &record_text("/live", &[process], ""));
}

fn skipped(reason: &str) {
    use std::io::Write as _;
    eprintln!("SKIPPED {reason}");
    if let Some(log) = std::env::var_os("SKIP_LOG") {
        writeln!(fs::OpenOptions::new().append(true).create(true).open(log).unwrap(), "{reason}").unwrap();
    }
}

// Break (bug): a record that only could not be read this time is deleted with the way to its processes.
#[test]
fn a_sweep_keeps_and_reports_a_record_it_cannot_read() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = put(dir.path(), gone(1), 0, &record_text("/a", &[], ""));
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::File::open(&path).is_ok() {
        skipped("a_sweep_keeps_and_reports_a_record_it_cannot_read: this user reads any file");
        return;
    }
    let failed = sweep(dir.path(), None).unwrap();
    assert_eq!(failed.iter().map(|(path, _)| path).collect::<Vec<_>>(), [&path]);
    assert!(path.exists());
}

// Break (bug): an opening takes another folder's terminals before its own.
#[test]
fn a_search_gives_the_folders_leftovers_first_and_each_part_newest_first() {
    let dir = tempfile::tempdir().unwrap();
    let shells = [Living::new(), Living::new(), Living::new(), Living::new()];
    let put = |n: usize, age, folder| put(dir.path(), gone(n as u64 + 1), age, &record_text(folder, &[shells[n].id()], ""));
    let other_new = put(0, 10, "/b");
    let own_old = put(1, 40, "/a");
    let own_new = put(2, 20, "/a");
    let slashed = put(3, 30, "/a/");
    let files = |folder: Option<&str>| -> Vec<PathBuf> {
        search(dir.path(), folder.map(Path::new)).unwrap().into_iter().flat_map(|left| left.files).collect()
    };
    assert_eq!(files(Some("/a")), [&own_new, &own_old, &other_new, &slashed].map(PathBuf::clone));
    assert_eq!(files(None), [other_new, own_new, slashed, own_old]);
}

// Break (bug): two windows take one host, or each takes a part of its files.
#[test]
fn of_two_claimers_of_a_leftover_one_gets_every_file() {
    let dir = tempfile::tempdir().unwrap();
    let shell = Living::new();
    let text = record_text("/a", &[shell.id()], "state.terminal = s\n");
    let old = put(dir.path(), gone(1), 20, &text);
    let new = put(dir.path(), gone(2), 10, &text);
    let found = left(dir.path()).unwrap();
    let other = Living::new();
    let taken = claim_left(&found[0], me().0, me().1).unwrap().expect("claimed");
    assert_eq!(claim_left(&found[0], other.id().0, other.id().1).unwrap(), None);
    assert_eq!(taken.iter().map(|path| path.file_name()).collect::<Vec<_>>(), [new.file_name(), old.file_name()]);
    assert!(left(dir.path()).unwrap().is_empty(), "held by its claimer");
    for path in &taken {
        put_back(path).unwrap();
    }
    assert_eq!([&new, &old].map(|path| fs::read_to_string(path).unwrap()), [text.clone(), text]);
}

// Break (bug): a claimed file moved back writes over the record its living writer has written since.
#[test]
fn a_put_back_never_writes_over_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = put(dir.path(), gone(1), 60, &record_text("/older", &[], ""));
    let taken = claimed(&path, me());
    put(dir.path(), gone(1), 0, &record_text("/newer", &[], ""));
    assert_eq!(put_back(&taken).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read_to_string(&path).unwrap(), record_text("/newer", &[], ""));
    assert!(taken.exists());
}

// Break (bug): the older file of two with one name is moved over the newest, whose processes are then named nowhere.
#[test]
fn a_claim_of_two_files_with_one_name_keeps_the_newest() {
    let dir = tempfile::tempdir().unwrap();
    let process = Living::new();
    let older = put(dir.path(), gone(1), 60, &record_text("/older", &[process.id()], ""));
    let older = claimed(&older, gone(2));
    let newest = record_text("/newest", &[process.id()], "");
    put(dir.path(), gone(1), 0, &newest);
    let found = left(dir.path()).unwrap();
    let taken = claim_left(&found[0], me().0, me().1).unwrap().expect("claimed");
    assert_eq!(taken.len(), 1);
    assert_eq!(fs::read_to_string(&taken[0]).unwrap(), newest);
    assert!(older.exists());
}

fn asked(dir: &Path, processes: &[(u32, u64)]) -> io::Result<bool> {
    let head = processes.iter().map(|&(pid, start)| Entry::Process { component: "terminal".into(), pid, start });
    held(dir, &WindowRecord { folder: None, head: head.collect(), layout: None }, me())
}

// Break (bug): a second owner of a host that a living window or claimer holds, or one that a record nobody can read
// may hold.
#[test]
fn a_living_claimer_holds_and_an_unreadable_record_of_the_living_cannot_tell() {
    let (claimer, host) = (Living::new(), Living::new());
    let dir = tempfile::tempdir().unwrap();
    claimed(&put(dir.path(), gone(1), 0, &record_text("/a", &[host.id()], "")), claimer.id());
    assert!(asked(dir.path(), &[host.id()]).unwrap());

    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), gone(2), 0, "not a record");
    assert!(!asked(dir.path(), &[host.id()]).unwrap());
    put(dir.path(), claimer.id(), 0, "not a record");
    assert!(asked(dir.path(), &[host.id()]).is_err());
}

// Break (bug): a window that asks after its own claim finds itself and never acts; another claimer's not seen.
#[test]
fn the_askers_own_claim_does_not_hold() {
    let (claimer, host) = (Living::new(), Living::new());
    let dir = tempfile::tempdir().unwrap();
    claimed(&put(dir.path(), gone(1), 0, &record_text("/a", &[host.id()], "")), me());
    assert!(!asked(dir.path(), &[host.id()]).unwrap());
    claimed(&put(dir.path(), gone(2), 0, &record_text("/a", &[host.id()], "")), claimer.id());
    assert!(asked(dir.path(), &[host.id()]).unwrap());
}

// Break (bug): the terminals of a window that lives and has not written its record back are ended or taken.
#[test]
fn a_claimed_file_of_a_living_writer_cannot_tell_until_its_own_record_answers() {
    let (writer, host, other) = (Living::new(), Living::new(), Living::new());
    let dir = tempfile::tempdir().unwrap();
    claimed(&put(dir.path(), writer.id(), 0, &record_text("/a", &[host.id()], "")), me());
    assert!(asked(dir.path(), &[host.id()]).is_err(), "no record of it");
    assert!(!asked(dir.path(), &[other.id()]).unwrap(), "the claimed file does not name it");

    let own = |text: &str| put(dir.path(), writer.id(), 0, text);
    own("not a record");
    assert!(asked(dir.path(), &[host.id()]).is_err(), "an unreadable one");
    own(&record_text("/a", &[other.id()], "hand-over = 2\n"));
    assert!(asked(dir.path(), &[host.id()]).is_err(), "a hand-over's without it");
    own(&record_text("/a", &[other.id()], ""));
    assert!(!asked(dir.path(), &[host.id()]).unwrap(), "a running one without it");
    own(&record_text("/a", &[host.id()], ""));
    assert!(asked(dir.path(), &[host.id()]).unwrap(), "one with it");
}

// Break (bug): a claimed file removed while it alone names a living process, or kept for one that has ended.
#[test]
fn a_claimed_record_is_settled_once_each_living_process_is_named() {
    let record = |processes: &[(u32, u64)]| WindowRecord {
        folder: None,
        head: processes.iter().map(|&(pid, start)| Entry::Process { component: "terminal".into(), pid, start }).collect(),
        layout: None,
    };
    let lives = |pid, _| pid != 3;
    let claimed = record(&[(1, 10), (2, 20), (3, 30)]);
    assert!(settled(&claimed, &record(&[(2, 20), (1, 10)]), lives), "the ended one needs no name");
    assert!(!settled(&claimed, &record(&[(1, 10)]), lives), "one not named");
    assert!(!settled(&claimed, &record(&[(1, 10), (2, 21)]), lives), "the same pid with another start time");
}

// Break (bug): a claim made between the listing and the reading hides the living claimer that holds the host.
#[test]
fn a_file_that_went_while_it_was_read_is_looked_for_once_more() {
    let (claimer, host) = (Living::new(), Living::new());
    let dir = tempfile::tempdir().unwrap();
    let record = WindowRecord {
        folder: None,
        head: vec![Entry::Process { component: "terminal".into(), pid: host.id().0, start: host.id().1 }],
        layout: None,
    };
    let held_after_one_vanished = || {
        let mut readings = 0;
        left::held_in(
            || {
                let mut files = left::read_files(dir.path(), Some(me()))?;
                readings += 1;
                if readings == 1 {
                    files.held.clear();
                    files.vanished = true;
                }
                Ok(files)
            },
            &record,
        )
    };
    assert!(!held_after_one_vanished().unwrap(), "nothing holds it");
    claimed(&put(dir.path(), gone(1), 0, &record_text("/a", &[host.id()], "")), claimer.id());
    assert!(held_after_one_vanished().unwrap(), "the claim is found");
}

// Break (bug): a living window taken for gone, so that its record is taken as a come-back.
#[test]
fn a_writer_is_gone_by_the_pid_and_start_time_of_the_name() {
    let dir = Path::new("/records");
    let named = |(pid, start): (u32, u64)| dir.join(format!("{pid}-{start}"));
    assert!(writer_gone(&named(gone(1))));
    assert!(!writer_gone(&named(me())));
    assert!(!writer_gone(&dir.join("notes")));
}

fn unseen_by_me(dir: &Path, claimed: &[PathBuf], seen: &[u32]) -> Unseen {
    unseen(dir, claimed, &seen.iter().copied().collect(), me()).unwrap()
}

fn files_of(leftovers: &[Left]) -> Vec<Vec<PathBuf>> {
    leftovers.iter().map(|left| left.files.clone()).collect()
}

// Break (bug): a host that a tab shows asked about, or an ended one; one host asked about twice; a file that names
// nothing living kept for ever.
#[test]
fn of_the_claimed_files_what_no_tab_has_is_left_and_what_names_nothing_living_is_spare() {
    let dir = tempfile::tempdir().unwrap();
    let (free, shown) = (Living::new(), Living::new());
    let mine = |writer: u64, age: u64, processes: &[(u32, u64)]| {
        claimed(&put(dir.path(), gone(writer), age, &record_text("/a", processes, "")), me())
    };
    let older = mine(1, 30, &[free.id()]);
    let newer = mine(2, 10, &[free.id(), shown.id(), gone(9)]);
    let ended = mine(3, 0, &[gone(9)]);
    let in_a_tab = mine(4, 0, &[shown.id()]);
    let files = [older.clone(), newer.clone(), ended.clone(), in_a_tab.clone()];

    let found = unseen_by_me(dir.path(), &files, &[shown.id().0]);

    assert_eq!(files_of(&found.left), [vec![newer.clone(), older]]);
    assert_eq!(processes(&found.left[0]), [free.id()]);
    assert!(found.unsure.is_empty(), "{:?}", found.unsure);
    assert_eq!(found.spare, [ended]);
    assert!(files.iter().all(|file| file.exists()), "it reads only");
}

// Break (bug): a question about the shells a living window still has; a claimed file removed while another claimer
// is the only one to name a host, while a tab waits for it, or on the word of this window's own record.
#[test]
fn a_claimed_file_is_spare_once_another_living_windows_own_record_names_its_processes() {
    let (host, waited, window, claimer) = (Living::new(), Living::new(), Living::new(), Living::new());
    let both = record_text("/a", &[host.id(), waited.id()], "");
    let case = |arrange: &dyn Fn(&Path)| {
        let dir = tempfile::tempdir().unwrap();
        let file = claimed(&put(dir.path(), gone(1), 0, &record_text("/a", &[host.id()], "")), me());
        arrange(dir.path());
        (unseen_by_me(dir.path(), std::slice::from_ref(&file), &[]), file)
    };

    let (found, file) = case(&|dir| drop(put(dir, window.id(), 0, &both)));
    assert_eq!((found.spare, found.left.len()), (vec![file], 0), "a living window's own record");

    let (found, _) = case(&|dir| drop(claimed(&put(dir, gone(2), 0, &both), claimer.id())));
    assert_eq!((found.spare.len(), found.left.len()), (0, 0), "another living claimer");

    let (found, _) = case(&|dir| drop(put(dir, me(), 0, &both)));
    assert_eq!((found.spare.len(), found.left.len()), (0, 0), "this window's own record");

    let dir = tempfile::tempdir().unwrap();
    let file = claimed(&put(dir.path(), gone(1), 0, &both), me());
    put(dir.path(), window.id(), 0, &both);
    let found = unseen_by_me(dir.path(), &[file], &[waited.id().0]);
    assert_eq!((found.spare.len(), found.left.len()), (0, 0), "a tab waits for one of them");
}

// Break (bug): an act offered on shells their living writer may still have.
#[test]
fn a_leftover_is_unsure_while_its_living_writers_record_does_not_say_who_has_the_host() {
    let (host, other, writer) = (Living::new(), Living::new(), Living::new());
    let dir = tempfile::tempdir().unwrap();
    let file = claimed(&put(dir.path(), writer.id(), 0, &record_text("/a", &[host.id()], "")), me());
    let found = || {
        let found = unseen_by_me(dir.path(), std::slice::from_ref(&file), &[]);
        (files_of(&found.left), files_of(&found.unsure))
    };
    let (none, one) = (Vec::<Vec<PathBuf>>::new(), vec![vec![file.clone()]]);

    assert_eq!(found(), (none.clone(), one.clone()), "no record of the writer");
    put(dir.path(), writer.id(), 0, &record_text("/a", &[other.id()], "hand-over = 1\n"));
    assert_eq!(found(), (none.clone(), one.clone()), "a hand-over's record");
    put(dir.path(), writer.id(), 0, &record_text("/a", &[other.id()], ""));
    assert_eq!(found(), (one, none), "a running one without the host");
}

fn name_of(owner: (u32, u64)) -> String {
    format!("{}-{}", owner.0, owner.1)
}

fn text_of(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

// Break (bug): half a leftover left claimed, which still holds its host, so that no launch lists it; a file
// written over; a newer state listed behind an older one.
#[test]
fn a_put_back_leftover_is_listed_again_whole_and_writes_over_no_file() {
    let dir = tempfile::tempdir().unwrap();
    let (host, extra) = (Living::new(), Living::new());
    let older = claimed(&put(dir.path(), gone(1), 30, &record_text("/old", &[host.id(), extra.id()], "")), me());
    let newer = claimed(&put(dir.path(), gone(2), 10, &record_text("/new", &[host.id()], "")), me());
    let taken = put(dir.path(), gone(2), 0, "of another window");

    let back = put_back_left(&[newer.clone(), older.clone()], Back::Keep, false).unwrap();

    assert_eq!(text_of(&taken), "of another window");
    assert!(!newer.exists() && !older.exists());
    assert_eq!(back.len(), 2);
    assert_eq!(back[1], dir.path().join(name_of(gone(1))));
    assert_ne!(back[0], taken);
    assert_eq!(files_of(&left(dir.path()).unwrap()), [back]);
}

// Break (bug): a new window that takes unasked a second time what a part has been given; the answer of a
// press lost on the way.
#[test]
fn the_line_that_asks_for_a_part_back_is_kept_dropped_or_set_by_the_put_back() {
    let host = Living::new();
    for (way, wanted) in [(Back::Keep, vec!["terminal"]), (Back::Drop, vec![]), (Back::Set("other"), vec!["terminal", "other"])] {
        let dir = tempfile::tempdir().unwrap();
        let text = record_text("/a", &[host.id()], "back = terminal\nstate.terminal = s\n");
        let older = claimed(&put(dir.path(), gone(1), 30, &record_text("/old", &[host.id()], "")), me());
        let newer = claimed(&put(dir.path(), gone(2), 10, &text), me());

        let back = put_back_left(&[newer, older], way, false).unwrap();

        let found = left(dir.path()).unwrap();
        assert_eq!(files_of(&found), [back], "{wanted:?}: the newest is still the newest");
        assert_eq!(found[0].back, wanted);
        assert!(found[0].record.head.contains(&Entry::State { component: "terminal".into(), value: b"s".to_vec() }));
    }
}

// Break (bug): the file of a writer that lives moved under the writer's own name, which it writes again, or moved at
// all at a restart; a file that still counts as held after its way back.
#[test]
fn the_file_of_a_living_writer_stays_claimed_unless_it_may_go_under_another_name() {
    let (host, other, writer) = (Living::new(), Living::new(), Living::new());
    let dir = tempfile::tempdir().unwrap();
    let file = claimed(&put(dir.path(), writer.id(), 0, &record_text("/a", &[host.id()], "")), me());
    let own = put(dir.path(), writer.id(), 0, &record_text("/a", &[other.id()], ""));
    let own_text = text_of(&own);

    assert!(put_back_left(std::slice::from_ref(&file), Back::Keep, false).unwrap().is_empty());
    assert!(file.exists());

    let back = put_back_left(std::slice::from_ref(&file), Back::Set("terminal"), true).unwrap();
    assert!(!file.exists() && back.len() == 1 && back[0] != own);
    assert!(back[0].file_name().unwrap().to_str().unwrap().starts_with(&format!("{}-", writer.id().0)));
    assert_eq!(text_of(&own), own_text);
    let record = read(&back[0]).unwrap();
    assert!(!held(dir.path(), &record, me()).unwrap());
    assert_eq!(left(dir.path()).unwrap()[0].back, ["terminal"]);
}

// Break (bug): a failure on the way that leaves one file among the records and one claimed.
#[test]
fn a_leftover_of_which_one_file_cannot_go_back_stays_claimed_whole() {
    let dir = tempfile::tempdir().unwrap();
    let host = Living::new();
    let older = claimed(&put(dir.path(), gone(1), 30, &record_text("/old", &[host.id()], "")), me());
    // A folder takes no hard link.
    let stuck = older.with_file_name(name_of(gone(2)));
    fs::create_dir(&stuck).unwrap();

    assert!(put_back_left(&[stuck.clone(), older.clone()], Back::Keep, false).is_err());

    assert!(older.exists() && stuck.exists());
    assert!(!dir.path().join(name_of(gone(1))).exists());
}
