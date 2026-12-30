//! The old window's side of a restart: its restart port, and the hand-over that records what the parts keep and waits
//! until the new window has taken it.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::Duration;

use contract::points::{RestartImpact, WindowState};
use contract::{
    Done, Handing, Impact, Keeps, KeptState, Over, RestartFacts, RestartInput, Saved, TakenLate, WindowRestart, WindowStatePart,
};
use workbench::record::{self, WindowRecord};

use super::close_guard::Leave;
use super::own_record::{Record, records_folder, write_record};
use super::*;
use crate::saved_choices::SavedChoices;
use crate::work_area::{SAVING_LIMIT, within};

/// How long the old window waits for the new one to take what the parts saved.
const TAKE_WAIT: Duration = Duration::from_secs(5);
const TAKE_LOOK: Duration = Duration::from_millis(50);
/// How often a late take's close looks whether the question or the save it waits behind has ended.
const ASK_AGAIN: Duration = Duration::from_millis(100);

/// What the frame knows about its own start: the incoming end of the restart handshake and the title's version. A
/// part's own configuration is not here.
pub struct WindowSetup {
    /// This window's own version, shown after the app's name in the title.
    pub own_version: String,
    /// The file `Restart` gave this process (`--restart-file`): removed after the first frame.
    pub restart_file: Option<PathBuf>,
    /// The record the restart file names, with its path: what the old window's parts saved.
    pub record: Option<(PathBuf, WindowRecord)>,
    /// The standard input the program was started with, taken from it at its start; only when a record was named.
    pub input: Option<File>,
    /// The copy of the program that this window's own restart starts.
    pub copy: update::RunningCopy,
    /// How long that restart waits for the new window.
    pub step_limit: Duration,
}

/// What the window remembers of its hand-overs, for a take that comes after one of them ended.
#[derive(Default)]
pub(super) struct HandOvers {
    begun: u64,
    /// The last one whose late take asked the close.
    asked: u64,
    /// A new window may show these files, so the window's close asks about every unsaved one, kept or not.
    pub(super) every_unsaved: bool,
}

/// The holds on the window's close, and the request that waits for the end of the last one: a restart may begin while
/// the window's own parts still take what the window before it kept.
#[derive(Default)]
pub(super) struct Holds {
    hand_overs: usize,
    /// From the commit, and again from the claim of a gone writer's record, until the parts have taken their state.
    /// It holds nothing while the record is unclaimed: an open question about the folder's settings must not keep the
    /// window.
    pub(super) adopting: usize,
    kept: Option<Leave>,
}

/// Held while the window's shells change hands: from its making until its drop, a request to close the window or to
/// open another folder is kept instead of asked.
pub(super) struct InFlight {
    app: AsyncApp,
    window: WeakEntity<AppWindow>,
    /// The record of a dropped hand-over: the hand-over is open until it is removed.
    record: Option<Record>,
}

impl Drop for InFlight {
    fn drop(&mut self) {
        // Later: the drop may come while the app is being updated.
        let (app, window, record) = (self.app.clone(), self.window.clone(), self.record.take());
        self.app
            .foreground_executor()
            .spawn(async move {
                if let Some(record) = record {
                    let disk = app.update(|cx| window.read_with(cx, |this, _| this.own_record.disk_answers()));
                    let removal = app.background_executor().spawn(async move {
                        if let Ok(disk) = disk {
                            disk.await;
                        }
                        drop(record);
                    });
                    let removed = app.update(|cx| {
                        let turn = window.update(cx, |this, cx| this.after_removal(removal, cx));
                        turn.ok().map(|turn| within(SAVING_LIMIT, turn, cx))
                    });
                    if let Some(removed) = removed {
                        removed.await;
                    }
                }
                app.update(|cx| window.update(cx, AppWindow::end_hold))
            })
            .detach();
    }
}

/// The parts that were asked to save, and the record of what they answered. They own everything until the new window
/// has taken it: a hand-over that is dropped before that removes the record and tells them it is over.
struct Asked {
    app: AsyncApp,
    window: Rc<WindowParts>,
    over: Vec<fn(&WindowParts, Over, &mut App)>,
    record: Option<Record>,
    /// A field, so that the kept request goes on after the parts were told that the hand-over is over.
    in_flight: InFlight,
    number: u64,
}

impl Asked {
    /// The new window has everything, or there is nothing it could take.
    fn release(mut self) {
        self.over.clear();
    }

