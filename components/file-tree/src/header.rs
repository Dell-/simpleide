//! The buttons in the side bar's header: the eye that shows the hidden entries, and the one that takes the user to the row
//! of the file the Editor shows.

use contract::WindowParts;
use contract::settings::SettingsLevel;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::FocusableExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tooltip::Tooltip;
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
    done: FocusHandle,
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
            done: cx.focus_handle().tab_stop(true),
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

impl Header {
    /// Over the folder's name and the buttons while the tree is a picker.
    fn picker(&self, level: SettingsLevel, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let whole = match level {
            SettingsLevel::Global => "What you click is hidden, or shown again, in every project",
            SettingsLevel::Project => "What you click is hidden, or shown again, in this project",
        };
        let done = Button::new("pick-done")
            .primary()
            .label("Done")
            .h(px(28.))
            .focus_ring(false)
            .track_focus(&self.done)
            .on_click(cx.listener(|this, _, _, cx| this.end_pick(cx)));
        let outline = theme::focus_visible(&self.done, window, cx)
            .then(|| theme::focus_outline_at("focus-pick-done", theme::OUTLINE_OUTSIDE));
        let words = div()
            .id("pick-words")
            .test_support()
            .min_w_0()
            .truncate()
            .text_size(px(13.))
            .child("Click what to hide")
            .tooltip(move |window, cx| Tooltip::new(whole).build(window, cx));
        h_flex()
            .id("pick-header")
            .test_support()
            .occlude()
            .absolute()
            .inset_0()
            .px(px(theme::SIDEBAR_CONTENT_INSET))
            .gap(px(8.))
            .justify_between()
            .rounded_t(px(theme::PANEL_CORNER_RADIUS))
            .bg(rgb(theme::BG_CHROME))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.end_pick(cx);
                }
            }))
            .child(words)
            .child(div().relative().flex_none().child(done).children(outline))
            .into_any_element()
    }

    fn end_pick(&self, cx: &mut Context<Self>) {
        let _ = self.tree.update(cx, |tree, cx| tree.end_pick(cx));
    }
}

impl Render for Header {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(level) = self.tree.upgrade().and_then(|tree| tree.read(cx).picks()) {
            return self.picker(level, window, cx);
        }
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
            .into_any_element()
    }
}
