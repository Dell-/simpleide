//! Finding and claiming what gone windows left, at a launch and at an opening.

use std::path::Path;

use gpui_kit::{Context, Task};
use layout::KindId;

use super::super::AppWindow;

impl AppWindow {
    /// Claims what was left and gives the kinds whose items wait for the answer. `opened` is the folder being opened.
    pub(in crate::window) fn search_left(&mut self, _opened: Option<&Path>, _cx: &mut Context<Self>) -> Task<Vec<KindId>> {
        Task::ready(Vec::new())
    }
}
