//! What the window makes of its ports: the restart port, the notice port, the clock and the
//! file router, each posting into this window only.

use std::cell::Cell;
use std::ops::Range;
use std::path::Path;
use std::rc::{Rc, Weak};

use contract::points::{BusyProbe, ImpactRow};
use contract::points::{FileOpener, RestartImpact, RevealFile, TerminalService};
use contract::{
    Clock, DispatchPermit, FileRequest, Impact, Keeps, NoticeAction, NoticeKey, OpenSettings, OpenedTerminal, Placement,
    PostNotice, RestartFacts, Routed, Saved, SideChosen, SideFiles, SideFilesHost, TerminalError, TerminalFacts,
    TerminalOpening, TerminalReader, TerminalRoutes, TerminalTarget, TerminalsHost, Tone, WindowParts,
};
use gpui_kit::*;
use workbench::{Answer, Question, path_in};

use super::placement::KindPlacement;
use super::{AppWindow, SideSettled, frame_notice};
use crate::choices;
use crate::notices_view::{NoticeMarks, toasts};
use crate::question_view::{Answerer, question_toast};
use crate::recent::{ProjectsSetup, contract_civil};
use crate::registry::{Launch, Registry};
use crate::route::route;
use crate::saved_choices::SavedChoices;
use crate::settings;

/// Each call is deferred: a part may make it while the window's own update runs.
struct WindowSideFiles(WeakEntity<AppWindow>);

impl WindowSideFiles {
    fn later(&self, cx: &mut App, act: impl FnOnce(&mut AppWindow, &mut Context<AppWindow>) + 'static) {
        let this = self.0.clone();
        cx.defer(move |cx| _ = this.update(cx, act));
    }
}

impl SideFilesHost for WindowSideFiles {
    fn keeps(&self, concern: &'static str, chosen: SideChosen, cx: &mut App) {
        self.later(cx, move |this, cx| this.hold_side_file(concern, chosen, cx));
    }

    fn arrived(&self, cx: &mut App) {
        self.later(cx, AppWindow::settings_arrived);
    }

    fn restored(&self, concern: &'static str, cx: &mut App) {
        self.later(cx, move |this, cx| this.tell_restored(concern, cx));
    }

    fn settled(&self, cx: &mut App) {
        self.later(cx, |_, cx| cx.emit(SideSettled));
    }
}

impl AppWindow {
    pub(super) fn side_files_port(this: WeakEntity<Self>) -> SideFiles {
        SideFiles::new(Rc::new(WindowSideFiles(this)))
    }

    /// Deferred: a part calls it while the window's own update runs.
    pub(super) fn settings_port(this: WeakEntity<Self>, handle: AnyWindowHandle) -> OpenSettings {
        OpenSettings::new(move |page, level, cx| {
            let this = this.clone();
            cx.defer(move |cx| {
                _ = handle.update(cx, |_, window, cx| {
                    if let Ok(over) = this.update(cx, |this, cx| this.under_settings(cx)) {
                        settings::open_at(over, page, level, window, cx);
                    }
                });
            });
        })
    }

    /// What a restart asks of the window, for a program that can take `keeps`. The user's choices are read here, as
    /// the launch of that program reads them, and nowhere later in the restart.
    pub(super) fn restart_facts(&self, keeps: &[Keeps], cx: &mut Context<Self>) -> Task<RestartFacts> {
        let launch = cx.global::<Launch>().clone();
        let (facts, keeps) = (launch.facts(), keeps.to_vec());
        let written = SavedChoices::written(cx);
        cx.spawn(async move |this, cx| {
            written.await;
            let (saved, _) = cx.background_spawn(async move { choices::for_launch(facts.as_ref()) }).await;
            let (keeps, gone) = launch.kept_by_next(keeps, &saved);
            match this.update(cx, |this, cx| this.facts_for(keeps, gone, cx)) {
                Ok(facts) => facts.await,
                Err(_) => RestartFacts::default(),
            }
        })
    }

