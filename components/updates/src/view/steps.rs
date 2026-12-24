//! Install Update and Restart: each runs `update`'s step on a short-lived thread and the answer comes back
//! through a channel to a foreground task; a failure is a notice and the pill shows what can still
//! be done.

use std::time::Instant;

use gpui_kit::base::async_util::unbounded;
use gpui_kit::*;
use update::text::{self, Message, RestartReason};
use update::{Build, InstallError, PutBack, RestartCause, RestartError, RestartRequest, UpdateState, Version};
use workbench::display_path;

use super::popover::Offer;
use super::{Step, UpdateView};

impl UpdateView {
    /// The popover's primary button.
    pub(super) fn act(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.popover.as_ref().map(|popover| popover.offer.clone()) {
            Some(Offer::Install(build)) => self.install_build(build, window, cx),
            Some(Offer::Restart(new)) if self.offers_save() => self.save_and_restart(new, window, cx),
            Some(Offer::Restart(new)) => self.restart(new, window, cx),
            Some(Offer::Page(release)) => {
                cx.open_url(&release.page());
                self.drop_popover(cx);
            }
            None => {}
        }
    }

    fn install_build(&mut self, build: Build, window: &mut Window, cx: &mut Context<Self>) {
        let Some(install) = self.install.clone() else { return };
        if self.step != Step::Idle {
            return;
        }
        self.step = Step::Installing;
        cx.notify();
        let (done, answer) = unbounded();
        let thread_build = build.clone();
        let deadline = Instant::now() + self.step_limit;
        std::thread::spawn(move || {
            let _ = done.try_send(update::install_build(&install, &thread_build, deadline));
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(result) = answer.recv().await else { return };
            let _ = this.update(cx, |this, cx| this.installed(&build, result, cx));
        })
        .detach();
    }

    /// `Ok`: the next scan is the next state; it goes through the one-at-a-time path, so an older scan cannot land after
    /// it, and the step ends with it (`settled`), so the pill never shows the old state between the two.
    fn installed(&mut self, build: &Build, result: Result<(), InstallError>, cx: &mut Context<Self>) {
        match result {
            Ok(()) => {
                self.settling = true;
                self.changed(cx);
            }
            Err(error) => {
                self.step = Step::Idle;
                self.drop_popover(cx);
                let message = self.install_failed(&build.version, error);
                self.post_message(message, cx);
                cx.notify();
            }
        }
    }

    /// The scan after the install is in: the step is over.
    pub(super) fn settled(&mut self, cx: &mut Context<Self>) {
        self.settling = false;
        self.step = Step::Idle;
        self.drop_popover(cx);
    }

    fn install_failed(&self, new: &Version, error: InstallError) -> Message {
        let (new, current) = (new.to_string(), self.own_version.to_string());
        match error {
            InstallError::Write { kind, .. } => {
                let dir = self.install.as_ref().map(|install| install.dir()).unwrap_or(std::path::Path::new(""));
                text::cannot_install_write(&new, kind, &display_path(dir, self.home.as_deref()), &current)
            }
            InstallError::Check(reason) => text::cannot_install_check(&new, &reason, &current),
            InstallError::Timeout => text::cannot_install_timeout(&new, &current),
            InstallError::Mixed(_) => text::cannot_install_mixed(&new, &current),
        }
    }

    pub(super) fn restart(&mut self, new: Version, window: &mut Window, cx: &mut Context<Self>) {
        let Some(install) = self.install.clone() else { return };
        if self.step != Step::Idle {
            return;
        }
        self.step = Step::Restarting;
        cx.notify();
        let (bounds, maximized) = match window.window_bounds() {
            WindowBounds::Maximized(bounds) => (bounds, true),
            WindowBounds::Windowed(bounds) | WindowBounds::Fullscreen(bounds) => (bounds, false),
        };
        let size = Some((f32::from(bounds.size.width), f32::from(bounds.size.height)));
        let request = RestartRequest { size, maximized };
        let folder = self.restart.folder(cx);
        let own = self.own_version;
        let deadline = Instant::now() + self.step_limit;
        let (done, answer) = unbounded();
        std::thread::spawn(move || {
            let restarted = update::restart(&install, &request, folder.as_deref(), &own, &update::start_detached, deadline);
            let _ = done.try_send(restarted);
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(result) = answer.recv().await else { return };
            let _ = this.update(cx, |this, cx| this.restarted(&new, result, cx));
        })
        .detach();
    }

    /// `Ok`: the new window is up and this one goes (the frame closes it). `Err`: by what was put back.
    fn restarted(&mut self, new: &Version, result: Result<(), RestartError>, cx: &mut Context<Self>) {
        let Err(error) = result else {
            self.restart.close_for_restart(cx);
            return;
        };
        self.step = Step::Idle;
        self.drop_popover(cx);
        if matches!(error.put_back, PutBack::Failed(_)) {
            // Both actions would fail again until the installed program changes.
            self.broken = Some(*new);
        }
        self.post_message(restart_failed(&error, new, &self.own_version), cx);
        cx.notify();
    }

    /// The state the pill shows: no pill while the installed program is the one that failed and could not be replaced.
    pub(super) fn shown_state(&self) -> Option<&UpdateState> {
        let state = self.updates.as_ref()?.state();
        match (state, &self.broken) {
            (UpdateState::RestartWaiting(installed), Some(broken)) if installed == broken => None,
            _ => Some(state),
        }
    }
}

fn restart_failed(error: &RestartError, new: &Version, current: &Version) -> Message {
    let (new, current) = (new.to_string(), current.to_string());
    let reason = match &error.cause {
        RestartCause::Spawn(reason) => RestartReason::Spawn(reason),
        RestartCause::Exited(status) => RestartReason::Exited(status),
        RestartCause::Timeout => RestartReason::Timeout,
    };
    match &error.put_back {
        PutBack::Done => text::cannot_start_new(&new, reason, &current),
        PutBack::NotNeeded => text::cannot_restart(reason, &current),
        PutBack::Failed(why) => text::cannot_put_back(&current, &new, why),
    }
}
