//! A restart of the window: what it would end, the hand-over from the old window to the new one, and what a
//! component keeps across it.

use std::cell::RefCell;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, ExitStatus, Stdio};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::base::async_util::unbounded;
use gpui_kit::{App, SharedString, Task, Window, WindowBounds};

use crate::points::ImpactRow;
use crate::{Contributions, LaunchFacts, Placement, Ports, Saved, Unsaved, WindowParts};

/// How long after the commit a part may take, unasked, what the old window holds.
pub const TAKE_LIMIT: Duration = Duration::from_secs(2);

/// When a part stops waiting for what it was given; the window's close waits no longer than this after the commit.
pub const ATTACH_GIVE_UP: Duration = Duration::from_secs(10);

/// What the program that a restart starts can take over: a component and the version of what it keeps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keeps {
    pub component: String,
    pub version: u32,
}

/// The standard input of the program a restart starts: one part of the old window offers what makes it, and the same
/// part of the new window takes what came. A value of the window (`WindowParts`).
#[derive(Default)]
pub struct RestartInput {
    make: RefCell<Option<MakeFn>>,
    came: RefCell<Option<File>>,
}

type MakeFn = Rc<dyn Fn() -> io::Result<Option<Stdio>>>;

impl RestartInput {
    /// What makes the standard input of the program a restart starts; `None`: there is nothing to give.
    pub fn offer(&self, make: impl Fn() -> io::Result<Option<Stdio>> + 'static) {
        self.make.replace(Some(Rc::new(make)));
    }

    /// The frame's: asked in `begin` of a restart that records something; an error fails it. Without an offer, what
    /// came and was not taken goes on.
    pub fn make(&self) -> io::Result<Option<Stdio>> {
        // Not under the borrow: `make` may offer again.
        let make = self.make.borrow().clone();
        match make {
            Some(make) => make(),
            None => self.came.borrow().as_ref().map(|came| came.try_clone().map(Stdio::from)).transpose(),
        }
    }

    /// The frame's: the standard input of a launch that read a record. It is held until the window ends, or a part
    /// takes it.
    pub fn came(&self, input: File) {
        self.came.replace(Some(input));
    }

    /// What came; given once.
    pub fn take(&self) -> Option<File> {
        self.came.take()
    }
}

/// What a part saves for the new window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptState {
    /// One line without control characters.
    pub text: String,
    /// The processes that hold what `text` names.
    pub processes: Vec<u32>,
}

/// A recorded process: its pid and the start time the record holds for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Process {
    pub pid: u32,
    pub start: u64,
}

