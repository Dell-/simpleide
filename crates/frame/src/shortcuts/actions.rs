//! The window's actions: the rows name them and `window/acts` carries them out.

use contract::shortcuts::WindowAct;
use gpui_kit::*;

actions!(
    window,
    [Quit, OpenProject, OpenFolder, CloseTab, NextTab, PreviousTab, SplitRight, Minimize, Hide, HideOthers, FullScreen]
);

#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = window, no_json)]
pub(crate) struct Carry(pub WindowAct);
