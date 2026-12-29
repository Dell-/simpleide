//! The pieces of look that the component's pages of Settings share.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::{FocusableExt as _, Scrollbar, ScrollbarMode};
use gpui_kit::component::Icon;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

/// Under it a page takes its narrow form.
pub(crate) const NARROW: Pixels = px(800.);

pub(crate) const NO_MATCH: &str = "No setting matches the search.";

pub(crate) fn no_match() -> AnyElement {
    let said = div().id("settings-not-found").role(Role::Label).aria_label(NO_MATCH).child(NO_MATCH).test_support();
    muted(said).pt(px(60.)).flex().justify_center().into_any_element()
}

pub(crate) fn muted(text: impl IntoElement) -> Div {
    div().text_color(rgb(theme::FG_MUTED)).child(text)
}

/// With our focus outline instead of the kit's ring.
pub(crate) fn outlined(focus: &FocusHandle, button: Button, window: &Window, cx: &App) -> Div {
    div().relative().flex_none().child(button.focus_ring(false).track_focus(focus)).when(
        theme::focus_visible(focus, window, cx),
        |place| place.child(theme::focus_outline_at("page-button-focus", theme::OUTLINE_OUTSIDE)),
    )
}

/// Beside what differs from where it comes from.
pub(crate) fn changed_bar() -> Div {
    div().absolute().left(px(-10.)).top(px(4.)).bottom(px(4.)).w(px(3.)).bg(rgb(theme::ACCENT))
}

pub(crate) fn icon_button(
    id: SharedString,
    icon: Lucide,
    words: String,
    focus: &FocusHandle,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    window: &Window,
    cx: &App,
) -> Div {
    let button = Button::new(id)
        .ghost()
        .icon(Icon::new(icon).size(px(14.)).text_color(rgb(theme::FG_MUTED)))
        .accessibility_label(words.clone())
        .tooltip(words)
        .w(px(28.))
        .h(px(28.))
        .on_click(on_click);
    outlined(focus, button, window, cx)
}

pub(crate) fn scrolled(
    id: &'static str,
    scroll: &ScrollHandle,
    children: Vec<AnyElement>,
    window: &Window,
) -> Div {
    let pad = px(if window.viewport_size().width < NARROW { 14. } else { 20. });
    let rows = div()
        .id(id)
        .test_support()
        .size_full()
        .overflow_y_scroll()
        .track_scroll(scroll)
        .px(pad)
        .pb(px(16.))
        .children(children);
    let slider = Scrollbar::vertical(scroll)
        .mode(ScrollbarMode::Always)
        .viewport_from_layout()
        .styles(theme::slider_styles);
    div()
        .relative()
        .size_full()
        .text_size(px(13.))
        .line_height(px(19.))
        .text_color(rgb(theme::FG))
        .child(rows)
        .child(div().absolute().top_0().bottom_0().right_0().w(px(theme::SLIDER_WIDTH)).child(slider))
}
