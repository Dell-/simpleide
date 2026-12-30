//! What the window draws beside the work area: the side bar's frame, the folder-gone panel and the no-folder screen.

use std::path::Path;

use contract::points::NoFolderPhrase;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::FocusableExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, IconName, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use workbench::{display_path, no_folder_sentence};

use super::side_line::SIDEBAR_GAP;
use super::{AppWindow, OPEN_PROJECT, SETTINGS};
use crate::settings;

impl AppWindow {
    pub(super) fn side_bar(&self, content: impl IntoElement) -> impl IntoElement {
        let name = self.folder.path().and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned());
        v_flex()
            .w(px(self.side_width))
            .flex_none()
            .h_full()
            .pl(px(theme::PANEL_EDGE_INSET))
            .pb(px(theme::PANEL_EDGE_INSET))
            .pr(px(SIDEBAR_GAP))
            .bg(rgb(theme::BG_WINDOW_BAR))
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .rounded(px(theme::PANEL_CORNER_RADIUS))
                    .bg(rgb(theme::BG_CHROME))
                    .child(
                        h_flex()
                            // The part's element may lie over the whole header while it asks for something.
                            .relative()
                            .h(px(40.))
                            .flex_none()
                            .px(px(theme::SIDEBAR_CONTENT_INSET))
                            .justify_between()
                            .child(
                                div()
                                    .id("header-name")
                                    .test_support()
                                    .min_w_0()
                                    .truncate()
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
                    .child(div().flex_1().min_h_0().child(content)),
            )
    }

    /// "Is the side bar drawn?"
    pub(super) fn side_bar_drawn(&self) -> bool {
        self.folder.is_gone() || self.side.is_some() || self.side_pending
    }

    /// What Settings needs of this window.
    pub(crate) fn under_settings(&self, cx: &Context<Self>) -> settings::Over {
        let own_restart = self.own_restart.clone();
        settings::Over::new(cx.weak_entity(), &self.parts, &self.ports, &self.registry, own_restart)
    }

    /// The gear at the title bar's left end, in every state of the window.
    pub(super) fn settings_button(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let button = outlined_button(
            "settings-gear",
            &self.open_focus.settings,
            Button::new("settings-gear")
                .ghost()
                .icon(Icon::new(Lucide::Settings).size(px(16.)))
                .tooltip(SETTINGS)
                .when(settings::is_open(window, cx), |button| button.bg(rgba(theme::TOOLBAR_ACTIVE)))
                .on_click(cx.listener(|this, _, window, cx| settings::open(this.under_settings(cx), window, cx)))
                .w(px(28.))
                .h(px(22.)),
            theme::OUTLINE_INSIDE,
            window,
            cx,
        );
        in_title_bar().child(button)
    }

    /// Open Project… beside the gear, where an app's File menu stands; the no-folder screen has its own.
    pub(super) fn project_button(&self, window: &Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        self.folder.path()?;
        let button = outlined_button(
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
            in_title_bar().child(button).child(
                canvas(move |bounds, _, _| at.set(bounds), |_, _, _, _| {}).absolute().top_0().left_0().size_full(),
            ),
        )
    }

    /// The tree is replaced by the reason and the way out.
    pub(super) fn gone(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let path = self.folder.path().map(|p| display_path(p, self.home.as_deref())).unwrap_or_default();
        v_flex()
            .px(px(theme::SIDEBAR_CONTENT_INSET))
            .pt(px(12.))
            .gap(px(8.))
            .child(h_flex().gap(px(8.)).child(IconName::TriangleAlert).child("Folder not found"))
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(rgb(theme::FG_MUTED))
                    .child(format!("{path} was deleted or renamed outside simple-ide. The terminals keep running.")),
            )
            .child(outlined_button(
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
            .child(outlined_button(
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

/// A button with our focus outline (`inset` from its edge) instead of the kit's ring.
pub(crate) fn outlined_button(
    id: &'static str,
    focus: &FocusHandle,
    button: Button,
    inset: Pixels,
    window: &Window,
    cx: &App,
) -> Div {
    div()
        .relative()
        .child(button.focus_ring(false).track_focus(focus))
        .when(theme::focus_visible(focus, window, cx), |wrapper| {
            wrapper.child(theme::focus_outline_at(format!("focus-{id}"), inset))
        })
}

/// The place of a button in the title bar: the bar would take the press for a drag, and the focus would leave the
/// place it has to come back to.
fn in_title_bar() -> Div {
    div().relative().flex_none().on_mouse_down(MouseButton::Left, |_, window, cx| {
        window.prevent_default();
        cx.stop_propagation();
    })
}