    /// The folder the new window opens, what closing the items would end for a program that can take `keeps`, and
    /// the items whose unsaved changes the new window would not have.
    fn facts_for(&self, mut keeps: Vec<Keeps>, mut gone: Vec<Keeps>, cx: &mut App) -> Task<RestartFacts> {
        let folder = self.usable_folder();
        if folder.is_none() {
            keeps.clear();
            gone.clear();
        }
        let launch = cx.global::<Launch>().clone();
        let (check, keep, kept, because, off, impacts) = self.work.update(cx, |work, cx| {
            let mut items = work.closing_items();
            let keep = work.keep(&items, cx);
            let (mut kept, mut because, mut off, mut impacts) = (0, Vec::new(), None, Vec::new());
            for kind in self.kinds.all() {
                let Some(part) = self.registry.of::<RestartImpact>().iter().find(|part| part.kind == kind.key) else {
                    continue;
                };
                // Without a folder no record is written, so nothing is handed over.
                let impact = match (part.impact)(&keeps, &self.parts, cx) {
                    Impact::Kept if folder.is_none() => Impact::Ends,
                    // Only a row removed here is known to be missing because its part goes off.
                    Impact::EndsWithout(id) if gone.iter().all(|row| row.component != id) => Impact::Ends,
                    impact => impact,
                };
                let programs = work.programs_of(kind.id, cx);
                match impact {
                    Impact::Kept => {
                        kept += programs.len();
                        items.retain(|item| !programs.contains(item));
                    }
                    Impact::EndsBecause(sentence) if !programs.is_empty() => because.push(sentence.to_string()),
                    Impact::EndsWithout(id) if !programs.is_empty() => off = Some(launch.name_of(id).to_string()),
                    Impact::Ends | Impact::EndsBecause(_) | Impact::EndsWithout(_) => {}
                }
                impacts.push((kind.key, impact));
            }
            (work.check_closing(items, cx), keep, kept, because, off, impacts)
        });
        let work = self.work.clone();
        cx.spawn(async move |cx| {
            keep.await;
            let unsaved = work.read_with(cx, |work, cx| {
                work.unsaved_among(&work.not_kept(work.closing_items(), cx), cx)
            });
            let rows = check.await.into_iter().map(|row| ImpactRow { label: row.label, running: row.running }).collect();
            RestartFacts { folder, rows, unsaved, kept, because, off, impacts, keeps }
        })
    }

    /// Saves every item `restart_facts` names, hidden panels too.
    pub(super) fn save_all(&mut self, cx: &mut App) -> Task<Saved> {
        self.work.update(cx, |work, cx| {
            let items = work.not_kept(work.closing_items(), cx);
            work.save(items, cx)
        })
    }

    /// The window's notice port: posts into this window only.
    pub(super) fn notice_port_of(this: WeakEntity<Self>) -> PostNotice {
        let poster = this.clone();
        let next = Rc::new(Cell::new(0_u64));
        PostNotice::new(
            move |notice, cx| {
                // Deferred: a maker may post while the window's own update runs (a re-entrant update would panic).
                let key = NoticeKey(next.replace(next.get() + 1));
                let poster = poster.clone();
                cx.defer(move |cx| {
                    let _ = poster.update(cx, |this, cx| this.post_notice(key, notice, cx));
                });
                key
            },
            move |key, cx| {
                cx.defer({
                    let this = this.clone();
                    move |cx| {
                        let _ = this.update(cx, |this, cx| {
                            let ids: Vec<u64> = this.marks.iter().filter(|mark| mark.key == key).map(|mark| mark.id).collect();
                            for id in ids {
                                this.notices.dismiss(id);
                            }
                            this.forget_unshown_marks();
                            cx.notify();
                        });
                    }
                });
            },
        )
    }

    /// Shows the part's question; `answer` hears its buttons and takes it down with `left_answered`.
    #[cfg_attr(not(feature = "test-support"), expect(dead_code, reason = "the question after a crash is being built"))]
    pub fn ask_about_left(&mut self, question: Question, answer: Answerer, cx: &mut Context<Self>) {
        self.answerers.insert(question.part.clone(), answer);
        self.notices.ask(question);
        cx.notify();
    }

    #[cfg_attr(not(feature = "test-support"), expect(dead_code, reason = "the question after a crash is being built"))]
    pub fn left_failed(&mut self, part: &str, answer: Answer, reason: &str, cx: &mut Context<Self>) {
        self.notices.fail(part, answer, reason);
        cx.notify();
    }

