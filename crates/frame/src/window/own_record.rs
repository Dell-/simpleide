//! This window's own record file: it follows what the parts hold while a folder is open, and a hand-over takes it over
//! until it ends.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use contract::points::WindowState;
use contract::{KeptState, LaunchFacts};
use gpui_kit::base::async_util::{Sender, unbounded};
use gpui_kit::{AppContext as _, Context, Task};
use workbench::private_file;
use workbench::record::{self, Entry, RecordError, WindowRecord};

use super::AppWindow;

const RETRY_AFTER: Duration = Duration::from_secs(2);
const MOST_RETRIES: u8 = 5;
/// How long a close waits for its removals.
const CLOSE_LIMIT: Duration = Duration::from_millis(200);

/// The record file of one hand-over: removed when dropped, so also when the write's answer is nobody's any more.
pub(super) struct Record(pub(super) PathBuf);

impl Record {
    /// Removes the file now; true when it was gone already, so the new window has deleted it. Any other failure
    /// means that it was there.
    pub(super) fn remove(mut self) -> bool {
        remove_record(&std::mem::take(&mut self.0))
    }

    /// The file stays: removing it is now the caller's.
    fn keep(mut self) -> PathBuf {
        std::mem::take(&mut self.0)
    }
}

impl Drop for Record {
    fn drop(&mut self) {
        // A crash by panic keeps the record: it names programs that run on.
        if !self.0.as_os_str().is_empty() && !std::thread::panicking() {
            remove_record(&self.0);
        }
    }
}

fn remove_record(path: &Path) -> bool {
    let Err(error) = record::remove(path) else { return false };
    let gone = error.kind() == io::ErrorKind::NotFound;
    if !gone {
        log::warn!("cannot remove {}: {error}", path.display());
    }
    gone
}

pub(super) fn records_folder(facts: &dyn LaunchFacts) -> Option<PathBuf> {
    private_file::kind_folder(&|name| facts.var(name), "windows")
}