    fn end(&mut self, cx: &mut App) {
        for over in self.over.drain(..) {
            over(&self.window, Over::Ended, cx);
        }
    }

    /// The window stays and the new one has the state: a part that takes it late tells the window, which then asks
    /// its close once every part of `taken` says so.
    fn wait_for_late_take(&mut self, taken: Vec<fn(&WindowParts, &App) -> bool>, cx: &mut App) {
        let (window, number) = (self.in_flight.window.clone(), self.number);
        let taken = Rc::new(taken);
        for over in self.over.drain(..) {
            let (window, taken) = (window.clone(), taken.clone());
            let late = TakenLate::new(move |cx| {
                let (window, taken) = (window.clone(), taken.clone());
                // Later: the part may tell while the window is being updated.
                cx.defer(move |cx| {
                    let _ = window.update(cx, |this, cx| this.taken_late(number, &taken, cx));
                });
            });
            over(&self.window, Over::Waits(late), cx);
        }
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        self.in_flight.record = self.record.take();
        if self.over.is_empty() {
            return;
        }
        // Later: the drop may come while the app is being updated.
        let (app, window, over) = (self.app.clone(), self.window.clone(), std::mem::take(&mut self.over));
        self.app
            .foreground_executor()
            .spawn(async move { app.update(|cx| over.iter().for_each(|over| over(&window, Over::Ended, cx))) })
            .detach();
    }
}

/// What the parts saved for this window, and what is needed to record it.
struct Saving {
    asked: Asked,
    states: Vec<(&'static str, KeptState)>,
    /// A kind that still holds a program it was to keep has a part that saved nothing.
    unsaved_kind: bool,
    /// A kind whose end a restart is asked about held a program at the save.
    held: bool,
    taken: Vec<fn(&WindowParts, &App) -> bool>,
    folder: Option<PathBuf>,
    records: Option<PathBuf>,
}

impl AppWindow {
    /// The one constructor of the window's restart port; the title-bar elements and the test query use it.
    pub(super) fn restart_port_of(this: WeakEntity<Self>, handle: AnyWindowHandle) -> WindowRestart {
        let (facts, folder, save) = (this.clone(), this.clone(), this.clone());
        let (begin, close) = (this.clone(), this);
        WindowRestart::new(
            move |keeps, cx| {
                let asked = facts.update(cx, |this, cx| this.restart_facts(keeps, cx));
                asked.unwrap_or_else(|_| Task::ready(RestartFacts::default()))
            },
            move |cx| folder.read_with(cx, |this, _| this.usable_folder()).ok().flatten(),
            move |cx| save.update(cx, |this, cx| this.save_all(cx)).unwrap_or_else(|_| Task::ready(Saved::Done)),
            move |facts, cx| {
                // Closing is as always: the window's close ends what the parts hold.
                let close = move |cx: &mut App| {
                    let _ = handle.update(cx, |_, window, _| window.remove_window());
                };
                let begun = begin.update(cx, |this, cx| this.begin_hand_over(facts, close, cx));
                begun.unwrap_or_else(|_| Task::ready(Err("the window is closed".to_string())))
            },
            move |cx| {
                let _ = close.update(cx, |this, cx| this.ask_close_for_every_file(cx));
            },
        )
    }

