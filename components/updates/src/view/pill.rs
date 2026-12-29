//! The pill: 22 px high, accent, white 12 px text; its target is the pill plus 4 px each side, the bar's
//! full height, and takes the press so the title bar neither drags nor maximises (the kit's controls do the same).

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

/// What the pill looks like: `open` keeps it drawn as pressed while the popover is open, `opacity` is 0.5 while a step
/// runs.
pub(super) struct Look {
    pub(super) label: String,
    pub(super) open: bool,
    pub(super) opacity: f32,
}

/// `bounds` receives the pill's place in the window for the popover to sit under it.
pub(super) fn pill(
    look: Look,
    focus: &FocusHandle,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let Look { label, open, opacity } = look;
    let outline = |id: &'static str| {
        div()
            .id(id)
            .test_support()
            .absolute()
            .top(px(-2.))
            .left(px(-2.))
            .right(px(-2.))
            .bottom(px(-2.))
            .rounded(px(13.))
            .border_1()
            .border_color(rgb(theme::ACCENT))
    };
    div()
        .id("update-pill-target")
        .test_support()
        .h_full()
        .flex_none()
        .flex()
        .items_start()
        .px(px(4.))
        .ml(px(12.))
        .mr(px(8.))
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(
            div()
                .id("update-pill")
                .test_support()
                .track_focus(focus)
                .relative()
                .opacity(opacity)
                .mt(px(4.))
                .h(px(22.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(11.))
                .bg(rgb(if open { theme::PRIMARY_BUTTON_HOVER } else { theme::PRIMARY_BUTTON }))
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(press)
                .hover(|style| style.bg(rgb(theme::PRIMARY_BUTTON_HOVER)))
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(theme::FG_STRONG))
                .whitespace_nowrap()
                .child(label)
                .child(canvas(move |at, _, _| bounds.set(at), |_, _, _, _| {}).absolute().top_0().left_0().size_full())
                .when(theme::focus_visible(focus, window, cx), |pill| pill.child(outline("focus-update-pill"))),
        )
}