    #[cfg_attr(not(feature = "test-support"), expect(dead_code, reason = "the question after a crash is being built"))]
    pub fn left_answered(&mut self, part: &str, cx: &mut Context<Self>) {
        self.answerers.remove(part);
        self.notices.answered(part);
        cx.notify();
    }

    pub(super) fn toast_stack(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.notices.shown().is_empty() && self.notices.questions().is_empty() {
            return None;
        }
        let this = cx.weak_entity();
        let dismiss = Rc::new(move |id, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.dismiss_notice(id, cx));
        });
        let questions = self.notices.questions().iter();
        let questions = questions.filter_map(|q| Some(question_toast(q, self.answerers.get(&q.part)?, window)));
        let has_strip = self.folder.path().is_some();
        let stack = toasts(self.notices.shown(), &self.marks, dismiss, has_strip, questions.collect(), window);
        // A carried tab is a deferred draw: only another one, made later, lies over it.
        if self.work.read(cx).carries_tab(cx.background_executor().now()) {
            return Some(deferred(stack).into_any_element());
        }
        Some(stack.into_any_element())
    }

    /// Shows a part's notice; its tone and buttons are kept beside the model, which has neither.
    fn post_notice(&mut self, key: NoticeKey, mut notice: contract::Notice, cx: &mut Context<Self>) {
        let (folder, home) = (self.folder.path(), self.home.as_deref());
        shorten(&mut notice.title, &mut notice.path, folder, home);
        shorten(&mut notice.detail, &mut notice.detail_path, folder, home);
        let (tone, actions) = (notice.tone, notice.actions.clone());
        let id = self.notices.push(frame_notice(notice));
        self.marks.push(NoticeMarks { key, id, tone, actions });
        self.forget_unshown_marks();
        cx.notify();
    }

    pub(super) fn warn(&mut self, notice: workbench::Notice) {
        self.warn_with(notice, Vec::new());
    }

    pub(super) fn warn_with(&mut self, notice: workbench::Notice, actions: Vec<NoticeAction>) {
        self.post_own(notice, Tone::Warning, actions);
    }

    pub(super) fn post_own(&mut self, notice: workbench::Notice, tone: Tone, actions: Vec<NoticeAction>) {
        let id = self.notices.push(notice);
        // The ports count their keys up from 0: no part can take this one down.
        self.marks.push(NoticeMarks { key: NoticeKey(u64::MAX), id, tone, actions });
    }

    fn forget_unshown_marks(&mut self) {
        let shown = self.notices.shown();
        self.marks.retain(|mark| shown.iter().any(|n| n.id == mark.id));
    }

    /// The window's clock: the one the window's time words use.
    pub(super) fn clock_of(projects: &ProjectsSetup) -> Clock {
        let (now, time) = (projects.clock.clone(), projects.time.clone());
        Clock::new(
            move || i64::try_from(now()).unwrap_or(i64::MAX),
            move |unix_seconds| contract_civil(time.civil(u64::try_from(unix_seconds).unwrap_or(0))),
        )
    }

    /// The first TerminalService contribution owns this window's routes.
    pub(super) fn terminal_port_of(this: WeakEntity<Self>, registry: &Registry, parts: &Rc<WindowParts>) -> contract::Terminals {
        let Some(routes) = registry.of::<TerminalService>().first().copied() else {
            return contract::Terminals::default();
        };
        contract::Terminals::new(Rc::new(WindowTerminals { routes, window: this, parts: Rc::downgrade(parts) }))
    }

    /// The window's file router: the first `FileOpener` takes the request (it posts its own toasts through the
    /// window's ports); else the pure table says where it goes.
    pub(super) fn open_file_of(this: WeakEntity<Self>) -> contract::OpenFile {
        let window = this.clone();
        Rc::new(move |request, cx| {
            let Ok((folder, reveal, opener, parts, ports)) = this.read_with(cx, |this, _| {
                let opener = this.registry.of::<FileOpener>().first().and_then(|opener| {
                    let kind = this.kinds.by_key(opener.kind)?.id;
                    let host = KindPlacement { window: window.clone(), kind, work: Some(this.work.entity_id()) };
                    Some((opener.open, Placement::new(Rc::new(host))))
                });
                let reveal = this.registry.of::<RevealFile>().first().copied();
                (this.usable_folder(), reveal, opener, this.parts.clone(), this.ports.clone())
            }) else {
                return Routed::Nowhere;
            };
            // `join` leaves an absolute path as it is.
            let path = folder.as_deref().map_or_else(|| request.path.clone(), |folder| folder.join(&request.path));
            let request = FileRequest { path, ..request };
            if let Some((open, placement)) = opener {
                open(request, &parts, ports, placement, cx);
                return Routed::Editor;
            }
            let routed = route(folder.as_deref(), &request.path, reveal.is_some());
            if let (Routed::Tree, Some(reveal)) = (routed, reveal) {
                reveal(&request.path, &parts, cx);
            }
            routed
        })
    }
}