/// What a part of the new window is given of what it saved in the old one.
#[derive(Clone, Debug)]
pub struct Adopted {
    pub text: String,
    /// The recorded processes that are, or may be, still the same ones.
    pub alive: Vec<Process>,
    /// The commit plus `TAKE_LIMIT`; of a writer that is gone: the claim plus it. After it nothing is taken unless the
    /// user of the new window asks.
    pub until: Instant,
    /// The commit plus `ATTACH_GIVE_UP`; of a writer that is gone: the claim plus it.
    pub give_up: Instant,
    /// The window that saved the state had ended when this one took it over.
    pub writer_gone: bool,
    /// The window that saved the state; it may end later than `writer_gone` was asked.
    pub writer: Process,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Impact {
    Kept,
    Ends,
    /// They end, for the reason this sentence gives the user.
    EndsBecause(&'static str),
    /// They end, because the rows of the next program hold none for this component. The frame lets it stand only for a
    /// row that it removed itself, so the part need not know why the row is missing.
    EndsWithout(&'static str),
}

/// Why a hand-over is over for a window that goes on.
pub enum Over {
    /// Nothing takes what the part saved any more.
    Ended,
    /// The new window is up and knows the state: it takes when its user asks. The part tells the frame then.
    Waits(TakenLate),
}

/// What a part is asked about: a state it saved for a window that is gone, and one process recorded with it.
#[derive(Clone)]
pub struct LeftState {
    pub text: String,
    pub process: Process,
    /// Of the launch that asks: the part may have heard no ports of the asking window.
    pub launch: Arc<dyn LaunchFacts>,
}

/// What of a gone window still runs, in the words the user reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Left {
    /// How many run; none when that is not known.
    pub count: Option<usize>,
    pub rows: Vec<LeftRow>,
    /// Why this launch cannot bring them back, as the first half of a sentence; none when it can.
    pub stays: Option<SharedString>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeftRow {
    pub label: SharedString,
    /// A program's name, drawn in the mono font.
    pub detail: Option<SharedString>,
    /// The part's own words after it, muted.
    pub note: Option<SharedString>,
}

/// Made by the frame for one hand-over that ended with `Done::Stayed { knows: true }`; it holds no right.
pub struct TakenLate {
    tell: Rc<dyn Fn(&mut App)>,
}

impl TakenLate {
    pub fn new(tell: impl Fn(&mut App) + 'static) -> Self {
        Self { tell: Rc::new(tell) }
    }

    /// The part's state was taken after the hand-over ended.
    pub fn tell(&self, cx: &mut App) {
        (self.tell)(cx);
    }
}

/// Programs that no record names, those of one folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnownedLeft {
    pub process: Process,
    pub folder: Option<PathBuf>,
    pub left: Left,
}

/// Given the launch's facts as `left` is by its `LeftState`.
pub type Unowned = fn(Vec<Process>, Arc<dyn LaunchFacts>, &App) -> Task<Vec<UnownedLeft>>;

pub struct WindowStatePart {
    pub component: &'static str,
    /// The kind whose panels take the tabs `adopt` adds.
    pub kind: &'static str,
    /// What the part keeps of this window for a program that can take `keeps`; none when it keeps nothing.
    pub save: fn(&[Keeps], &WindowParts, &App) -> Option<KeptState>,
    /// Whether this launch can take what the part saved; asked before the record is claimed.
    pub takes: fn(&Contributions) -> bool,
    /// Ends when everything the state names has a tab, was given up or waits for the old window.
    pub adopt: fn(Adopted, &WindowParts, &Ports, Placement, &mut App) -> Task<()>,
    /// Whether the new window has taken everything this part saved.
    pub taken: fn(&WindowParts, &App) -> bool,
    /// The hand-over ended and this window goes on.
    pub over: fn(&WindowParts, Over, &mut App),
    /// What the window holds now, for its record: unlike `save` it may be asked at every draw and changes nothing. It
    /// answers from memory alone: no file, no process, no wait.
    pub state: fn(&WindowParts, &App) -> Option<KeptState>,
    /// What of a gone window's state still runs; none for a part whose programs end with their window.
    pub left: Option<fn(LeftState, &App) -> Task<Left>>,
    /// Which of the part's programs run that none of the given processes is.
    pub unowned: Option<Unowned>,
    /// The pids of the adopted processes that a tab of this window still waits for; asked at a draw, from memory
    /// alone. None for a part whose `adopt` leaves nothing waiting.
    pub waits: Option<fn(&WindowParts, &App) -> Vec<u32>>,
    /// The words for so many of the part's programs, or for a number that is not known: "2 terminals kept running".
    pub kept_running: fn(Option<usize>) -> SharedString,
}

pub struct RestartImpactPart {
    pub kind: &'static str,
    pub impact: fn(&[Keeps], &WindowParts, &App) -> Impact,
}

/// What a restart of the window needs to know and show: the folder the new window opens (none when it is gone), what
/// closing the items would end, one row per item that holds a program, in the frame's order, and the items
/// with unsaved changes, in the same order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RestartFacts {
    pub folder: Option<PathBuf>,
    pub rows: Vec<ImpactRow>,
    pub unsaved: Vec<Unsaved>,
    /// How many items hold a program that the restart keeps; they give no row.
    pub kept: usize,
    /// The sentences of the kinds whose programs end for a reason (`Impact::EndsBecause`).
    pub because: Vec<String>,
    /// The name of the part whose going off ends programs (`Impact::EndsWithout`).
    pub off: Option<String>,
    /// What each kind with a `points::RestartImpact` answered.
    pub impacts: Vec<(&'static str, Impact)>,
    /// Of the `keeps` asked about, the rows of the parts that the next launch runs; none without a folder, as no
    /// record is written then. `WindowRestart::begin` hands over by these and reads the user's choices no more.
    pub keeps: Vec<Keeps>,
}

impl RestartFacts {
    /// Whether a restart by `now` would end or lose more than these facts, the ones the user was shown.
    pub fn got_worse(&self, now: &RestartFacts) -> bool {
        let no_longer_kept = self.impacts.iter().any(|(kind, was)| {
            *was == Impact::Kept && now.impacts.iter().any(|(other, is)| other == kind && *is != Impact::Kept)
        });
        // A question without rows has named no program; one with rows covers later ones, or a changing name would
        // keep it asking.
        let first_row = self.rows.is_empty() && !now.rows.is_empty();
        no_longer_kept
            || first_row
            || now.unsaved.iter().any(|file| self.unsaved.iter().all(|seen| seen.path != file.path))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Done {
    /// The old window is closed.
    Closed,
    /// The old window goes on. `knows`: the new window has what the parts saved.
    Stayed { knows: bool },
}

/// What `WindowRestart::run` gives the closure that starts the new program.
pub struct NewWindow {
    pub record: Option<String>,
    pub folder: Option<PathBuf>,
    pub input: Option<Stdio>,
    pub size: Option<(f32, f32)>,
    pub maximized: bool,
}

/// How `WindowRestart::run` ended; `E` is what the closure that starts the program fails with.
#[derive(Debug, PartialEq, Eq)]
pub enum Restarted<E> {
    Closed,
    /// The old window goes on; `knows` as in `Done::Stayed`.
    Stayed { knows: bool },
    /// The old window goes on: the new program has ended.
    Ended(ExitStatus),
    /// No program was started, for this reason.
    NotBegun(String),
    Failed(E),
}

/// How the restart ended for a program that was started, which would stay a zombie unless waited for.
fn reap<E>(mut child: Child, done: Done) -> Restarted<E> {
    if done != Done::Closed
        && let Ok(Some(status)) = child.try_wait()
    {
        return Restarted::Ended(status);
    }
    // It may end while this process still runs.
    std::thread::spawn(move || drop(child.wait()));
    match done {
        Done::Closed => Restarted::Closed,
        Done::Stayed { knows } => Restarted::Stayed { knows },
    }
}

/// One hand-over from this window to a new one, from `WindowRestart::begin` to `done` or `failed`. Dropping it
/// is a failure.
pub struct Handing {
    record: Option<String>,
    folder: Option<PathBuf>,
    input: Option<Stdio>,
    done: DoneFn,
    failed: Box<dyn FnOnce(&mut App)>,
}

impl Handing {
    /// The frame's: the record's file name and folder, and what `done` and `failed` run.
    pub fn new(
        record: Option<String>,
        folder: Option<PathBuf>,
        done: impl FnOnce(&mut App) -> Task<Done> + 'static,
        failed: impl FnOnce(&mut App) + 'static,
    ) -> Self {
        Self { record, folder, input: None, done: Box::new(done), failed: Box::new(failed) }
    }

    /// The record's file name; none when no part saved anything.
    pub fn record(&self) -> Option<&str> {
        self.record.as_deref()
    }

    /// The folder recorded: the launch takes it from here.
    pub fn folder(&self) -> Option<&Path> {
        self.folder.as_deref()
    }

    /// The frame's: the standard input made for the new window's program.
    pub fn with_input(self, input: Option<Stdio>) -> Self {
        Self { input, ..self }
    }

    /// The standard input the new window's program is started with, given once.
    pub fn take_input(&mut self) -> Option<Stdio> {
        self.input.take()
    }

    /// The new window is up (after the commit).
    pub fn done(self, cx: &mut App) -> Task<Done> {
        (self.done)(cx)
    }

    /// The restart failed: this window goes on.
    pub fn failed(self, cx: &mut App) {
        (self.failed)(cx);
    }
}

type DoneFn = Box<dyn FnOnce(&mut App) -> Task<Done>>;
type FactsFn = Rc<dyn Fn(&[Keeps], &mut App) -> Task<RestartFacts>>;
type FolderFn = Rc<dyn Fn(&App) -> Option<PathBuf>>;
type SaveAllFn = Rc<dyn Fn(&mut App) -> Task<Saved>>;
type BeginFn = Rc<dyn Fn(&RestartFacts, &mut App) -> Task<Result<Handing, String>>>;

/// The port "restart this window": the frame makes one per window and hands it to the
/// title-bar element it asks a point for. What starts the new window's program is the caller's (`run`).
#[derive(Clone)]
pub struct WindowRestart {
    facts: FactsFn,
    folder: FolderFn,
    save_all: SaveAllFn,
    begin: BeginFn,
    close_window: Rc<dyn Fn(&mut App)>,
}

impl WindowRestart {
    pub fn new(
        facts: impl Fn(&[Keeps], &mut App) -> Task<RestartFacts> + 'static,
        folder: impl Fn(&App) -> Option<PathBuf> + 'static,
        save_all: impl Fn(&mut App) -> Task<Saved> + 'static,
        begin: impl Fn(&RestartFacts, &mut App) -> Task<Result<Handing, String>> + 'static,
        close_window: impl Fn(&mut App) + 'static,
    ) -> Self {
        Self {
            facts: Rc::new(facts),
            folder: Rc::new(folder),
            save_all: Rc::new(save_all),
            begin: Rc::new(begin),
            close_window: Rc::new(close_window),
        }
    }

    /// What a restart would end and where the new window opens, asked off the UI thread: the answer arrives later.
    pub fn facts(&self, keeps: &[Keeps], cx: &mut App) -> Task<RestartFacts> {
        (self.facts)(keeps, cx)
    }

    /// The folder the new window opens, read now and without I/O.
    pub fn folder(&self, cx: &App) -> Option<PathBuf> {
        (self.folder)(cx)
    }

    /// Saves every item with unsaved changes; `Refused` when one refused.
    pub fn save_all(&self, cx: &mut App) -> Task<Saved> {
        (self.save_all)(cx)
    }

    /// Starts a hand-over by the `facts` last asked, before the new window is launched; `Err` gives the reason why
    /// none can start.
    pub fn begin(&self, facts: &RestartFacts, cx: &mut App) -> Task<Result<Handing, String>> {
        (self.begin)(facts, cx)
    }

    /// The whole restart by the `facts` last asked: `begin`, then `start` on a thread of its own, then `done` or
    /// `failed` on the hand-over. The started program is reaped here.
    /// Detach the task: a dropped run counts as failed, and the started program is not waited for.
    pub fn run<E: Send + 'static>(
        &self,
        facts: &RestartFacts,
        start: impl FnOnce(NewWindow) -> Result<Child, E> + Send + 'static,
        window: &Window,
        cx: &mut App,
    ) -> Task<Restarted<E>> {
        let (bounds, maximized) = match window.window_bounds() {
            WindowBounds::Maximized(bounds) => (bounds, true),
            WindowBounds::Windowed(bounds) | WindowBounds::Fullscreen(bounds) => (bounds, false),
        };
        let size = Some((f32::from(bounds.size.width), f32::from(bounds.size.height)));
        let begun = self.begin(facts, cx);
        cx.spawn(async move |cx| {
            let mut handing = match begun.await {
                Ok(handing) => handing,
                Err(reason) => return Restarted::NotBegun(reason),
            };
            let new_window = NewWindow {
                record: handing.record().map(str::to_owned),
                folder: handing.folder().map(Path::to_path_buf),
                input: handing.take_input(),
                size,
                maximized,
            };
            let (done, answer) = unbounded();
            std::thread::spawn(move || {
                let _ = done.try_send(start(new_window));
            });
            let Ok(started) = answer.recv().await else {
                cx.update(|cx| handing.failed(cx));
                return Restarted::NotBegun("the start of the new program was lost".to_string());
            };
            match started {
                Ok(child) => {
                    let done = cx.update(|cx| handing.done(cx)).await;
                    reap(child, done)
                }
                Err(error) => {
                    cx.update(|cx| handing.failed(cx));
                    Restarted::Failed(error)
                }
            }
        })
    }

    /// Asks this window's own close, with its questions.
    pub fn close_window(&self, cx: &mut App) {
        (self.close_window)(cx);
    }
}
