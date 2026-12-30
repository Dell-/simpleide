//! The question after a crash, one per part: what gone windows left running, and what the user says about it.
//! Its modules hand one another no state: `search` only claims files, `look` alone makes the list, from them.

use std::path::PathBuf;

use contract::Process;
use gpui_kit::Context;
use workbench::Answer;

use super::AppWindow;

mod look;
mod search;
mod words;

/// One process of a gone window, as one part's question shows it.
pub(super) struct Asked {
    component: String,
    process: Process,
    folder: Option<PathBuf>,
    /// None for a part that is off: its folder stands for it.
    says: Option<contract::Left>,
    source: Source,
}

/// Where the question knows a process from.
pub(super) enum Source {
    /// A file this window has claimed.
    Claimed,
}

/// The list that is shown.
#[derive(Default)]
pub(super) struct LeftBehind {
    asked: Vec<Asked>,
}

impl AppWindow {
    /// The only writer of the list.
    fn show_left(&mut self, now: Vec<Asked>, _cx: &mut Context<Self>) {
        self.left.asked = now;
    }

    /// Hears the buttons of the part's question.
    fn answer_left(&mut self, _component: &str, _answer: Answer, _cx: &mut Context<Self>) {}
}
