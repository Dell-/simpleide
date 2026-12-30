//! The new window's side of a restart: reads the record it was started for and gives each part what it saved.

use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use contract::points::WindowState;
use contract::{ATTACH_GIVE_UP, Adopted, Placement, Process, RestartInput, TAKE_LIMIT, WindowStatePart};
use gpui_kit::base::async_util::{Receiver, unbounded};
use workbench::record::{self, Entry, RecordError, WindowRecord};

use super::own_record::Record;
use super::placement::KindPlacement;
use super::*;
use crate::work_area::within;

/// How long a new window waits, before it says it is up, until its parts can have what the record holds.
const READY_WAIT: Duration = Duration::from_secs(2);
/// The record the restart file names in the windows folder `records`, with its path; a fault is one warning, and the
/// launch is an ordinary one.
pub(crate) fn read_record(records: Option<PathBuf>, name: &str, folder: &OsStr) -> Option<(PathBuf, WindowRecord)> {
    let read = records.ok_or_else(|| RecordError::Io(io::Error::other("there is no state folder"))).and_then(|records| {
        record::read_named(&records, name, Path::new(folder)).map(|record| (records.join(name), record))
    });
    read.inspect_err(|error| log::warn!("cannot read the window record {name}: {error:?}")).ok()
}

/// The record a launch read, until the window's parts have it.
#[derive(Default)]
pub(super) struct Adoption {
    /// Takes the commit; dropped unused when the restart file could not be removed.
    committed: Option<Sender<Commit>>,
    ready: Option<Receiver<()>>,
    pub(super) pending: Option<Pending>,
    /// Kept: dropping a task would cancel the part's `adopt`.
    tasks: Vec<Task<()>>,
}

impl Adoption {
    /// Without a record nothing is taken over, so `input` is let go: the old window keeps what it holds.
    pub(super) fn new(record: Option<(PathBuf, WindowRecord)>, input: Option<File>, parts: &WindowParts) -> Self {
        let Some((path, record)) = record else { return Self::default() };
        if let Some(input) = input {
            parts.get::<RestartInput>().came(input);
        }
        let (committed, commit) = unbounded();
        let (preparing, ready) = unbounded();
        let pending = Pending { path, record, preparing, commit };
        Self { committed: Some(committed), ready: Some(ready), pending: Some(pending), tasks: Vec::new() }
    }

    /// Ends when nothing is left to do before the parts can have their state, or nothing will ask for it; at most
    /// `READY_WAIT`. At once without a record.
    pub(super) fn ready(&mut self, cx: &App) -> Task<()> {
        let Some(ready) = self.ready.take() else { return Task::ready(()) };
        // Nothing is sent: the answer is the sender's drop.
        let ready = cx.background_spawn(async move {
            let _ = ready.recv().await;
        });
        let ended = within(READY_WAIT, ready, cx);
        cx.spawn(async move |_| {
            ended.await;
        })
    }
}

/// The moment the restart file went, and the hold on the window's requests: they wait until every clone of the sender
/// is dropped.
type Commit = (Instant, Sender<()>);

pub(super) struct Pending {
    path: PathBuf,
    record: WindowRecord,
    preparing: Sender<()>,
    commit: Receiver<Commit>,
}

impl Pending {
    /// Waits for the removal of the restart file; none when it failed: the old window was not told that this one is
    /// up, so it keeps what it holds.
    pub(super) async fn committed(self, executor: BackgroundExecutor) -> Option<Committed> {
        let Self { path, mut record, preparing, commit } = self;
        // Off the UI thread, as reading of a process may hang; before the wait, as the take's time counts from the
        // removal.
        let living = executor.spawn(async move {
            let lives = |entry: &Entry| match entry {
                Entry::Process { pid, start, .. } => record::same_process(*pid, *start),
                _ => true,
            };
            record.head.retain(lives);
            record
        });
        let record = living.await;
        drop(preparing);
        let (at, adopting) = commit.recv().await.ok()?;
        Some(Committed { path, record, at, adopting })
    }
}

pub(super) struct Committed {
    path: PathBuf,
    /// Of the processes only those that still live.
    record: WindowRecord,
    at: Instant,
    adopting: Sender<()>,
}

