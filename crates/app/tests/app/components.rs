//! Per component: what a component does through the window; the frame's own tests are under `frame`.

use super::*;

pub(crate) mod agent_tools;
mod claude_ide;
pub(crate) mod editor;
mod file_tree;
mod git;
mod terminal;
pub(crate) mod updates;
