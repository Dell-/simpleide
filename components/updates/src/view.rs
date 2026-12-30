//! The update UI of a window: the installed copy watches the install folder, scans on
//! every change and shows the pill at the title bar's right end.

mod pill;
mod popover;
mod recheck;
mod steps;

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use file_tree::FolderWatch;
use gpui_kit::base::async_util::{Sender, unbounded};
use gpui_kit::component::h_flex;
use gpui_kit::*;
use contract::{PostNotice, WindowRestart};
use update::text::{self, Message};
use update::{Install, Release, Scan, ScanProblem, UpdateState, Updates, Version};
use workbench::display_path;

use crate::{LatestRelease, UpdateSetup, notice_of};

/// How often a window that installs nothing asks for a new release.
const ASK_AGAIN: Duration = Duration::from_secs(60 * 60);

/// A step of the popover that runs: the pill and the buttons show it and the popover cannot be closed.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Idle,
    Installing,
    Restarting,
}

pub struct UpdateView {
    install: Option<Install>,
    own_exe: PathBuf,
    homebrew: bool,
    own_version: Version,
    home: Option<PathBuf>,
    /// None for a dev copy, and until the installed copy has been found out.
    updates: Option<Updates>,
    watch: Option<FolderWatch>,
    scanning: bool,
    /// A change came while a scan ran: one more scan follows (at most one at a time).
    rescan: bool,
    focus: FocusHandle,
    /// Asked when the popover opens, on every refresh and at Restart; closes the window once the new one is up.
    restart: WindowRestart,
    post: PostNotice,
    popover: Option<popover::Popover>,
    /// An ask of the facts for the popover is in flight: at most one (the click, then the refresh).
    asking: bool,
    step: Step,
    /// The installed version that did not start and could not be replaced: no pill for it.
    broken: Option<Version>,
    pill_bounds: Rc<Cell<Bounds<Pixels>>>,
    /// The focus the closed popover gives back, applied by the next frame.
    refocus: Option<FocusHandle>,
    step_limit: Duration,
    /// The install is done and the scan that shows its result is on its way.
    settling: bool,
    #[cfg(feature = "test-support")]
    probe_reads: usize,
    #[cfg(feature = "test-support")]
    renders: usize,
}

impl UpdateView {
    pub fn new(setup: UpdateSetup, restart: WindowRestart, post: PostNotice, cx: &mut Context<Self>) -> Self {
        let UpdateSetup { install, latest, homebrew, own_version, own_exe, step_limit } = setup;
        if let Some(install) = install.clone() {
            Self::start(install, own_exe.clone(), cx);
        } else if let Some(latest) = latest {
            Self::ask_for_releases(latest, cx);
        }
        Self {
            install,
            own_exe,
            homebrew,
            own_version,
            home: std::env::var_os("HOME").map(PathBuf::from),
            updates: None,
            watch: None,
            scanning: false,
            rescan: false,
            focus: cx.focus_handle().tab_stop(true),
            restart,
            post,
            popover: None,
            asking: false,
            step: Step::Idle,
            broken: None,
            pill_bounds: Rc::default(),
            refocus: None,
            step_limit,
            settling: false,
            #[cfg(feature = "test-support")]
            probe_reads: 0,
            #[cfg(feature = "test-support")]
            renders: 0,
        }
    }

