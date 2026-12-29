//! The page drawn: the column heads, which stay, and under them the groups and their rows, which scroll.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::{Scrollbar, ScrollbarMode};
use gpui_kit::component::Icon;
use gpui_kit::component::button::Button;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use workbench::shortcuts::Key;

use super::super::{caps, chosen, is_compact, is_narrow, page_pad};
use super::Page;
use super::model::{self, Cell, Entry, Group};
use super::super::controls::unless;
use super::search;
use super::side;
use crate::window::outlined_button;

pub(super) const ACTION: &str = "Action";
pub(super) const KEYS: &str = "Keys";
const FIXED_TOOLTIP: &str = "This key cannot be changed.";
const OPENS: &str = "settings-opens";

/// The name's column and the keys' column, alike in the heads, in the rows and in an open row. In a wide window they
/// share the width.
pub(super) fn columns(name: impl IntoElement, keys: impl IntoElement, narrow: bool) -> Div {
    let name = div().id("settings-name").flex_1().min_w_0().child(name).test_support();
    let keys = div()
        .id("settings-cell")
        .flex()
        .flex_col()
        .child(keys)
        .map(|column| if narrow { column.w(px(204.)).flex_none() } else { column.flex_1().min_w(px(268.)) })
        .test_support();
    div().flex().gap(px(16.)).child(name).child(keys)
}

pub(super) fn muted(text: impl IntoElement) -> Div {
    div().text_color(rgb(theme::FG_MUTED)).child(text)
}

pub(super) fn named(entry: &Entry) -> Div {
    div().child(entry.row.name).children(entry.grey.iter().map(|line| muted(line.clone())))
}

/// With Reset All when the controls' row has no room for it. A narrow window has no head over the keys.
pub(super) fn heads(page: &Page, window: &Window, cx: &mut Context<Page>) -> impl IntoElement + use<> {
    let narrow = is_narrow(window);
    let reset_all = is_compact(window).then(|| reset_all_button(page, window, cx));
    let head = |word| div().font_weight(FontWeight::SEMIBOLD).child(word);
    let word = (!narrow).then(|| div().flex_1().child(head(KEYS).id("settings-keys-word").test_support()));
    // From the right end: in a narrow window the button is a little wider than the column.
    let keys = h_flex().justify_end().children(word).children(reset_all);
    div()
        .id("settings-head")
        .test_support()
        .h(px(36.))
        .flex_none()
        .flex()
        .flex_col()
        .justify_center()
        .px(page_pad(window))
        .border_t_1()
        .border_b_1()
        .border_color(rgb(theme::BORDER))
        .child(columns(head(ACTION), keys, narrow).items_center())
}

fn reset_all_button(page: &Page, window: &Window, cx: &mut Context<Page>) -> Div {
    let control = page.reset_all_control();
    let button = Button::new("settings-reset-all")
        .label(control.label)
        .h(px(28.))
        .on_click(cx.listener(|page, _, window, cx| page.ask_reset_all(window, cx)));
    let button = unless(control.off, button);
    outlined_button("settings-reset-all", &page.reset_all, button, theme::OUTLINE_OUTSIDE, window, cx)
}

/// Without Reset All where the row has no room for it.
pub(super) fn controls(page: &Page, window: &Window, cx: &mut Context<Page>) -> Div {
    let reset_all = (!is_compact(window)).then(|| reset_all_button(page, window, cx));
    let control = page.show_changed_control();
    let show_changed = Button::new("settings-show-changed")
        .label(control.label)
        .h(px(28.))
        .on_click(cx.listener(|page, _, _, cx| page.toggle_changed(cx)));
    let show_changed = outlined_button(
        "settings-show-changed",
        &page.show_changed,
        unless(control.off, chosen(show_changed, page.changed_only)),
        theme::OUTLINE_OUTSIDE,
        window,
        cx,
    );
    h_flex().flex_none().gap(px(6.)).child(show_changed).children(reset_all)
}

fn heading(group: &Group) -> Div {
    div()
        .pt(px(16.))
        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(rgb(theme::FG_STRONG)).child(group.section.name))
        .child(muted(group.section.line).mb(px(6.)))
}

fn row(page: &Page, entry: &Entry, narrow: bool, focused: bool, at: usize, cx: &mut Context<Page>) -> AnyElement {
    div()
        .id(SharedString::from(format!("settings-row-{}", entry.row.id)))
        .relative()
        .py(px(5.))
        .border_t_1()
        .border_color(rgb(theme::BORDER))
        .hover(|row| row.bg(rgb(theme::LIST_HOVER)))
        .children(entry.below.is_some().then(changed_bar))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |page, _, _, cx| {
                page.row = at;
                cx.notify();
            }),
        )
        .child(columns(named(entry), keys_cell(page, entry, cx), narrow))
        .when(focused, |row| row.child(row_focus_line()))
        .test_support()
        .into_any_element()
}

/// Wider than the row, so that it does not run through the row's text.
fn row_focus_line() -> Div {
    let line = theme::focus_outline("settings-row-focus");
    div().absolute().top_0().bottom_0().left(px(-6.)).right(px(-6.)).child(line)
}

fn opens(row: &'static str, at: usize, cx: &Context<Page>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<> {
    let page = cx.weak_entity();
    move |_, window, cx| {
        cx.stop_propagation();
        page.update(cx, |page, cx| page.open_row(row, at, window, cx)).ok();
    }
}

