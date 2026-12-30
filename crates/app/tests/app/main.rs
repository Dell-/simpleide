//! The window headless: one test target, split by area into the modules below; `support` holds the fixture.

#![allow(clippy::result_large_err)]

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use file_tree_component::test_support::TreeView;
use gpui_kit::base::Root;
use gpui_kit::test::{ClickOptions, TestWindowExt};
use gpui_kit::{
    AppContext, ClipboardItem, ElementId, Entity, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, MouseButton,
    ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext, WindowHandle, point, px, size,
};
use component_set::Choices;
use layout::KindState;
use ::frame::test_support::{hang_saved_choices, AppWindow, ListRow, PanelSummary, ProjectsSetup, StartInstance, WindowSetup};
use terminal_component::test_support::{TerminalTab, TerminalView};

mod components;
mod conformance;
mod frame;
mod menu;
mod scratch_env;
mod temp_home;
mod warnings;

use self::frame::*;
