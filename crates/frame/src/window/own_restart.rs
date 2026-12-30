//! The window's own restart of its program, without Updates: one per window, so that how it ended outlives the page
//! that asked for it.

use std::cell::Cell;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use contract::{
    Keeps, NewWindow, NoticeAction, NoticeRun, PostNotice, RestartFacts, Restarted, Saved, Tone, WindowRestart,
};
use gpui_kit::*;
use update::text::{self, RestartReason};
use update::{PutBack, RestartRequest, RunningCopy, Version};
use workbench::close_text;

#[cfg(feature = "test-support")]
use super::AppWindow;
use crate::registry::Launch;
use crate::saved_choices::SavedChoices;

#[derive(Default)]
pub(crate) enum State {
    #[default]
    AtRest,
    Restarting,
    /// The window goes on, for this reason.
    Failed(Failure),
    /// Nothing was started: the restart would end what these facts name.
    WouldEnd(Box<RestartFacts>),
}

/// What a failed restart says.
pub(crate) struct Failure {
    /// In the bottom line of the page Components.
    line: String,
    /// The two lines of the toast where that page is not shown; `None`: a toast has said it already.
    toast: Option<(String, String)>,
}

const KEEPS_RUNNING: &str = "This window keeps running with its terminals";
const APPLY_LATER: &str = "the changes apply the next time you open simple-ide.";

/// Emitted when the state became `WouldEnd`: the user is to be asked.
pub(crate) struct Asks;

impl EventEmitter<Asks> for OwnRestart {}

#[derive(Clone)]
struct Means {
    port: WindowRestart,
    post: PostNotice,
    copy: RunningCopy,
    own: Version,
    step_limit: Duration,
}

pub(crate) struct OwnRestart {
    means: Means,
    state: State,
    /// The installed version, where it is not the one that runs: a restart starts it.
    newer: Option<Version>,
}

impl OwnRestart {
    pub(super) fn new(
        port: WindowRestart,
        post: PostNotice,
        copy: RunningCopy,
        own: &str,
        step_limit: Duration,
    ) -> Self {
        let own = Version::parse(own).expect("the window's version is x.y.z");
        Self { means: Means { port, post, copy, own, step_limit }, state: State::default(), newer: None }
    }

    fn set(&mut self, state: State, cx: &mut Context<Self>) {
        self.state = state;
        cx.notify();
    }

    pub(crate) fn is_restarting(&self) -> bool {
        matches!(self.state, State::Restarting)
    }

    pub(crate) fn failure(&self) -> Option<&str> {
        match &self.state {
            State::Failed(failure) => Some(&failure.line),
            _ => None,
        }
    }

    /// The user's next act takes the place of how the last restart ended.
    pub(crate) fn dismiss(&mut self, cx: &mut Context<Self>) {
        if self.failure().is_some() {
            self.set(State::AtRest, cx);
        }
    }

    pub(crate) fn would_end(&self) -> Option<&RestartFacts> {
        match &self.state {
            State::WouldEnd(facts) => Some(facts),
            _ => None,
        }
    }

    pub(crate) fn newer(&self) -> Option<Version> {
        self.newer
    }

    /// Asks the disk which version is installed now.
    pub(crate) fn look_for_newer(&mut self, cx: &mut Context<Self>) {
        let (copy, own) = (self.means.copy.clone(), self.means.own);
        let found = cx.background_spawn(async move { copy.installed_version().filter(|version| *version != own) });
        cx.spawn(async move |this, cx| {
            let newer = found.await;
            _ = this.update(cx, |this, cx| {
                this.newer = newer;
                cx.notify();
            });
        })
        .detach();
    }

    /// What a restart would end now; `None` when the window is closed.
    pub(crate) fn look(&self, window: &Window, cx: &App) -> Task<Option<RestartFacts>> {
        let (means, running) = (self.means.clone(), cx.global::<Launch>().own_keeps());
        window.spawn(cx, async move |cx| means.look(running, cx).await)
    }

    /// Restarts the window's program. It asks first (`Asks`) when that would end or lose something, or, with the facts
    /// of the question the user answered in `shown`, more than those. `save` saves the unsaved files before.
    pub(crate) fn restart(
        &mut self,
        shown: Option<RestartFacts>,
        save: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(self.state, State::Restarting) {
            return;
        }
        self.set(State::Restarting, cx);
        let launch = cx.global::<Launch>();
        let (home, running) = (launch.app_home_or_why(), launch.own_keeps());
        let means = self.means.clone();
        cx.spawn_in(window, async move |this, cx| {
            // None: the window is closed, and there is nobody to tell.
            if let Some(state) = means.run(home, running, shown, save, cx).await {
                _ = this.update_in(cx, |this, window, cx| {
                    if let State::Failed(Failure { toast: Some(toast), .. }) = &state
                        && !crate::settings::shows_components(window, cx)
                    {
                        this.means.tell_failed(toast, cx);
                    }
                    let asks = matches!(state, State::WouldEnd(_));
                    this.set(state, cx);
                    if asks {
                        cx.emit(Asks);
                    }
                });
            }
        })
        .detach();
    }
}

impl Means {
    async fn look(&self, running: Vec<(String, u32)>, cx: &mut AsyncWindowContext) -> Option<RestartFacts> {
        let (copy, own) = (self.copy.clone(), self.own);
        let keeps = cx.background_spawn(async move { copy.next_keeps(&own, running) }).await;
        let keeps: Vec<_> = keeps.into_iter().map(|(component, version)| Keeps { component, version }).collect();
        Some(cx.update(|_, cx| self.port.facts(&keeps, cx)).ok()?.await)
    }

