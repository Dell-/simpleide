//! What the window draws beside the work area: the side bar's frame, the folder-gone panel and the no-folder screen.

use std::path::Path;

use contract::points::NoFolderPhrase;
use gpui_kit::base::FocusableExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{IconName, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use workbench::{display_path, no_folder_sentence};

use super::{AppWindow, OPEN_PROJECT};

impl AppWindow {
    pub(super) fn side_bar(&self, content: impl IntoElement) -> impl IntoElement {
        let name = self.folder.path().and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned());
        v_flex()
            .w(px(self.side_width))
            .flex_none()
            .h_full()
            .bg(rgb(theme::BG_CHROME))
            .border_r_1()
            .border_color(rgb(theme::BORDER))
            .child(
                h_flex()
                    .h(px(35.))
                    .flex_none()
                    .px(px(20.))
                    .justify_between()
                    .child(
                        div()
                            .id("header-name")
                            .test_support()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .tooltip({
                                let path = self.folder_path_text();
                                move |window, cx| Tooltip::new(path.clone()).build(window, cx)
                            })
                            .when(self.folder.is_gone(), |d| d.text_color(rgb(theme::FG_MUTED)))
                            .child(name.unwrap_or_default()),
                    )
                    .children(self.side_button.clone()),
            )
            .child(div().flex_1().min_h_0().child(content))
    }

    /// "Is the side bar drawn?"
    pub(super) fn side_bar_drawn(&self) -> bool {
        self.folder.is_gone() || self.side.is_some()
    }

    /// Open Project… at the title bar's left end, where an app's File menu stands; the no-folder screen has its own.
    pub(super) fn project_button(&self, window: &Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        self.folder.path()?;
        let button = self.open_button(
            "open-project",
            &self.open_focus.project,
            Button::new("open-project")
                .ghost()
                .icon(IconName::FolderOpen)
                .tooltip(OPEN_PROJECT)
                .when(self.popup.is_some(), |button| button.bg(rgba(theme::TOOLBAR_ACTIVE)))
                .on_click(cx.listener(|this, _, window, cx| this.open_popup(window, cx)))
                .w(px(28.))
                .h(px(22.)),
            theme::OUTLINE_INSIDE,
            window,
            cx,
        );
        let at = self.project_at.clone();
        Some(
            div()
                .relative()
                .flex_none()
                // The title bar would take the press for a drag.
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .child(button)
                .child(canvas(move |bounds, _, _| at.set(bounds), |_, _, _, _| {}).absolute().top_0().left_0().size_full()),
        )
    }

    /// An Open Folder button with our focus outline (`inset` from its edge) instead of the kit's ring.
    pub(super) fn open_button(
        &self,
        id: &'static str,
        focus: &FocusHandle,
        button: Button,
        inset: Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        div()
            .relative()
            .child(button.focus_ring(false).track_focus(focus))
            .when(theme::focus_visible(focus, window, cx), |wrapper| {
                wrapper.child(theme::focus_outline_at(format!("focus-{id}"), inset))
            })
    }

    /// The tree is replaced by the reason and the way out.
    pub(super) fn gone(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let path = self.folder.path().map(|p| display_path(p, self.home.as_deref())).unwrap_or_default();
        v_flex()
            .px(px(20.))
            .pt(px(12.))
            .gap(px(8.))
            .child(h_flex().gap(px(8.)).child(IconName::TriangleAlert).child("Folder not found"))
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(rgb(theme::FG_MUTED))
                    .child(format!("{path} was deleted or renamed outside simple-ide. The terminals keep running.")),
            )
            .child(self.open_button(
                "open-folder-gone",
                &self.open_focus.gone,
                Button::new("open-folder-gone").secondary().label("Open Folder…").h(px(28.)).on_click(cx.listener(|this, _, window, cx| this.open_dialog(window, cx))),
                theme::OUTLINE_INSIDE,
                window,
                cx,
            ))
    }

    /// The sentence of the no-folder screen: the phrases of the started components.
    pub fn no_folder_sentence(&self) -> String {
        no_folder_sentence(self.registry.of::<NoFolderPhrase>())
    }

    pub(super) fn empty_screen(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .child(div().text_size(px(20.)).child("No folder is open"))
            .child(div().text_size(px(13.)).text_color(rgb(theme::FG_MUTED)).child(self.no_folder_sentence()))
            .child(self.open_button(
                "open-folder-primary",
                &self.open_focus.primary,
                Button::new("open-folder-primary")
                    .primary()
                    .label("Open Folder…")
                    .h(px(32.))
                    .min_w(px(160.))
                    .on_click(cx.listener(|this, _, window, cx| this.open_dialog(window, cx))),
                // The accent ring would vanish inside the accent fill.
                theme::OUTLINE_OUTSIDE,
                window,
                cx,
            ))
            .child(Self::hint())
    }
}