    /// Starts a hand-over: the kept layout is written, the parts save, and what they saved goes into a record.
    /// `close` closes this window.
    pub(super) fn begin_hand_over(
        &mut self,
        facts: &RestartFacts,
        close: impl FnOnce(&mut App) + 'static,
        cx: &mut Context<Self>,
    ) -> Task<Result<Handing, String>> {
        let (keeps, impacts) = (facts.keeps.clone(), facts.impacts.clone());
        let (no_rows, none_kept) = (facts.rows.is_empty(), facts.kept == 0);
        let in_flight = self.take_off(cx);
        let kept = self.keep_layout_now(cx);
        // A write of the record under way would meet the hand-over's own.
        let recorded = self.own_record.idle(cx);
        let kept = cx.background_spawn(async move {
            kept.await;
            recorded.await;
        });
        // The write goes to the project's disk, and one that hangs must not hold the window's close for good.
        let kept = within(SAVING_LIMIT, kept, cx);
        cx.spawn(async move |this, cx| {
            // Looked at in the task: an ended hand-over gives its hold back on a later turn. Two new programs would
            // share one restart file and one record.
            if this.read_with(cx, |this, _| this.holds.hand_overs > 1).unwrap_or(false) {
                return Err("a restart is already under way".to_string());
            }
            kept.await;
            // A write or a removal that answers after the hand-over's own write would leave this window with no record,
            // or take the hand-over's away.
            if this.read_with(cx, |this, _| this.own_record.is_writing()).unwrap_or(false) {
                return Err("the window's record cannot be written".to_string());
            }
            let saving = this.update(cx, |this, cx| this.ask_to_save(&keeps, &impacts, in_flight, cx));
            let Ok(Saving { mut asked, states, unsaved_kind, held, taken, folder, records }) = saving else {
                return Err("the window is closed".to_string());
            };
            // Kept programs that ended before the save say nothing of one begun since.
            let saw_no_program = no_rows && (none_kept || !held);
            // The window would close and end, unasked, the programs it said it keeps.
            if unsaved_kind {
                cx.update(|cx| asked.end(cx));
                return Err("the running programs cannot be handed over".to_string());
            }
            let folder = match folder {
                Some(folder) if !states.is_empty() => folder,
                None if !states.is_empty() => {
                    cx.update(|cx| asked.end(cx));
                    return Err("the project folder is gone".to_string());
                }
                folder => {
                    let done = move |cx: &mut App| {
                        let written = SavedChoices::written(cx);
                        cx.spawn(async move |cx| {
                            written.await;
                            // Nothing is handed over here, so a program begun since the look would end unasked.
                            let window = asked.in_flight.window.clone();
                            let began = window.read_with(cx, |this, cx| this.holds_an_impact_program(cx));
                            if saw_no_program && began.unwrap_or(false) {
                                cx.update(|cx| asked.end(cx));
                                return Done::Stayed { knows: false };
                            }
                            asked.release();
                            cx.update(close);
                            Done::Closed
                        })
                    };
                    return Ok(Handing::new(None, folder, done, |_| {}));
                }
            };
            let written = {
                let folder = folder.clone();
                let start_of = |pid| record::process_start(pid).map(Some);
                let number = Some(asked.number);
                cx.background_spawn(async move { write_record(records, folder, states, start_of, number) }).await
            };
            let record = match written {
                Ok(record) => record,
                Err(error) => {
                    cx.update(|cx| asked.end(cx));
                    return Err(error.to_string());
                }
            };
            let name = record.0.file_name().map(|name| name.to_string_lossy().into_owned());
            asked.record = Some(record);
            let _ = this.update(cx, |this, _| this.own_record.handed_over());
            // No restart is better than one whose new program goes without what a part must give it.
            let input = match asked.window.get::<RestartInput>().make() {
                Ok(input) => input,
                Err(error) => {
                    cx.update(|cx| asked.end(cx));
                    return Err(error.to_string());
                }
            };
            // Both ways out share the one hold: the one not taken is dropped, a `Handing` dropped whole drops it.
            let asked = Rc::new(Cell::new(Some(asked)));
            let failed = asked.clone();
            let done = move |cx: &mut App| match asked.take() {
                Some(asked) => wait_until_taken(asked, taken, close, cx),
                None => Task::ready(Done::Stayed { knows: false }),
            };
            Ok(Handing::new(name, Some(folder), done, move |_| drop(failed)).with_input(input))
        })
    }

    fn take_off(&mut self, cx: &mut Context<Self>) -> InFlight {
        self.holds.hand_overs += 1;
        InFlight { app: cx.to_async(), window: cx.weak_entity(), record: None }
    }

    /// Whether `leave` has to wait for the hand-over; the newest one is kept. Closing tabs never waits.
    pub(super) fn keep_for_later(&mut self, leave: &Leave) -> bool {
        let waits = self.holds_the_window() && !matches!(leave, Leave::Tabs(_));
        if waits {
            self.holds.kept = Some(leave.clone());
        }
        waits
    }

    fn holds_the_window(&self) -> bool {
        self.holds.hand_overs > 0 || self.holds.adopting > 0 && self.adoption.pending.is_none()
    }

    pub(super) fn hand_over_is_open(&self) -> bool {
        self.holds.hand_overs > 0
    }

    fn end_hold(&mut self, cx: &mut Context<Self>) {
        self.holds.hand_overs -= 1;
        self.keep_record(cx);
        self.go_on_if_free(cx);
    }

