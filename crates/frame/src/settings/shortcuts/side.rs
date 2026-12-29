//! What the page shows on the sides Global and Project.

use contract::settings::{PageLine, Refused};
use gpui_kit::component::WindowExt as _;
use gpui_kit::*;
use workbench::shortcuts::Level;

use super::{Page, model};
use crate::shortcuts::Shortcuts;

const EVERY_PROJECT: &str = "Used in every project, unless the project has a key of its own.";

/// What a reset on `side` goes to.
pub(super) fn target(side: Level) -> &'static str {
    if side == Level::Project { "Global" } else { "Default" }
}

/// `refused` is of the project's side alone.
pub(super) fn grey_line(shortcuts: &Shortcuts, side: Level, refused: Refused, compact: bool) -> PageLine {
    let unreadable = shortcuts.unreadable();
    let (file, used) = match side {
        Level::Project => (&unreadable.project, "global"),
        _ => (&unreadable.global, "default"),
    };
    if let Some(file) = file {
        let text = format!("Cannot read {file}. The {used} keys are used.");
        return PageLine::CannotRead(text.into());
    }
    let usual = |text: String| PageLine::Usual(text.into());
    let fault = |text: String| PageLine::NotUsed(text.into());
    if side != Level::Project {
        return usual(EVERY_PROJECT.to_owned());
    }
    let project = shortcuts.project_name();
    let system = model::system_name(shortcuts.system());
    match refused {
        Refused::Own if compact => fault("Arrived shortcuts are not used.".to_owned()),
        Refused::Own => {
            fault(format!("Shortcuts that arrived in {project} are not used. A change here replaces their file."))
        }
        Refused::Others if compact => fault("Other arrived settings are not used.".to_owned()),
        Refused::Others => {
            fault(format!("Settings that arrived in {project} are not used. Its shortcuts are not among them."))
        }
        Refused::No if compact => usual(format!("Only in {project}, on {system}. Shared in its .side/keys.")),
        Refused::No => usual(format!(
            "Only in {project}, before the global keys. Kept in its .side/keys for everyone who uses the project on \
             {system}."
        )),
    }
}

impl Page {
    /// The other side, or another project: what was made for one that is gone ends here, for nothing of it may reach a
    /// file. The message of the last act stays with its Undo, but for the one of a project that is gone.
    pub(super) fn show_side(&mut self, level: Level, window: &mut Window, cx: &mut Context<Self>) {
        let project = Shortcuts::of(cx).read(cx).project().clone();
        let another = self.project != project;
        self.project = project;
        if another && self.said.as_ref().and_then(|said| said.undo).is_some_and(|undo| undo.level == Level::Project) {
            self.said = None;
        }
        let leaves_project = another && self.side == Level::Project;
        if leaves_project && let Some(dialog) = self.question_dialog.filter(|_| self.is_asking()) {
            window.close_dialog_by_id(dialog, cx);
        }
        if leaves_project || self.side != level {
            self.close_row(window, cx);
        }
        self.side = level;
        self.refresh(cx);
    }

    pub(super) fn keys_changed(&mut self, cx: &mut Context<Self>) {
        let ended = Shortcuts::of(cx).read(cx).ended();
        if self.said.as_ref().and_then(|said| said.undo).is_some_and(|undo| undo.made == ended) {
            self.said = None;
        }
        // Another project: `show_side` follows with the side to show it on, and only then the page is counted anew.
        if *Shortcuts::of(cx).read(cx).project() == self.project {
            self.refresh(cx);
        }
    }
}
