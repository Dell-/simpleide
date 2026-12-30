//! Install Update and Restart: each runs `update`'s step on a short-lived thread and the answer comes back
//! through a channel to a foreground task; a failure is a notice and the pill shows what can still
//! be done.

use std::cell::Cell;
use std::ffi::OsString;
use std::path::Path;
use std::time::Instant;

use contract::{NewWindow, Notice, NoticeAction, NoticeRun, RestartFacts, Restarted, Tone};
use gpui_kit::base::async_util::unbounded;
use gpui_kit::*;
use update::text::{self, Message, RestartReason};
use update::{Build, InstallError, PutBack, RestartError, RestartRequest, UpdateState, Version};
use workbench::{close_text, display_path};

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

    /// The restart itself, once the press was looked at again; the step is `Restarting` already.
    pub(super) fn hand_over(&mut self, new: Version, facts: &RestartFacts, window: &mut Window, cx: &mut Context<Self>) {
        let Some(install) = self.install.clone() else { return };
        let own = self.own_version;
        let step_limit = self.step_limit;
        let start = move |new_window: NewWindow| {
            let NewWindow { record, folder, input, size, maximized } = new_window;
            let request = RestartRequest { size, maximized, record: None };
            // `restart` starts one program.
            let input = Cell::new(input);
            let spawn = |exe: &Path, args: &[OsString]| update::start_with_input(exe, args, input.take());
            let deadline = Instant::now() + step_limit;
            update::restart(&install, &request, record.as_deref(), folder.as_deref(), &own, &spawn, deadline)
        };
        let restarted = self.restart.run(facts, start, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let restarted = restarted.await;
            let _ = this.update(cx, |this, cx| this.restarted(&new, restarted, cx));
        })
        .detach();
    }

    fn restarted(&mut self, new: &Version, restarted: Restarted<RestartError>, cx: &mut Context<Self>) {
        match restarted {
            Restarted::Closed => {}
            Restarted::Stayed { knows } => self.stayed(knows, cx),
            Restarted::Ended(status) => {
                self.restart_over(cx);
                let status = status.to_string();
                let message = text::cannot_restart(RestartReason::Exited(&status), &self.own_version.to_string());
                self.post_message(message, cx);
            }
            Restarted::NotBegun(reason) => self.restart_not_begun(&reason, cx),
            Restarted::Failed(error) => {
                self.restart_over(cx);
                if matches!(error.put_back, PutBack::Failed(_)) {
                    // Both actions would fail again until the installed program changes.
                    self.broken = Some(*new);
                }
                self.post_message(restart_failed(&error, new, &self.own_version), cx);
            }
        }
    }

    /// The new window came up and did not take in time: says what this window keeps.
    fn stayed(&mut self, knows: bool, cx: &mut Context<Self>) {
        self.restart_over(cx);
        let [title, detail] = close_text::old_window_notice(knows);
        let restart = self.restart.clone();
        let close = NoticeAction {
            label: close_text::CLOSE_WINDOW.into(),
            primary: false,
            run: NoticeRun::new(move |cx| restart.close_window(cx)),
        };
        let notice = Notice {
            title: title.into(),
            detail: detail.into(),
            path: None,
            detail_path: None,
            tone: Tone::Info,
            actions: vec![close],
        };
        self.post.post(notice, cx);
    }

    fn restart_not_begun(&mut self, reason: &str, cx: &mut Context<Self>) {
        self.restart_over(cx);
        let message = text::cannot_restart(RestartReason::Spawn(reason), &self.own_version.to_string());
        self.post_message(message, cx);
    }

    /// This window goes on: the pill can be used again.
    fn restart_over(&mut self, cx: &mut Context<Self>) {
        self.step = Step::Idle;
        self.drop_popover(cx);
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
    let reason = RestartReason::from(&error.cause);
    match &error.put_back {
        PutBack::Done => text::cannot_start_new(&new, reason, &current),
        PutBack::NotNeeded => text::cannot_restart(reason, &current),
        PutBack::Failed(why) => text::cannot_put_back(&current, &new, why),
    }
}
