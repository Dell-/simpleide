//! The screen of a window without a folder.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::h_flex;
use gpui_kit::*;

use super::{AppWindow, outlined_button};
use crate::project_list::{FIELD_HEIGHT, ProjectList};

/// The widest column of the list screen and its margin to the window's sides.
const COLUMN: f32 = 560.;
const SIDE_MARGIN: f32 = 24.;
/// The title bar's height: the screen's own coordinates start under it.
const TITLE_BAR: f32 = 30.;
const OPEN_WIDTH: f32 = 160.;
const GAP: f32 = 12.;
/// The list never reaches lower than this far from the window's bottom edge, the hint in between.
const HINT_FROM_BOTTOM: f32 = 65.;
const HINT_GAP: f32 = 16.;

/// The list column's width in a window `width` wide.
pub(crate) fn column_width(width: f32) -> f32 {
    COLUMN.min(width - 2. * SIDE_MARGIN)
}

/// The height of the list box for `wanted` rows' height in a window of `size`: it ends above the hint.
pub(crate) fn list_height(size: Size<Pixels>, wanted: f32) -> f32 {
    let height = f32::from(size.height);
    let list_y = TITLE_BAR + height / 10. + FIELD_HEIGHT + GAP;
    wanted.min(height - HINT_FROM_BOTTOM - GAP - list_y)
}

impl AppWindow {
    /// The screen of a window without a folder: the recent list when there is one, else the empty screen.
    pub(super) fn no_folder(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if self.projects.read(cx).has_projects(cx) {
            self.list_screen(window, cx).into_any_element()
        } else {
            self.empty_screen(window, cx).into_any_element()
        }
    }

    fn open_primary(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        outlined_button(
            "open-folder-primary",
            &self.open_focus.primary,
            Button::new("open-folder-primary").primary().label("Open Folder…").h(px(32.)).min_w(px(OPEN_WIDTH)).on_click(cx.listener(|this, _, window, cx| this.open_dialog(window, cx))),
            // The accent ring would vanish inside the accent fill.
            theme::OUTLINE_OUTSIDE,
            window,
            cx,
        )
    }

    pub(super) fn hint() -> impl IntoElement {
        div()
            .id("start-hint")
            .test_support()
            .text_size(px(13.))
            .text_color(rgb(theme::FG_MUTED))
            .child("From a terminal: simple-ide <folder>")
    }

    /// The field and Open Folder… on one row, the list under them, the hint under that. Every part has its
    /// own place by the window's size, so Open Folder… never moves with the list.
    fn list_screen(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size = window.viewport_size();
        let (width, height) = (f32::from(size.width), f32::from(size.height));
        let column = column_width(width);
        let left = (width - column) / 2.;
        let row_top = height / 10.;
        let list_top = row_top + FIELD_HEIGHT + GAP;
        let list = self.projects.read(cx);
        // The window's own y of the list's top, then the height it may have above the hint.
        let list_y = TITLE_BAR + list_top;
        let list_height = list_height(size, list.wanted_height());
        let hint_y = (list_y + list_height + HINT_GAP).min(height - HINT_FROM_BOTTOM);
        let field = ProjectList::field(&self.projects, window, cx);
        div()
            .relative()
            .size_full()
            .child(
                h_flex()
                    .absolute()
                    .top(px(row_top))
                    .left(px(left))
                    .w(px(column))
                    .gap(px(GAP))
                    .child(field)
                    .child(div().flex_none().w(px(OPEN_WIDTH)).child(self.open_primary(window, cx))),
            )
            .child(
                div()
                    .absolute()
                    .top(px(list_top))
                    .left(px(left))
                    .w(px(column))
                    .child(ProjectList::rows(&self.projects, list_height, window, cx)),
            )
            .child(
                div().absolute().top(px(hint_y - TITLE_BAR)).left(px(left)).child(Self::hint()),
            )
    }
}