/// Blocking (files). `start_of` gives a process's start time; none leaves the process out. `hand_over` numbers a
/// restart's record, so that two hand-overs of one state are two records.
pub(super) fn write_record(
    records: Option<PathBuf>,
    folder: PathBuf,
    states: Vec<(&'static str, KeptState)>,
    mut start_of: impl FnMut(u32) -> io::Result<Option<u64>>,
    hand_over: Option<u64>,
) -> io::Result<Record> {
    let records = records.ok_or_else(|| io::Error::other("there is no state folder"))?;
    let pid = std::process::id();
    let start = record::process_start(pid)?;
    let mut head = Vec::new();
    for (component, state) in states {
        head.push(Entry::State { component: component.to_string(), value: state.text.into_bytes() });
        for pid in state.processes {
            let Some(start) = start_of(pid)? else { continue };
            head.push(Entry::Process { component: component.to_string(), pid, start });
        }
    }
    if let Some(number) = hand_over {
        head.push(Entry::Unknown { key: record::HAND_OVER.to_string(), value: number.to_string().into_bytes() });
    }
    let record = WindowRecord { folder: Some(folder), head, layout: None };
    match record::write(&records, pid, start, &record) {
        Ok(path) => Ok(Record(path)),
        Err(RecordError::Io(error)) => Err(error),
        Err(RecordError::Unreadable { .. }) => Err(io::ErrorKind::InvalidData.into()),
    }
}

/// What the record of a working window says.
#[derive(Clone, PartialEq, Eq)]
struct Held {
    folder: PathBuf,
    states: Vec<(&'static str, KeptState)>,
}

/// A record of a gone window that this one has claimed.
#[derive(Clone)]
struct Claimed {
    path: PathBuf,
    /// A part was given the state the file holds.
    #[allow(dead_code, reason = "read by the act that brings back")]
    given: bool,
}

/// The record while the window works: one write or removal at a time, the newest state last.
#[derive(Default)]
pub(super) struct OwnRecord {
    wanted: Option<Held>,
    /// What the file holds; none also once a hand-over has written its own there.
    on_disk: Option<(Held, PathBuf)>,
    /// Not written again before the retry's time, or for good after the last one.
    failed: Option<Held>,
    retries: u8,
    writing: bool,
    idle: Vec<Sender<()>>,
    /// A process keeps the start time first read for it: its pid may be another process's later.
    starts: HashMap<u32, u64>,
    /// The claimed records this window adopted and its own record does not stand for yet.
    claimed: Vec<Claimed>,
    /// This window's claim folder, once it has one; removed at the close if empty.
    claim_folder: Option<PathBuf>,
    /// Every process its own file has named on disk, also one it names no more.
    named: WindowRecord,
    closed: Arc<AtomicBool>,
    /// What a test holds the disk's answers with: the record's jobs, and the close's.
    #[cfg(feature = "test-support")]
    held: Option<gpui_kit::base::async_util::Receiver<()>>,
    #[cfg(feature = "test-support")]
    held_close: Option<Arc<std::sync::Mutex<std::sync::mpsc::Receiver<()>>>>,
}

impl OwnRecord {
    /// Answered when no write or removal is under way.
    pub(super) fn idle(&mut self, cx: &mut Context<AppWindow>) -> Task<()> {
        if !self.writing {
            return Task::ready(());
        }
        let (waiter, idle) = unbounded::<()>();
        self.idle.push(waiter);
        // Nothing is sent: the answer is the sender's drop.
        cx.background_spawn(async move {
            let _ = idle.recv().await;
        })
    }

    pub(super) fn is_writing(&self) -> bool {
        self.writing
    }

    /// A hand-over has written the file: from now on it says nothing of what this window holds.
    pub(super) fn handed_over(&mut self) {
        self.on_disk = None;
    }

    /// Ready at once; in a test, once the test lets go of the disk.
    pub(super) fn disk_answers(&self) -> impl Future<Output = ()> + use<> {
        #[cfg(feature = "test-support")]
        let held = self.held.clone();
        async move {
            #[cfg(feature = "test-support")]
            if let Some(held) = held {
                let _ = held.recv().await;
            }
        }
    }

    /// The window has claimed the record at `path`, and with `given` a part got its state: the file goes once the own
    /// one names what it names.
    pub(super) fn stands_for(&mut self, path: PathBuf, given: bool) {
        self.claim_folder = path.parent().map(Path::to_path_buf);
        self.claimed.push(Claimed { path, given });
    }

    pub(super) fn claimed_paths(&self) -> Vec<PathBuf> {
        self.claimed.iter().map(|claimed| claimed.path.clone()).collect()
    }

    /// The window has closed and its parts have ended their programs.
    pub(super) fn close(&mut self) {
        self.closed.store(true, Ordering::SeqCst);
        let own = self.on_disk.take().map(|(_, path)| path);
        let (named, claimed, claim_folder) = (self.named.clone(), self.claimed_paths(), self.claim_folder.clone());
        #[cfg(feature = "test-support")]
        let held = self.held_close.clone();
        // On a thread: a state folder that hangs must not keep the process. What is then left, the next launch sweeps.
        let (done, ended) = mpsc::channel::<()>();
        std::thread::spawn(move || {
            #[cfg(feature = "test-support")]
            if let Some(held) = held {
                let _ = held.lock().expect("no test panics with it").recv_timeout(Duration::from_secs(10));
            }
            if let Some(path) = own {
                remove_record(&path);
            }
            remove_claimed(&named, claimed, claim_folder.as_deref());
            drop(done);
        });
        let _ = ended.recv_timeout(CLOSE_LIMIT);
    }
}

impl AppWindow {
    /// A removal that is none of the record's own jobs takes their turn, so that nothing is written under it. The
    /// answer is that of `OwnRecord::idle`.
    pub(super) fn after_removal(&mut self, removal: Task<()>, cx: &mut Context<Self>) -> Task<()> {
        self.own_record.writing = true;
        cx.spawn(async move |this, cx| {
            removal.await;
            let _ = this.update(cx, |this, cx| {
                this.own_record.writing = false;
                this.own_record.idle.clear();
                this.follow_record(cx);
            });
        })
        .detach();
        self.own_record.idle(cx)
    }

    /// Asked at every draw. A folder that is gone keeps its record: the programs run on.
    pub(super) fn keep_record(&mut self, cx: &mut Context<Self>) {
        if self.folder.is_gone() {
            return;
        }
        let wanted = self.folder.path().and_then(|folder| {
            let parts = self.registry.of::<WindowState>().iter();
            let states: Vec<_> =
                parts.filter_map(|part| Some((part.component, (part.state)(&self.parts, cx)?))).collect();
            (!states.is_empty()).then(|| Held { folder: folder.to_path_buf(), states })
        });
        if wanted != self.own_record.wanted {
            self.own_record.wanted = wanted;
            self.own_record.failed = None;
            self.own_record.retries = 0;
        }
        self.follow_record(cx);
    }

    fn follow_record(&mut self, cx: &mut Context<Self>) {
        // An open hand-over has the file to itself: it is what tells the two windows of each other.
        if self.own_record.writing || self.hand_over_is_open() || self.own_record.closed.load(Ordering::SeqCst) {
            return;
        }
        let own = &mut self.own_record;
        let wanted = own.wanted.clone();
        let on_disk = own.on_disk.as_ref().map(|(held, _)| held);
        if wanted.as_ref() == on_disk || wanted.is_some() && wanted == own.failed {
            return;
        }
        let Some(records) = records_folder(self.registry.facts()) else { return };
        own.writing = true;
        let old = own.on_disk.as_ref().map(|(_, path)| path.clone());
        let (starts, closed) = (std::mem::take(&mut own.starts), own.closed.clone());
        let claimed = own.claimed_paths();
        let (mut named, claim_folder) = (own.named.clone(), own.claim_folder.clone());
        let held = wanted.clone();
        let disk = own.disk_answers();
        let job = cx.background_spawn(async move {
            match held {
                Some(held) => {
                    let (written, starts) = write_held(records, held, starts);
                    let mut removed = Vec::new();
                    if let Ok(Some(path)) = &written {
                        let on_disk = record::read(path).ok();
                        if let Some(on_disk) = &on_disk {
                            name_processes(&mut named, on_disk);
                        }
                        // The close cannot know what this write names: it is settled here.
                        if closed.load(Ordering::SeqCst) {
                            remove_record(path);
                            removed = remove_claimed(&named, claimed, claim_folder.as_deref());
                        } else if let Some(on_disk) = on_disk {
                            removed = remove_settled(&on_disk, claimed);
                        }
                    }
                    disk.await;
                    (written, starts, removed, named)
                }
                None => {
                    disk.await;
                    if let Some(path) = old {
                        remove_record(&path);
                    }
                    (Ok(None), starts, Vec::new(), named)
                }
            }
        });
        cx.spawn(async move |this, cx| {
            let (written, starts, removed, named) = job.await;
            let _ = this.update(cx, |this, cx| {
                this.own_record.named = named;
                this.own_record.claimed.retain(|claimed| !removed.contains(&claimed.path));
                this.record_followed(wanted, written, starts, cx);
            });
        })
        .detach();
    }

    fn record_followed(
        &mut self,
        wanted: Option<Held>,
        written: io::Result<Option<PathBuf>>,
        starts: HashMap<u32, u64>,
        cx: &mut Context<Self>,
    ) {
        let own = &mut self.own_record;
        own.writing = false;
        own.starts = starts;
        match written {
            Ok(path) => {
                own.on_disk = wanted.zip(path);
                own.failed = None;
                own.retries = 0;
                // The close may have come between the write's own look and this one.
                if own.closed.load(Ordering::SeqCst) {
                    own.close();
                }
            }
            Err(error) => {
                log::warn!("cannot keep the window's record: {error}");
                own.failed = wanted;
                if own.retries < MOST_RETRIES {
                    own.retries += 1;
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(RETRY_AFTER).await;
                        let _ = this.update(cx, |this, cx| {
                            this.own_record.failed = None;
                            this.follow_record(cx);
                        });
                    })
                    .detach();
                }
            }
        }
        own.idle.clear();
        self.follow_record(cx);
    }
}

