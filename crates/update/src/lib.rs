//! Updates from a local folder, which GitHub releases also reach: version, build manifest, install layout, scan, state
//! and the install and restart sequences. Std only, no GPUI; it makes no sentence for the user.

mod install;
mod install_build;
mod manifest;
mod os;
mod release;
mod release_page;
mod restart;
mod restart_file;
mod scan;
mod state;
mod undo;
pub mod text;
mod version;

/// The time an install may take: the window's bound of it, and the bound of one `--version` call of a put-back.
pub const STEP_LIMIT: std::time::Duration = std::time::Duration::from_secs(10);

/// How often the install and restart steps look at the child they wait for.
pub(crate) const POLL: std::time::Duration = std::time::Duration::from_millis(50);

pub use install::{Install, RunningCopy, is_developers_build, is_homebrew, lasting_path};
pub use install_build::{InstallError, install_build};
pub use manifest::{Helper, Manifest, ManifestError, helper_version_line, is_helper_name};
pub use os::{build_helpers, has_installer, program_file, start_detached, start_with_input};
pub use release::{download_from_github, fetch_release, release_manifest_name};
pub use release_page::{Release, latest_release, new_issue_page};
pub use restart::{PutBack, RestartCause, RestartError, restart};
pub use restart_file::RestartRequest;
pub use scan::{Build, Scan, ScanProblem, Stamp, scan, updates_manifest_name};
pub use state::{Change, UpdateState, Updates};
pub use version::{Version, parse_version_line, version_line};
