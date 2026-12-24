//! The button in the side bar's header that takes the user to the row of the file the Editor shows.

use contract::WindowParts;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::FocusableExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Icon};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::TreeWindow;
use crate::tree_view::TreeView;

const TOOLTIP: &str = "Show Open File in Tree";
const NO_FILE: &str = "Show Open File in Tree: no file of this folder is on screen";

struct Locate {
    tree: WeakEntity<TreeView>,
    focus: FocusHandle,
}

/// The `SideHeaderElement` contribution; the frame asks for it after the tree.
pub(crate) fn element(parts: &WindowParts, cx: &mut App) -> AnyView {
    let tree = parts.get::<TreeWindow>().tree.borrow().clone();
    cx.new(|cx| {
        if let Some(tree) = tree.as_ref().and_then(WeakEntity::upgrade) {
            cx.observe(&tree, |_, _, cx| cx.notify()).detach();
        }
        Locate { tree: tree.unwrap_or_else(WeakEntity::new_invalid), focus: cx.focus_handle().tab_stop(true) }
    })
    .into()
}

impl Render for Locate {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ready = self.tree.upgrade().is_some_and(|tree| tree.read(cx).can_locate());
        let tree = self.tree.clone();
        let button = Button::new("locate-file")
            .ghost()
            .icon(Icon::new(Lucide::Crosshair))
            .tooltip(if ready { TOOLTIP } else { NO_FILE })
            .disabled(!ready)
            .on_click(move |_, window, cx| {
                let _ = tree.update(cx, |tree, cx| tree.locate(window, cx));
            })
            .w(px(28.))
            .h(px(28.))
            .rounded(px(5.))
            .focus_ring(false)
            .track_focus(&self.focus);
        div().relative().child(button).when(ready && theme::focus_visible(&self.focus, window, cx), |d| {
            d.child(theme::focus_outline("focus-locate-file"))
        })
    }
}
