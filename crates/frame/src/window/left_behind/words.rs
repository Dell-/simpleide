//! From the list to the question a part's toast shows. Pure.

use std::path::Path;

use gpui_kit::SharedString;
use workbench::{Question, Returns};

use super::Asked;

/// What the frame knows of the asked part and of this window, beside the list.
pub(super) struct Part<'a> {
    pub name: &'a str,
    /// None for a part that is off.
    pub kept_running: Option<fn(Option<usize>) -> SharedString>,
    /// Why nothing of the part can come back in this launch.
    pub unavailable: Option<Returns>,
    /// This window's folder, whose rows come first.
    pub folder: Option<&'a Path>,
    pub home: Option<&'a Path>,
}

/// `asked` is the part's share of the list.
pub(super) fn question_of(part: &Part, _asked: &[&Asked]) -> Question {
    Question {
        part: part.name.to_string(),
        kept_running: None,
        folders: Vec::new(),
        returns: Returns::NoneOfThem,
        failed: None,
    }
}
