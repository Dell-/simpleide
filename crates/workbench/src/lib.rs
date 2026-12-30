//! The window's rules without GPUI: the open folder, what an open request does, user messages.

pub mod arrived_text;
pub mod close_text;
pub mod command_line;
pub mod components_file;
pub mod kind_text;
mod folder;
mod keyvalue;
mod label;
pub mod level_file;
mod notices;
mod os;
pub mod places;
pub mod private_file;
pub mod project_list;
pub mod project_notices;
pub mod project_text;
pub mod recent;
pub mod record;
pub mod shortcuts;
pub mod side;
pub mod signed;
#[cfg(test)]
mod signed_tests;
#[cfg(test)]
mod test_limits;
pub mod window_layout;

pub use command_line::CommandLine;
pub use folder::{Folder, FolderError, FolderErrorKind, OpenDecision, check_folder, resolve_cli_argument};
pub use label::{LONGEST_LABEL, label_of};
pub use os::{home_to_shorten, set_mode};
pub use notices::{Answer, DrawnFolder, FolderRows, LeftRow, Question, Returns};
pub use notices::{NotBuilt, NotHere, REPORT, TERMINAL_NOT_BUILT, not_built_here, not_here};
pub use notices::{
    HostFault, Notice, Notices, RecentChoice, RuntimeFault, HostLaunchFault, TerminalStartFault, TERMINAL_CANNOT_RUN, TitleBarText,
    display_path, folder_dialog_reason, no_folder_sentence, path_in, host_cannot_run,
};
