//! The words the window shows about Git.

use crate::{Failed, Status};

pub const BLAME: &str = "Git Blame";
pub const BLAME_LOADING: &str = "Loading Git Blame…";

/// Why a change of an added file cannot be taken back.
pub const NOT_COMMITTED: &str = "the file is not in the last commit";

/// What stands in the place of the authors.
pub fn no_blame(why: Failed) -> &'static str {
    match why {
        Failed::Refused => "No Git history",
        Failed::Stopped => "Git took too long",
    }
}

pub fn status(status: Status) -> &'static str {
    match status {
        Status::Modified => "Modified in Git",
        Status::Added => "Added to Git",
        Status::Deleted => "Deleted in Git",
        Status::Renamed => "Renamed in Git",
        Status::Conflicted => "Git merge conflict",
        Status::Untracked => "Untracked by Git",
        Status::Ignored => "Ignored by Git",
    }
}
