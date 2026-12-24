//! A change of a file that another part asks the user about. It has no `Point`: the part that asks
//! calls the Editor, through the window's value of `Changes` and the window's `OpenFile`.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;

use contract::{App, FileRequest, OpenFile, Opening};

pub struct Change {
    /// The file, absolute. One that is not there is shown as a new one.
    pub path: PathBuf,
    /// The path as the user reads it, such as one inside the open folder.
    pub shown_path: String,
    /// The whole text the file is to have.
    pub text: Arc<str>,
    /// Who asks, as the user reads it.
    pub asker: &'static str,
    /// Called once at most, on the UI thread. Dropped without a call when the tab went with no answer: closed by the
    /// user, with its window, or withdrawn. Whoever asks must not take that for a yes.
    pub answer: Box<dyn FnOnce(Answer)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The user pressed Accept over this text. The one who asked writes the file.
    Accept(Arc<str>),
    Reject,
    /// The user saw nothing: the file is no text, too large to show, or there is no room for a tab.
    NotShown,
}

/// Closes the change's tab, if it is still there and holds no typed edits, with no answer.
pub type Withdraw = Box<dyn FnOnce(&mut App)>;

/// The window's desk for changes: `WindowParts::get` gives it to the part that asks and to the Editor.
#[derive(Default)]
pub struct Changes {
    asked: RefCell<Option<Change>>,
    taken: RefCell<Option<Withdraw>>,
}

impl Changes {
    /// Has the Editor show the change in a tab of its own, which takes no focus. None when no Editor took it: the
    /// change is dropped then. Not to be called while the window is being updated.
    pub fn ask(&self, change: Change, open_file: &OpenFile, cx: &mut App) -> Option<Withdraw> {
        let request = FileRequest { path: change.path.clone(), at: None, opening: Opening::Preview };
        self.asked.replace(Some(change));
        open_file(request, cx);
        self.asked.take();
        self.taken.take()
    }

    /// For the Editor, at each request to open a file: the change the request stands for, if any.
    pub fn take(&self) -> Option<Change> {
        self.asked.take()
    }

    /// For the Editor: it shows the change taken last.
    pub fn show(&self, withdraw: Withdraw) {
        self.taken.replace(Some(withdraw));
    }
}
