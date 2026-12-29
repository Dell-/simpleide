//! The kind strip at the bottom of the work area: one icon per kind, always, with its count.

use std::rc::Rc;

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use layout::{KindId, KindState};

use crate::kinds::Kind;

pub const STRIP_HEIGHT: f32 = 30.;
/// An icon's width: the panel list's left edge is the icon's.
pub const ICON_WIDTH: f32 = 40.;
pub const STRIP_PADDING: f32 = theme::PANEL_CORNER_RADIUS;
const MAX_BADGE: usize = 99;

/// What one kind's icon shows.
pub struct Entry {
    pub kind: Kind,
    pub state: KindState,
    /// The badge's text; none at 0.
    pub badge: Option<String>,
    /// Drawn at half strength: the open folder is gone and the icon would start a terminal.
    pub disabled: bool,
    pub tooltip: String,
    /// Where the keyboard focus rests when nothing in the field can take it.
    pub focus: FocusHandle,
}

/// What a click on a kind's icon does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconClick {
    New,
    Show,
    Focus,
    Hide,
    OpenList,
    Nothing,
}

/// The decision of the icon's click from the kind's state, its number of panels and whether its action is
/// disabled: two or more panels open the list, one or none act directly.
pub fn icon_click(state: KindState, panels: usize, disabled: bool) -> IconClick {
    if panels >= 2 {
        return IconClick::OpenList;
    }
    match (state, disabled) {
        (KindState::Absent | KindState::Hidden, true) => IconClick::Nothing,
        (KindState::Absent, false) => IconClick::New,
        (KindState::Hidden, false) => IconClick::Show,
        (KindState::Shown, _) => IconClick::Focus,
        (KindState::Focused, _) => IconClick::Hide,
    }
}

/// Whether the hover and pressed backgrounds apply: not on the focused entry, not on a disabled one.
pub fn reacts(focused: bool, disabled: bool) -> bool {
    !focused && !disabled
}

/// The badge's text: none for 0, "99+" above 99.
pub fn badge_label(count: usize) -> Option<String> {
    match count {
        0 => None,
        1..=MAX_BADGE => Some(count.to_string()),
        _ => Some(format!("{MAX_BADGE}+")),
    }
}

/// The icon an arrow key moves the focus to: Left / Right between the icons, stopping at the ends.
pub fn arrow_target(key: &str, index: usize, count: usize) -> Option<usize> {
    match key {
        "left" => index.checked_sub(1),
        "right" => (index + 1 < count).then_some(index + 1),
        _ => None,
    }
}

/// The element id of a kind's icon.
pub fn icon_id(kind: &Kind) -> String {
    format!("kind-{}", kind.key)
}

/// What a click on a kind's icon calls.
/// The point where the click's press landed comes with it: a pointer that moved between press and release is still
/// the same click.
pub type OnClick = Rc<dyn Fn(KindId, Option<Point<Pixels>>, &mut Window, &mut App)>;

pub fn view(
    entries: Vec<Entry>,
    on_click: &OnClick,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let stops: Rc<[FocusHandle]> = entries.iter().map(|entry| entry.focus.clone()).collect();
    h_flex()
        .h(px(STRIP_HEIGHT))
        .flex_none()
        .px(px(STRIP_PADDING))
        .bg(rgb(theme::BG_CHROME))
        .rounded_bl(px(theme::PANEL_CORNER_RADIUS))
        .rounded_br(px(theme::PANEL_CORNER_RADIUS))
        .border_t_1()
        .border_color(rgb(theme::BORDER))
        .children(
            entries
                .into_iter()
                .enumerate()
                .map(|(index, entry)| icon(entry, index, stops.clone(), window, cx, on_click.clone())),
        )
}

fn icon(
    entry: Entry,
    index: usize,
    stops: Rc<[FocusHandle]>,
    window: &Window,
    cx: &App,
    on_click: OnClick,
) -> impl IntoElement + use<> {
    let Entry { kind, state, badge, disabled, tooltip, focus } = entry;
    let focused = state == KindState::Focused;
    let lit = matches!(state, KindState::Focused | KindState::Shown);
    let top_edge = match state {
        KindState::Focused => Some(theme::ACCENT),
        KindState::Shown => Some(theme::FG_MUTED),
        KindState::Hidden | KindState::Absent => None,
    };
    let kind_id = kind.id;
    let outlined = theme::focus_visible(&focus, window, cx);
    div()
        .id(icon_id(&kind))
        .test_support()
        .track_focus(&focus)
        .on_key_down(move |event, window, cx| {
            let Some(target) = arrow_target(&event.keystroke.key, index, stops.len()) else { return };
            stops[target].focus(window, cx);
        })
        // A click must not move the focus to the icon: it is only where the focus rests when nothing else can take it.
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .relative()
        .flex_none()
        .w(px(ICON_WIDTH))
        .h(px(29.))
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(if focused { theme::BG_MAIN } else { theme::BG_CHROME }))
        .when(reacts(focused, disabled), |entry| {
            entry
                .hover(|style| style.bg(rgba(theme::TOOLBAR_HOVER)))
                .active(|style| style.bg(rgba(theme::TOOLBAR_ACTIVE)))
        })
        .when(disabled, |entry| entry.opacity(0.5))
        .when_some(top_edge, |entry, colour| {
            entry.child(div().absolute().top_0().left_0().right_0().h(px(2.)).bg(rgb(colour)))
        })
        .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
        .child(Icon::new(kind.icon).with_size(px(20.)).text_color(rgb(if lit {
            theme::ICON
        } else {
            theme::ICON_INACTIVE
        })))
        .when(outlined, |entry| entry.child(theme::focus_outline(format!("focus-{}", icon_id(&kind)))))
        .when_some(badge, |entry, label| {
            entry.child(
                div()
                    .id("kind-badge")
                    .test_support()
                    .absolute()
                    .top(px(13.))
                    .right(px(3.))
                    .h(px(14.))
                    .min_w(px(14.))
                    .px(px(3.))
                    .rounded(px(7.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgb(theme::BADGE_BG))
                    .text_color(rgb(theme::BADGE_FG))
                    .text_size(px(10.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(label),
            )
        })
        .on_click(move |event, window, cx| {
            let pressed = match event {
                ClickEvent::Mouse(click) => Some(click.down.position),
                _ => None,
            };
            on_click(kind_id, pressed, window, cx)
        })
}
