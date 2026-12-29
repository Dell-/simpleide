//! Terminal's behaviour through the window: sessions, panel list, split menu, strip keys, tooltips.

use super::*;

mod process_keys;
mod busy_answer;
mod context_menu;
mod file_links;
#[cfg(all(target_os = "linux", feature = "terminal"))]
mod host_failures;
#[cfg(all(target_os = "linux", feature = "terminal"))]
mod host_gone;
#[cfg(all(target_os = "linux", feature = "terminal"))]
mod host_hangs;
#[cfg(all(target_os = "linux", feature = "terminal"))]
mod host_helper_linux;
#[cfg(all(target_os = "linux", feature = "terminal"))]
mod host_reasons;
#[cfg(all(target_os = "linux", feature = "terminal"))]
mod host_wait;
#[cfg(all(target_os = "linux", feature = "terminal"))]
mod hosted;
#[cfg(all(target_os = "linux", feature = "terminal"))]
mod hosted_private;
#[cfg(all(target_os = "linux", feature = "terminal"))]
mod hosted_world;
#[cfg(all(target_os = "linux", feature = "terminal"))]
mod launch_check;
mod key_acts;
mod panel_list;
mod restart_confirm;
mod shortcuts;
mod split_menu;
mod start_failed;
pub(super) mod starting;
mod starting_routes;
mod strip_keys;
mod terminal_env;
mod terminal_session;
mod tooltips;