pub(super) fn changed_bar() -> impl IntoElement {
    div()
        .id("settings-changed")
        .absolute()
        .left(px(-10.))
        .top(px(4.))
        .bottom(px(4.))
        .w(px(3.))
        .bg(rgb(theme::ACCENT))
        .test_support()
}

fn reset_arrow(on: &Page, row: &'static str, below: &[Key], cx: &Context<Page>) -> impl IntoElement + use<> {
    let words = format!("Reset to {}: {}", side::target(on.side), model::keys_below(below, on.system()));
    let page = cx.weak_entity();
    div()
        .id("settings-reset")
        .role(Role::Button)
        .aria_label(words.clone())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(28.))
        .my(px(-4.5))
        .rounded(px(5.))
        .cursor_pointer()
        .hover(|arrow| arrow.bg(rgba(theme::TOOLBAR_HOVER)))
        .child(Icon::new(Lucide::Undo2).size(px(14.)).text_color(rgb(theme::FG_MUTED)))
        .tooltip(move |window, cx| Tooltip::new(words.clone()).build(window, cx))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            page.update(cx, |page, cx| page.reset(row, window, cx)).ok();
        })
        .test_support()
}

/// A row's keys: a changeable one in a box, a fixed one as plain text. A click anywhere in a changeable cell
/// opens its row.
fn keys_cell(page: &Page, entry: &Entry, cx: &mut Context<Page>) -> AnyElement {
    let (row, system) = (entry.row.id, page.system());
    let hovered = |style: StyleRefinement| style.border_color(rgb(theme::ACCENT));
    match &entry.cell {
        Cell::Changeable(keys) => {
            let boxes = div().flex().flex_1().flex_wrap().items_start().gap(px(6.)).min_w_0();
            let boxes = if keys.is_empty() {
                let none = entry.cell.written(system, caps::drawn);
                let dashed = key_box("settings-no-key", none.clone(), none)
                    .border_dashed()
                    .bg(transparent_black())
                    .text_color(rgb(theme::FG_MUTED));
                boxes.child(dashed.group_hover(OPENS, hovered).test_support())
            } else {
                boxes.children(keys.iter().enumerate().map(|(at, key)| {
                    let key = key.as_str();
                    key_box(("settings-key", at), caps::drawn(key, system), caps::words(key, system))
                        .group_hover(OPENS, hovered)
                        .on_click(opens(row, at, cx))
                        .test_support()
                }))
            };
            let pencil = Icon::new(Lucide::Pencil).size(px(14.)).text_color(rgb(theme::FG_MUTED));
            let states = entry.states.iter().map(|line| muted(line.clone()));
            div()
                .id("settings-open")
                .group(OPENS)
                .flex()
                .items_start()
                .flex_grow(1.)
                .my(px(-5.))
                .py(px(5.))
                .child(v_flex().flex_1().min_w_0().child(boxes).children(states))
                .child(div().flex_none().invisible().group_hover(OPENS, |style| style.visible()).child(pencil))
                .children(entry.below.as_deref().map(|keys| reset_arrow(page, row, keys, cx)))
                .on_click(opens(row, 0, cx))
                .test_support()
                .into_any_element()
        }
        Cell::Fixed(_) => div()
            .id("settings-fixed")
            .role(Role::Label)
            .aria_label(entry.cell.written(system, caps::words))
            .child(entry.cell.written(system, caps::drawn))
            .tooltip(fixed_tooltip)
            .test_support()
            .into_any_element(),
    }
}

fn fixed_tooltip(window: &mut Window, cx: &mut App) -> AnyView {
    Tooltip::element(|_, _| {
        div()
            .id("settings-fixed-tooltip")
            .role(Role::Label)
            .aria_label(FIXED_TOOLTIP)
            .child(FIXED_TOOLTIP)
            .test_support()
    })
    .build(window, cx)
}

fn key_box(id: impl Into<ElementId>, cap: String, words: String) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Label)
        .aria_label(words)
        .h(px(19.))
        .flex()
        .items_center()
        .px(px(5.))
        .rounded(px(3.))
        .bg(rgb(theme::WIDGET_BG))
        .border_1()
        .border_color(rgb(theme::WIDGET_BORDER))
        .text_size(px(12.))
        .child(cap)
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let narrow = is_narrow(window);
        let focused = theme::focus_visible(&self.rows_focus, window, cx).then_some(self.row);
        let mut children = Vec::new();
        let mut counted = 0;
        for (group, rows) in &self.shown {
            let group = &self.model.groups[*group];
            children.push(heading(group).into_any_element());
            for &at in rows {
                let entry = &group.rows[at];
                children.push(match &self.open {
                    Some(open) if open.row == entry.row.id => self.draw_open(open, entry, window, cx),
                    _ => row(self, entry, narrow, focused == Some(counted), counted, cx),
                });
                counted += 1;
            }
        }
        if children.is_empty() {
            children.push(muted(search::NOTHING).pt(px(60.)).flex().justify_center().into_any_element());
        }
        let rows = div()
            .id("settings-rows")
            .track_focus(&self.rows_focus)
            .on_key_down(cx.listener(Self::rows_key))
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(page_pad(window))
            .pb(px(16.))
            .children(children)
            .test_support();
        let slider = Scrollbar::vertical(&self.scroll)
            .mode(ScrollbarMode::Always)
            .viewport_from_layout()
            .styles(theme::slider_styles);
        div()
            .relative()
            .size_full()
            .child(rows)
            .child(div().absolute().top_0().bottom_0().right_0().w(px(theme::SLIDER_WIDTH)).child(slider))
    }
}