/// A part gives a notice its paths whole; the window names them by the folder it has open.
fn shorten(line: &mut String, path: &mut Option<Range<usize>>, folder: Option<&Path>, home: Option<&Path>) {
    let Some(range) = path.clone() else { return };
    let shown = path_in(Path::new(&line[range.clone()]), folder, home);
    *path = Some(range.start..range.start + shown.len());
    line.replace_range(range, &shown);
}

struct WindowTerminals {
    routes: TerminalRoutes,
    window: WeakEntity<AppWindow>,
    // A retained port must not keep the window's terminal targets alive.
    parts: Weak<WindowParts>,
}

impl WindowTerminals {
    fn parts(&self) -> Result<Rc<WindowParts>, TerminalError> {
        self.parts.upgrade().ok_or(TerminalError::Gone)
    }
}

impl TerminalsHost for WindowTerminals {
    fn list(&self, cx: &App) -> Result<Vec<TerminalFacts>, TerminalError> {
        (self.routes.list)(self.parts()?.as_ref(), cx)
    }

    fn by_use(&self, cx: &App) -> Result<Vec<TerminalTarget>, TerminalError> {
        self.window.read_with(cx, |window, cx| window.work.read(cx).terminals_by_use()).map_err(|_| TerminalError::Gone)
    }

    fn show(&self, target: &TerminalTarget, cx: &mut App) -> Result<(), TerminalError> {
        let shown = self.window.update(cx, |window, cx| window.work.update(cx, |work, cx| work.show_terminal(target, cx)));
        if shown.unwrap_or(false) {
            return Ok(());
        }
        (self.routes.show)(target, self.parts()?.as_ref(), cx)
    }

    fn paste(&self, target: &TerminalTarget, text: &str, cx: &mut App) -> Result<(), TerminalError> {
        (self.routes.paste)(target, text, self.parts()?.as_ref(), cx)
    }

    fn enter(&self, target: &TerminalTarget, cx: &mut App) -> Result<(), TerminalError> {
        (self.routes.enter)(target, self.parts()?.as_ref(), cx)
    }

    fn open(
        &self,
        opening: TerminalOpening,
        permit: DispatchPermit,
        cx: &mut App,
    ) -> Result<OpenedTerminal, TerminalError> {
        let parts = self.parts()?;
        let made = self.window.read_with(cx, |window, cx| {
            if window.work.read(cx).waits {
                return None;
            }
            let kind = window.kinds.by_key(self.routes.kind)?.id;
            let host = KindPlacement { window: self.window.clone(), kind, work: Some(window.work.entity_id()) };
            Some((window.ports.clone(), Placement::new(Rc::new(host))))
        });
        let (ports, placement) = made.ok().flatten().ok_or(TerminalError::Unavailable)?;
        (self.routes.open)(opening, permit, &parts, ports, placement, cx)
    }

    fn read(&self, target: &TerminalTarget, lines: usize, cx: &App) -> Result<TerminalReader, TerminalError> {
        (self.routes.read)(target, lines, self.parts()?.as_ref(), cx)
    }

    fn running(&self, target: &TerminalTarget, cx: &App) -> Result<BusyProbe, TerminalError> {
        (self.routes.running)(target, self.parts()?.as_ref(), cx)
    }

    fn close(&self, target: &TerminalTarget, cx: &mut App) -> Result<(), TerminalError> {
        (self.routes.close)(target, self.parts()?.as_ref(), cx)
    }
}
