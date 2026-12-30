//! What of the claimed files is asked about now, and when that is computed.

use std::collections::HashSet;
use std::io;

use contract::points::WindowState;
use gpui_kit::{App, AppContext as _, Context, Task};
use workbench::record::{self, Entry};

use super::super::AppWindow;
use super::super::own_record::records_folder;

impl AppWindow {
    pub(super) fn look_at_left(&mut self, _cx: &mut Context<Self>) {}

    /// Read again for a press: only what the part's question shows. An error is "cannot tell", so no act.
    pub(super) fn left_now(&self, component: &str, cx: &App) -> Task<io::Result<Vec<record::Left>>> {
        let records = records_folder(self.registry.facts());
        let (claimed, seen) = (self.own_record.claimed_paths(), self.seen_processes(cx));
        let component = component.to_string();
        cx.background_spawn(async move {
            let records = records.ok_or_else(|| io::Error::other("there is no state folder"))?;
            let start = record::own_start_time().ok_or_else(|| io::Error::other("this process has no start time"))?;
            let mut left = record::unseen(&records, &claimed, &seen, (std::process::id(), start))?.left;
            for leftover in &mut left {
                leftover.record.head.retain(|entry| !matches!(entry, Entry::Process { component: of, .. } if *of != component));
            }
            left.retain(|leftover| leftover.record.head.iter().any(|entry| matches!(entry, Entry::Process { .. })));
            Ok(left)
        })
    }

    /// The pids that a tab of this window shows or waits for, as the parts say now.
    fn seen_processes(&self, cx: &App) -> HashSet<u32> {
        let mut seen = HashSet::new();
        for part in self.registry.of::<WindowState>() {
            seen.extend((part.state)(&self.parts, cx).into_iter().flat_map(|state| state.processes));
            seen.extend(part.waits.into_iter().flat_map(|waits| waits(&self.parts, cx)));
        }
        seen
    }
}

/// What the behaviour tests ask of a press; a normal build has none of it.
#[cfg(feature = "test-support")]
impl AppWindow {
    /// The pids of each leftover that `left_now` gives for `component`, in order.
    pub fn left_now_pids(&self, component: &str, cx: &App) -> Task<io::Result<Vec<Vec<u32>>>> {
        let left = self.left_now(component, cx);
        cx.background_spawn(async move {
            let pids = |left: record::Left| {
                let mut pids: Vec<u32> = left
                    .record
                    .head
                    .iter()
                    .filter_map(|entry| match entry {
                        Entry::Process { pid, .. } => Some(*pid),
                        _ => None,
                    })
                    .collect();
                pids.sort_unstable();
                pids
            };
            Ok(left.await?.into_iter().map(pids).collect())
        })
    }
}
