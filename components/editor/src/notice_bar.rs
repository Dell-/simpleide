//! The bar under the tab strip that says one fact about the open file: why it is locked, that it was deleted, or that
//! it is compared with the disk's version.

use std::ops::Range;

use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::label::Label;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::*;

/// The least room for the text beside the buttons; with less they take a second row.
const LEAST_TEXT: f32 = 64.;

pub(crate) fn notice_bar(
    (icon, icon_color): (IconName, u32),
    lead: String,
    rest: &str,
    buttons: Option<AnyElement>,
) -> impl IntoElement {
    let words = one_line("notice-text", format!("{lead} {rest}").into(), vec![(0..lead.len(), lead_style())]);
    let fact = div()
        .flex()
        .flex_1()
        .items_center()
        .h(px(36.))
        // With the bar's own padding the icon stands at 12 px.
        .ml(px(4.))
        .min_w(px(16. + 8. + LEAST_TEXT))
        .gap(px(8.))
        .child(Icon::new(icon).size(px(16.)).text_color(rgb(icon_color)))
        .child(div().flex_1().min_w_0().child(words));
    div()
        .id("notice-bar")
        .test_support()
        .flex()
        .flex_wrap()
        .flex_none()
        .items_center()
        .min_h(px(36.))
        .px(px(8.))
        .gap_x(px(8.))
        .bg(rgb(theme::LIST_ACTIVE))
        .text_size(px(13.))
        .text_color(rgb(theme::NOTICE_MUTED))
        .child(fact)
        .children(buttons.map(|buttons| div().flex().flex_none().items_center().h(px(36.)).ml_auto().child(buttons)))
}

pub(crate) fn lead_style() -> HighlightStyle {
    HighlightStyle {
        color: Some(rgb(theme::FG_STRONG).into()),
        font_weight: Some(FontWeight::BOLD),
        ..Default::default()
    }
}

/// `text` in one line, cut with "…" where its room ends; a cut text is whole in its tooltip.
pub(crate) fn one_line(
    id: impl Into<ElementId>,
    text: SharedString,
    highlights: Vec<(Range<usize>, HighlightStyle)>,
) -> impl IntoElement {
    let drawn = StyledText::new(text.clone()).with_highlights(highlights);
    let layout = drawn.layout().clone();
    let words = InteractiveText::new("words", drawn).tooltip(move |_, window, cx| {
        let whole = text.clone();
        (layout.text() != text.as_ref())
            .then(|| Tooltip::element(move |_, _| Label::new(whole.clone())).build(window, cx))
    });
    div().id(id).test_support().overflow_hidden().text_ellipsis().whitespace_nowrap().child(words)
}

/// The loading bar at the panel's top edge, over what the tab shows: it moves nothing. Its parent is `relative`.
pub(crate) fn loading_at_the_top(id: &'static str) -> impl IntoElement {
    // Out of the frame's inset, as `to_the_edges`.
    div().id(id).test_support().absolute().top(px(-4.)).left(px(-8.)).right_0().child(theme::loading_bar())
}

/// The frame insets a tab's view by the terminal's padding; a bar and the compare view reach the panel's edges.
pub(crate) fn to_the_edges(view: Div) -> Div {
    view.ml(px(-8.)).mt(px(-4.))
}