impl Committed {
    /// Gives each started part what it saved, then deletes the record: a record that is gone tells the old window that
    /// this one knows the state.
    pub(super) fn adopt(self, window: &WeakEntity<AppWindow>, cx: &mut App) {
        let asked = window.read_with(cx, |this, _| {
            (this.adoptions(&self, window), this.parts.clone(), this.ports.clone())
        });
        let Ok((adoptions, parts, ports)) = asked else { return };
        // A state that no part takes stays recorded: the old window then keeps what it holds and promises nothing.
        if adoptions.is_empty() {
            return;
        }
        let tasks: Vec<_> = adoptions
            .into_iter()
            .map(|(adopt, adopted, placement)| {
                let task = adopt(adopted, &parts, &ports, placement, cx);
                let adopting = self.adopting.clone();
                cx.spawn(async move |_| {
                    task.await;
                    drop(adopting);
                })
            })
            .collect();
        let _ = window.update(cx, |this, _| this.adoption.tasks.extend(tasks));
        let record = Record(self.path);
        cx.background_executor().spawn(async move { drop(record) }).detach();
    }
}

type Adopt = fn(Adopted, &WindowParts, &Ports, Placement, &mut App) -> Task<()>;

impl AppWindow {
    /// The record's state goes only to the folder it was written for; when another one opens first it is dropped, and
    /// the old window, not told that the state was taken, keeps its shells.
    pub(super) fn pending_for(&mut self, folder: &Path) -> Option<Pending> {
        self.adoption.pending.take().filter(|pending| pending.record.folder.as_deref() == Some(folder))
    }

    /// `removed` is the restart file's removal, which tells the old window that this one is up. With a record that is
    /// the commit: from there until the parts have taken their state, at most `ATTACH_GIVE_UP`, a request to close the
    /// window or to open another folder waits once the record is claimed, since the shells being taken would not be
    /// asked about yet.
    pub(super) fn commit_after(&mut self, removed: Task<Option<Instant>>, cx: &mut Context<Self>) {
        let committed = self.adoption.committed.take();
        cx.spawn(async move |this, cx| {
            let (Some(at), Some(committed)) = (removed.await, committed) else { return };
            let _ = this.update(cx, |this, cx| {
                this.holds.adopting = true;
                let (adopting, adopted) = unbounded::<()>();
                // Nothing is sent: the answer is the senders' drop.
                let all = cx.background_spawn(async move {
                    let _ = adopted.recv().await;
                });
                let ended = within(ATTACH_GIVE_UP, all, cx);
                cx.spawn(async move |this, cx| {
                    ended.await;
                    let _ = this.update(cx, |this, cx| {
                        this.holds.adopting = false;
                        this.go_on_if_free(cx);
                    });
                })
                .detach();
                let _ = committed.try_send((at, adopting));
            });
        })
        .detach();
    }

    fn adoptions(&self, committed: &Committed, window: &WeakEntity<Self>) -> Vec<(Adopt, Adopted, Placement)> {
        let head = &committed.record.head;
        let parts: &[WindowStatePart] = self.registry.of::<WindowState>();
        head.iter()
            .filter_map(|entry| {
                let Entry::State { component, value } = entry else { return None };
                let part = parts.iter().find(|part| part.component == component.as_str())?;
                if !(part.takes)(&self.ports.contributions) {
                    return None;
                }
                let kind = self.kinds.by_key(part.kind)?.id;
                let alive = head.iter().filter_map(|entry| match entry {
                    Entry::Process { component: of, pid, start } if of == component => {
                        Some(Process { pid: *pid, start: *start })
                    }
                    _ => None,
                });
                let adopted = Adopted {
                    text: String::from_utf8_lossy(value).into_owned(),
                    alive: alive.collect(),
                    until: committed.at + TAKE_LIMIT,
                    give_up: committed.at + ATTACH_GIVE_UP,
                };
                let placement = Placement::new(Rc::new(KindPlacement { window: window.clone(), kind, work: None }));
                Some((part.adopt, adopted, placement))
            })
            .collect()
    }
}
