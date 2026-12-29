//! The state of the rows (`RowStates`), read in the background: the disk's watch covers only the folders that are listed,
//! and a commit made elsewhere changes no file of the folder.

use super::*;

const REFRESH: Duration = Duration::from_secs(3);
/// A read may take this share of the time at most: a big repository is asked less often.
const REST: u32 = 10;

impl TreeView {
    pub(super) fn watch_states(root: &Path, ports: &Ports, cx: &mut Context<Self>) -> Option<Task<()>> {
        let read = ports.contributions.of::<file_tree_points::RowStates>().first()?.read;
        let root = root.to_path_buf();
        Some(cx.spawn(async move |this, cx| {
            loop {
                let root = root.clone();
                let started = cx.background_executor().now();
                let states = cx.background_spawn(async move { read(&root) }).await;
                let took = cx.background_executor().now() - started;
                let updated = this.update(cx, |this, cx| {
                    if this.states != states {
                        this.states = states;
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    break;
                }
                cx.background_executor().timer(REFRESH.max(took * REST)).await;
            }
        }))
    }
}