    pub(super) fn go_on_if_free(&mut self, cx: &mut Context<Self>) {
        if self.holds_the_window() {
            return;
        }
        if let Some(leave) = self.holds.kept.take() {
            self.leave_after_question(leave, cx);
        }
    }

    fn taken_late(&mut self, number: u64, taken: &[fn(&WindowParts, &App) -> bool], cx: &mut Context<Self>) {
        let over_or_asked = number != self.hand_overs.begun || number == self.hand_overs.asked;
        if over_or_asked || !taken.iter().all(|taken| taken(&self.parts, cx)) {
            return;
        }
        self.hand_overs.asked = number;
        let folder = self.folder.path().map(Path::to_path_buf);
        // `request_close` ignores a request while a question is open or a tab is being saved.
        cx.spawn(async move |this, cx| {
            loop {
                let waits = this.update(cx, |this, cx| {
                    if number != this.hand_overs.begun || this.folder.path() != folder.as_deref() {
                        return false;
                    }
                    let busy = this.is_asking(cx);
                    if !busy {
                        this.ask_close_for_every_file(cx);
                    }
                    busy
                });
                if !matches!(waits, Ok(true)) {
                    return;
                }
                cx.background_executor().timer(ASK_AGAIN).await;
            }
        })
        .detach();
    }

    fn holds_a_program(&self, key: &str, cx: &App) -> bool {
        let work = self.work.read(cx);
        self.kinds.all().iter().any(|kind| kind.key == key && !work.programs_of(kind.id, cx).is_empty())
    }

    fn holds_an_impact_program(&self, cx: &App) -> bool {
        self.registry.of::<RestartImpact>().iter().any(|part| self.holds_a_program(part.kind, cx))
    }

    fn ask_to_save(
        &mut self,
        keeps: &[Keeps],
        impacts: &[(&'static str, Impact)],
        in_flight: InFlight,
        cx: &mut Context<Self>,
    ) -> Saving {
        let parts: &[WindowStatePart] = self.registry.of::<WindowState>();
        let states = parts
            .iter()
            .filter_map(|part| (part.save)(keeps, &self.parts, cx).map(|state| (part, state)))
            .collect::<Vec<_>>();
        let unsaved_kind = parts.iter().any(|part| {
            let saved = states.iter().any(|(saver, _)| saver.component == part.component);
            !saved && impacts.contains(&(part.kind, Impact::Kept)) && self.holds_a_program(part.kind, cx)
        });
        let taken = states.iter().map(|(part, _)| part.taken).collect();
        let over = parts.iter().map(|part| part.over).collect();
        self.hand_overs.begun += 1;
        let number = self.hand_overs.begun;
        let asked = Asked { app: cx.to_async(), window: self.parts.clone(), over, record: None, in_flight, number };
        Saving {
            asked,
            states: states.into_iter().map(|(part, state)| (part.component, state)).collect(),
            unsaved_kind,
            held: self.holds_an_impact_program(cx),
            taken,
            folder: self.usable_folder(),
            records: records_folder(self.registry.facts()),
        }
    }
}

/// Closes the window once every part that saved says its state was taken; after `TAKE_WAIT` the window goes on.
fn wait_until_taken(
    mut asked: Asked,
    taken: Vec<fn(&WindowParts, &App) -> bool>,
    close: impl FnOnce(&mut App) + 'static,
    cx: &mut App,
) -> Task<Done> {
    let until = cx.background_executor().now() + TAKE_WAIT;
    cx.spawn(async move |cx| {
        let all_taken = loop {
            if cx.update(|cx| taken.iter().all(|taken| taken(&asked.window, cx))) {
                break true;
            }
            if cx.background_executor().now() >= until {
                break false;
            }
            cx.background_executor().timer(TAKE_LOOK).await;
        };
        let record = asked.record.take();
        let knows = cx.background_spawn(async move { record.is_some_and(Record::remove) }).await;
        if all_taken {
            // A switch clicked after the look would be lost with the process.
            cx.update(SavedChoices::written).await;
            asked.release();
            cx.update(close);
            Done::Closed
        } else {
            cx.update(|cx| {
                let _ = asked.in_flight.window.update(cx, |this, _| this.hand_overs.every_unsaved = true);
                if knows {
                    asked.wait_for_late_take(taken, cx);
                } else {
                    asked.end(cx);
                }
            });
            Done::Stayed { knows }
        }
    })
}
