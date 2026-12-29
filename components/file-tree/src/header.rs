//! The buttons in the side bar's header: the eye that shows the hidden entries, and the one that takes the user to the row
//! of the file the Editor shows.

use contract::WindowParts;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::FocusableExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Icon, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::TreeWindow;
use crate::tree_view::{SHOW, TreeView};

const TOOLTIP: &str = "Show Open File in Tree";
const NO_FILE: &str = "Show Open File in Tree: no file of this folder is on screen";

const HIDE: &str = "Hide Hidden Files";
const NOTHING_HIDDEN: &str = "Show Hidden Files\nNothing is hidden in the folders shown.";

struct Header {
    tree: WeakEntity<TreeView>,
    eye: FocusHandle,
    crosshair: FocusHandle,
}

/// The `SideHeaderElement` contribution; the frame asks for it after the tree.
pub(crate) fn element(parts: &WindowParts, cx: &mut App) -> AnyView {
    let tree = parts.get::<TreeWindow>().tree.borrow().clone();
    cx.new(|cx| {
        if let Some(tree) = tree.as_ref().and_then(WeakEntity::upgrade) {
            cx.observe(&tree, |_, _, cx| cx.notify()).detach();
        }
        Header {
            tree: tree.unwrap_or_else(WeakEntity::new_invalid),
            eye: cx.focus_handle().tab_stop(true),
            crosshair: cx.focus_handle().tab_stop(true),
        }
    })
    .into()
}

/// The look both buttons share, with the outline while the keyboard is on it.
fn place(button: Button, focus: &FocusHandle, outline: &'static str, window: &Window, cx: &App) -> Div {
    let button = button.w(px(28.)).h(px(28.)).rounded(px(5.)).focus_ring(false).track_focus(focus);
    div()
        .relative()
        .child(button)
        .when(theme::focus_visible(focus, window, cx), |d| d.child(theme::focus_outline(outline)))
}

impl Render for Header {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (ready, shows, any) = self.tree.upgrade().map_or((false, false, false), |tree| {
            let tree = tree.read(cx);
            (tree.can_locate(), tree.shows_hidden(), tree.anything_hidden())
        });
        let tree = self.tree.clone();
        // The icon is the state, the tooltip the act.
        let eye = Button::new("toggle-hidden")
            .ghost()
            .icon(Icon::new(if shows { Lucide::Eye } else { Lucide::EyeOff }))
            .tooltip(match (shows, any) {
                (true, _) => HIDE,
                (false, true) => SHOW,
                (false, false) => NOTHING_HIDDEN,
            })
            .accessibility_label(SHOW)
            .toggled(shows)
            .when(shows, |button| button.bg(rgba(theme::TOOLBAR_ACTIVE)).text_color(rgb(theme::FG_STRONG)))
            .on_click(move |_, _, cx| {
                let _ = tree.update(cx, |tree, cx| tree.toggle_hidden(cx));
            });
        let tree = self.tree.clone();
        let crosshair = Button::new("locate-file")
            .ghost()
            .icon(Icon::new(Lucide::Crosshair))
            .tooltip(if ready { TOOLTIP } else { NO_FILE })
            .disabled(!ready)
            .on_click(move |_, window, cx| {
                let _ = tree.update(cx, |tree, cx| tree.locate(window, cx));
            });
        h_flex()
            .flex_none()
            .gap(px(4.))
            .child(place(eye, &self.eye, "focus-toggle-hidden", window, cx))
            .child(place(crosshair, &self.crosshair, "focus-locate-file", window, cx))
    }
}
