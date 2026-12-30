//! What a restart would end, asked for the `keeps` of the build it starts, and the second look at the press of
//! Restart: what the popover showed may no longer be true by then.

use contract::{Keeps, RestartFacts};
use gpui_kit::*;
use update::{RunningCopy, Version};

use super::{Step, UpdateView};

impl UpdateView {
    /// Asks the window what a restart into the installed build would end, and with what that build keeps.
    pub(super) fn ask_facts(&mut self, cx: &mut Context<Self>) -> Task<RestartFacts> {
        #[cfg(feature = "test-support")]
        {
            self.probe_reads += 1;
        }
        let (own_exe, install) = (self.own_exe.clone(), self.install.clone());
        let own = self.own_version;
        let restart = self.restart.clone();
        cx.spawn(async move |_, cx| {
            // A restart from here is always into another version, so the running build's rows are never asked for.
            let keeps = cx
                .background_spawn(async move { RunningCopy::new(own_exe, install).next_keeps(&own, Vec::new()) })
                .await;
            let keeps: Vec<_> = keeps.into_iter().map(|(component, version)| Keeps { component, version }).collect();
            cx.update(|cx| restart.facts(&keeps, cx)).await
        })
    }

    /// Restarts unless that would now end or lose more than `shown`, what the popover said at the press; then the
    /// popover stays with the new facts.
    pub(super) fn restart_unless_worse(
        &mut self,
        new: Version,
        shown: RestartFacts,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.step != Step::Idle {
            return;
        }
        self.step = Step::Restarting;
        cx.notify();
        let facts = self.ask_facts(cx);
        cx.spawn_in(window, async move |this, cx| {
            let now = facts.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if shown.got_worse(&now) {
                    this.stop_restart(&now, window, cx);
                } else {
                    this.hand_over(new, &now, window, cx);
                }
            });
        })
        .detach();
    }
}
