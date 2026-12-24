//! Claude Code's files, read without GPUI: its home folder, the tolerant line reader, the session list,
//! the registry and the session states, the link to a terminal and forgetting a session.

pub mod adapter;
mod base64;
pub mod conversation;
pub mod forget;
pub mod home;
pub mod link;
pub mod os;
pub mod record;
pub mod registry;
pub mod sessions;
pub mod state;
pub mod text;
pub mod threads;
pub mod transcript;

#[cfg(test)]
mod base64_tests;
#[cfg(test)]
mod record_tests;
#[cfg(test)]
mod registry_tests;