    /// Only the installed copy watches; the folder checks run off the UI thread.
    fn start(install: Install, own_exe: PathBuf, cx: &mut Context<Self>) {
        let (changes, incoming) = unbounded();
        cx.spawn(async move |this, cx| {
            let started = cx.background_spawn(async move { watch(&install, &own_exe, changes) }).await;
            let Some((scan, watch)) = started else { return };
            let found = this.update(cx, |this, cx| {
                this.updates = Some(Updates::new(this.own_version));
                this.watch = watch;
                this.scanned(scan, cx);
            });
            if found.is_err() {
                return;
            }
            while incoming.recv().await.is_ok() {
                if this.update(cx, |this, cx| this.changed(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// At once, then hourly while the window is there; the download runs on a thread of its own.
    fn ask_for_releases(latest: LatestRelease, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let (done, answer) = unbounded();
                let ask = latest.clone();
                std::thread::spawn(move || {
                    let _ = done.try_send(ask());
                });
                let found = answer.recv().await.ok().flatten();
                if this.update(cx, |this, cx| found.map(|release| this.released(release, cx))).is_err() {
                    return;
                }
                cx.background_executor().timer(ASK_AGAIN).await;
            }
        })
        .detach();
    }

    fn released(&mut self, release: Release, cx: &mut Context<Self>) {
        let own = self.own_version;
        if self.updates.get_or_insert_with(|| Updates::new(own)).released(release) {
            // What the popover offers is stale.
            self.close_popover(cx);
            cx.notify();
        }
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        let Some(install) = self.install.clone() else { return };
        if self.scanning {
            self.rescan = true;
            return;
        }
        self.scanning = true;
        cx.spawn(async move |this, cx| {
            let scan = cx.background_spawn(async move { update::scan(&install) }).await;
            let _ = this.update(cx, |this, cx| this.scanned(scan, cx));
        })
        .detach();
    }

    fn scanned(&mut self, scan: Scan, cx: &mut Context<Self>) {
        self.scanning = false;
        let Some(updates) = &mut self.updates else { return };
        let change = updates.take(scan);
        for problem in change.newly_unreadable {
            if let ScanProblem::Unreadable { path, reason, .. } = problem {
                let shown = display_path(&path, self.home.as_deref());
                self.post_message(text::cannot_read_update(&shown, &reason, &self.own_version.to_string()), cx);
            }
        }
        if change.state_changed {
            // A newer build, or the install by another writer: what the popover offers is stale.
            self.close_popover(cx);
            cx.notify();
        }
        if std::mem::take(&mut self.rescan) {
            self.changed(cx);
        }
        if self.settling && !self.scanning {
            self.settled(cx);
        }
    }

    fn post_message(&self, message: Message, cx: &mut Context<Self>) {
        self.post.post(notice_of(&message), cx);
    }

    /// The pill's text in the states that show one.
    pub fn pill_label(&self) -> Option<String> {
        match self.step {
            Step::Installing => return Some("Installing…".into()),
            Step::Restarting => return Some("Restarting…".into()),
            Step::Idle => {}
        }
        match self.shown_state()? {
            UpdateState::Current => None,
            UpdateState::Waiting(build) => Some(format!("Update to {}", build.version)),
            UpdateState::RestartWaiting(_) => Some("Restart to Update".into()),
            UpdateState::Released(release) => Some(format!("Update to {}", release.version)),
        }
    }

    /// Dimmed to half while a step runs (disabled).
    pub fn pill_opacity(&self) -> f32 {
        if self.step == Step::Idle { 1. } else { 0.5 }
    }

    #[cfg(feature = "test-support")]
    pub fn is_watching(&self) -> bool {
        self.watch.is_some()
    }

    #[cfg(feature = "test-support")]
    pub fn renders(&self) -> usize {
        self.renders
    }
}

/// For a dev copy: `None`. Otherwise `updates` exists, the first scan is done and the watch runs on the install's
/// `state` folder and `updates` in it (non-recursive).
fn watch(install: &Install, own_exe: &std::path::Path, changes: Sender<()>) -> Option<(Scan, Option<FolderWatch>)> {
    if !install.is_running_copy(own_exe) {
        return None;
    }
    if let Err(error) = std::fs::create_dir_all(install.updates()) {
        log::warn!("cannot create {}: {error}", install.updates().display());
    }
    let scan = update::scan(install);
    let watch = FolderWatch::start(install.state(), move |_| {
        let _ = changes.try_send(());
    })
    .inspect_err(|error| log::warn!("{error}"))
    .ok()
    .map(|mut watch| {
        watch.watch_only(&["".into(), "updates".into()]);
        watch
    });
    Some((scan, watch))
}

impl Render for UpdateView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(feature = "test-support")]
        {
            self.renders += 1;
        }
        if let Some(handle) = self.refocus.take() {
            theme::focus_while_drawing(&handle, window, cx);
        }
        let open = self.popover.is_some() || self.asking;
        let press = cx.listener(|this, _, window, cx| this.open_popover(window, cx));
        let this = cx.entity();
        h_flex().h_full().children(self.pill_label().map(|label| {
            pill::pill(
                pill::Look { label, open, opacity: self.pill_opacity() },
                &self.focus,
                self.pill_bounds.clone(),
                press,
                window,
                cx,
            )
        }))
        .children(self.popover_overlay(&this, window))
    }
}