#[cfg(feature = "test-support")]
impl AppWindow {
    /// From now on the record's writes and removals do not answer, until the sender is dropped.
    pub fn hold_record_disk(&mut self) -> Sender<()> {
        let (hold, held) = unbounded();
        self.own_record.held = Some(held);
        hold
    }

    /// From now on the close's record work does not go on, until the sender is dropped.
    pub fn hold_record_close(&mut self) -> mpsc::Sender<()> {
        let (hold, held) = mpsc::channel();
        self.own_record.held_close = Some(Arc::new(std::sync::Mutex::new(held)));
        hold
    }
}

/// Blocking (files).
fn write_held(
    records: PathBuf,
    held: Held,
    mut starts: HashMap<u32, u64>,
) -> (io::Result<Option<PathBuf>>, HashMap<u32, u64>) {
    starts.retain(|pid, _| held.states.iter().any(|(_, state)| state.processes.contains(pid)));
    let written = write_record(Some(records), held.folder, held.states, |pid| {
        if !starts.contains_key(&pid)
            && let Ok(start) = record::process_start(pid)
        {
            starts.insert(pid, start);
        }
        Ok(starts.get(&pid).copied())
    }, None);
    (written.map(|record| Some(record.keep())), starts)
}

fn name_processes(named: &mut WindowRecord, on_disk: &WindowRecord) {
    for entry in &on_disk.head {
        if matches!(entry, Entry::Process { .. }) && !named.head.contains(entry) {
            named.head.push(entry.clone());
        }
    }
}

/// Blocking (files, processes). The close's removal: the claimed files whose living processes the window has ever
/// named, then the claim folder, which stays while a file is in it.
fn remove_claimed(named: &WindowRecord, claimed: Vec<PathBuf>, claim_folder: Option<&Path>) -> Vec<PathBuf> {
    let removed = remove_settled(named, claimed);
    if let Some(folder) = claim_folder {
        let _ = std::fs::remove_dir(folder);
    }
    removed
}

/// Blocking (files, processes). Removes each of `claimed`, read from disk, whose living processes `own` names: a host
/// lost since the adoption is named by the claimed file alone. Gives those it removed.
fn remove_settled(own: &WindowRecord, mut claimed: Vec<PathBuf>) -> Vec<PathBuf> {
    claimed.retain(|path| {
        let settled = record::read(path).is_ok_and(|claimed| record::settled(&claimed, own, record::same_process));
        if settled {
            remove_record(path);
        }
        settled
    });
    claimed
}

#[cfg(test)]
mod tests {
    use super::Record;

    // Breaks (bug): a crash by panic takes the record with it, and the programs it names are lost.
    #[test]
    fn a_record_dropped_by_a_panic_stays() {
        let file = std::env::temp_dir().join(format!("simple-ide-record-{}", std::process::id()));
        std::fs::write(&file, "").unwrap();
        let record = Record(file.clone());
        let panicked = std::panic::catch_unwind(move || {
            let _record = record;
            panic!("as a crash");
        });
        assert!(panicked.is_err() && file.exists());
        drop(Record(file.clone()));
        assert!(!file.exists());
    }
}