    async fn run(
        self,
        home: Result<PathBuf, String>,
        running: Vec<(String, u32)>,
        shown: Option<RestartFacts>,
        save: bool,
        cx: &mut AsyncWindowContext,
    ) -> Option<State> {
        let restarts = match home {
            Ok(home) => home.join("restarts"),
            Err(reason) => return Some(self.failed(RestartReason::Spawn(&reason))),
        };
        // The item that refused has said why.
        if save && cx.update(|_, cx| self.port.save_all(cx)).ok()?.await == Saved::Refused {
            return Some(State::AtRest);
        }
        let facts = self.look(running, cx).await?;
        // The look has waited for the switches' writes.
        if let Some(reason) = cx.update(|_, cx| SavedChoices::shared(cx).read(cx).unwritten()).ok()? {
            let detail = format!("{KEEPS_RUNNING}; the last switch is not saved.");
            return Some(self.failed_with(RestartReason::Spawn(&reason), detail));
        }
        let asks = match &shown {
            Some(shown) => shown.got_worse(&facts),
            None => !facts.rows.is_empty() || !facts.unsaved.is_empty(),
        };
        if asks {
            return Some(State::WouldEnd(Box::new(facts)));
        }
        let start = self.start(restarts);
        let restarted = cx.update(|window, cx| self.port.run(&facts, start, window, cx)).ok()?.await;
        Some(match restarted {
            Restarted::Closed => State::Restarting,
            Restarted::Stayed { knows } => {
                cx.update(|_, cx| self.tell_stayed(knows, cx)).ok()?;
                State::AtRest
            }
            Restarted::Ended(status) => self.failed(RestartReason::Exited(&status.to_string())),
            Restarted::NotBegun(reason) => self.failed(RestartReason::Spawn(&reason)),
            Restarted::Failed((error, tried)) => {
                let new = tried.unwrap_or(self.own).to_string();
                let reason = RestartReason::from(&error.cause);
                if let PutBack::Done = error.put_back {
                    let message = text::cannot_start_new(&new, reason, &self.own.to_string());
                    let line = format!("{} {}", message.title, message.detail);
                    let detail = format!("{} The changes apply the next time you open simple-ide.", message.detail);
                    return Some(State::Failed(Failure { line, toast: Some((message.title, detail)) }));
                }
                if let PutBack::Failed(why) = &error.put_back {
                    let message = text::cannot_put_back(&self.own.to_string(), &new, why);
                    let notice = contract::Notice {
                        title: message.title,
                        detail: message.detail,
                        path: message.path,
                        detail_path: None,
                        tone: Tone::Error,
                        actions: Vec::new(),
                    };
                    cx.update(|_, cx| self.post.post(notice, cx)).ok()?;
                    let line = self.cannot_restart(reason);
                    return Some(State::Failed(Failure { line, toast: None }));
                }
                self.failed(reason)
            }
        })
    }

    /// Starts this copy's program; a failure comes with the version that was installed before the start.
    fn start(
        &self,
        restarts: PathBuf,
    ) -> impl FnOnce(NewWindow) -> Result<std::process::Child, (update::RestartError, Option<Version>)> + use<> {
        let (copy, own, step_limit) = (self.copy.clone(), self.own, self.step_limit);
        move |new_window| {
            let NewWindow { record, folder, input, size, maximized } = new_window;
            let request = RestartRequest { size, maximized, record };
            // `restart` starts one program.
            let input = Cell::new(input);
            let spawn = |exe: &Path, args: &[OsString]| update::start_with_input(exe, args, input.take());
            let deadline = Instant::now() + step_limit;
            // A put-back brings the old manifest back.
            let tried = copy.installed_version();
            copy.restart(&restarts, &request, folder.as_deref(), &own, &spawn, deadline)
                .map_err(|error| (error, tried))
        }
    }

    fn cannot_restart(&self, reason: RestartReason) -> String {
        text::cannot_restart(reason, &self.own.to_string()).title
    }

    fn failed(&self, reason: RestartReason) -> State {
        self.failed_with(reason, format!("{KEEPS_RUNNING}; {APPLY_LATER}"))
    }

    fn failed_with(&self, reason: RestartReason, detail: String) -> State {
        let line = self.cannot_restart(reason);
        State::Failed(Failure { toast: Some((line.clone(), detail)), line })
    }

    fn tell_failed(&self, (title, detail): &(String, String), cx: &mut App) {
        let notice = contract::Notice {
            title: title.clone(),
            detail: detail.clone(),
            path: None,
            detail_path: None,
            tone: Tone::Error,
            actions: Vec::new(),
        };
        self.post.post(notice, cx);
    }

    /// The new window came up and did not take in time: says what this window keeps.
    fn tell_stayed(&self, knows: bool, cx: &mut App) {
        let [title, detail] = close_text::old_window_notice(knows);
        let port = self.port.clone();
        let close = NoticeAction {
            label: close_text::CLOSE_WINDOW.into(),
            primary: false,
            run: NoticeRun::new(move |cx| port.close_window(cx)),
        };
        let notice = contract::Notice {
            title: title.into(),
            detail: detail.into(),
            path: None,
            detail_path: None,
            tone: Tone::Info,
            actions: vec![close],
        };
        self.post.post(notice, cx);
    }
}

#[cfg(feature = "test-support")]
impl AppWindow {
    pub fn restart_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.own_restart.update(cx, |own, cx| own.restart(None, false, window, cx));
    }

    pub fn own_restart_state(&self, cx: &App) -> String {
        match &self.own_restart.read(cx).state {
            State::AtRest => "at rest".into(),
            State::Restarting => "restarting".into(),
            State::Failed(failure) => format!("failed: {}", failure.line),
            State::WouldEnd(facts) => {
                let rows: Vec<_> = facts.rows.iter().map(|row| row.label.to_string()).collect();
                format!("would end: {}", rows.join(", "))
            }
        }
    }
}
