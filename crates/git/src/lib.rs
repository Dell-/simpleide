//! Git for the parts of the window that show it: the state of a folder's files, the committed version of a file and who
//! changed its lines. The one place that runs `git` (AR-31). Every function here starts a program and blocks: call it off
//! the UI thread. A folder without Git answers "nothing", never an error.

mod blame;
mod command;
mod head;
mod os;
mod status;
pub mod text;

pub use blame::{Attribution, BlameSpan, blame, blame_revision};
pub use command::Failed;
pub use head::FileHead;
pub use status::{Status, Statuses};

#[cfg(test)]
#[path = "git_tests.rs"]
mod tests;
