//! The box of rows and a row's drawing: a row's target is the band left of the slider's lane, its
//! highlight lies 4 px inside the band.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::{FocusableExt as _, Scrollbar, ScrollbarMode};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use workbench::project_list::{cut_end, cut_middle};

use super::{Item, ProjectList, REMOVE_TOOLTIP};
use crate::window::{POPUP_WIDTH, column_width};
#[cfg(feature = "test-support")]
use crate::window::{list_height, popup_list_height};

pub const ROW_HEIGHT: f32 = 44.;
/// The box's padding above and below the rows.
pub const BOX_PADDING: f32 = 4.;
/// The right part of the box that no row enters while the rows scroll: a 4 px gap and the 10 px slider.
const LANE: f32 = 14.;
/// The highlight's distance from the box's inner edge.
const INSET: f32 = 4.;
const TEXT_INSET: f32 = 12.;
/// The slot of the remove button and its distance from the box's inner right edge.
const SLOT: f32 = 20.;
const SLOT_FROM_EDGE: f32 = 22.;
const LINE: f32 = 19.;
/// The gap between the name, the time and the slot on line 1.
const GAP: f32 = 12.;

/// A row's name and path colours in its present state (highlighted or not; a missing folder's row is
/// muted, and on the highlight fg, as muted has a contrast of only 4.4 there).
pub fn colours(highlighted: bool, missing: bool) -> (u32, u32) {
    match (highlighted, missing) {
        (true, true) => (theme::FG, theme::FG),
        (true, false) => (theme::FG_STRONG, theme::FG),
        (false, true) => (theme::FG_MUTED, theme::FG_MUTED),
        (false, false) => (theme::FG, theme::FG_MUTED),
    }
}

/// The highlight's fill: strong while the search field holds the focus, quiet while it is elsewhere.
pub(super) fn selection_fill(focused: bool) -> u32 {
    if focused { theme::LIST_ACTIVE } else { theme::LIST_INACTIVE }
}

/// The width of `text` set in the rows' 13 px UI font.
fn text_width(window: &Window, text: &str, weight: FontWeight) -> f32 {
    let style = window.text_style();
    let run = TextRun { font: Font { weight, ..style.font() }, ..style.to_run(text.len()) };
    f32::from(window.text_system().layout_line(text, px(13.), &[run], None).width)
}

/// What a row's rooms depend on: the column's width and whether the slider takes its lane.
#[derive(Clone, Copy)]
pub(super) struct Fit {
    column: f32,
    slider: bool,
}

/// A row's texts cut to their rooms.
pub(super) struct Cut {
    pub name: String,
    pub path: String,
    pub path_cut: bool,
}

impl Fit {
    /// For the box of `height` in this window.
    fn at(list: &ProjectList, window: &Window, height: f32) -> Fit {
        let slider = list.items.len() as f32 * ROW_HEIGHT > height - 2. * BOX_PADDING - list.border();
        let column = if list.in_popup() { POPUP_WIDTH } else { column_width(f32::from(window.viewport_size().width)) };
        Fit { column, slider }
    }

    /// For the box the start screen (or the popup, with no line under its field) gives the list now.
    #[cfg(feature = "test-support")]
    pub(super) fn new(list: &ProjectList, window: &Window) -> Fit {
        let (size, wanted) = (window.viewport_size(), list.wanted_height());
        let height = if list.in_popup() { popup_list_height(size, wanted, false) } else { list_height(size, wanted) };
        Fit::at(list, window, height)
    }

    /// The row's distance from the band's right edge to its slot's right edge: the lane takes room from the row.
    fn right(self) -> f32 {
        if self.slider { SLOT_FROM_EDGE - LANE } else { SLOT_FROM_EDGE }
    }

    pub(super) fn cut(self, item: &Item, window: &Window) -> Cut {
        let band = self.column - 2. - if self.slider { LANE } else { 0. };
        let room = band - TEXT_INSET - self.right();
        let weight = if item.is_missing() { FontWeight::NORMAL } else { FontWeight::SEMIBOLD };
        let icon = if item.is_missing() { 14. + 6. } else { 0. };
        let words = text_width(window, &item.words(), FontWeight::NORMAL) + icon;
        let name_room = room - SLOT - 2. * GAP - words;
        let name = if text_width(window, &item.name, weight) <= name_room {
            item.name.clone()
        } else {
            cut_end(&item.name, |text| text_width(window, text, weight), name_room)
        };
        let path = cut_middle(&item.shown_path, |text| text_width(window, text, FontWeight::NORMAL), room);
        Cut { path_cut: path != item.shown_path, name, path }
    }
}

impl ProjectList {
    /// The list box of `height`: the rows, or the one line of a search without a match.
    pub fn rows(entity: &Entity<Self>, height: f32, window: &Window, cx: &App) -> impl IntoElement {
        let this = entity.read(cx);
        let frame = div()
            .id("project-list-box")
            .test_support()
            .relative()
            .w_full()
            .h(px(height))
            .flex_none()
            .overflow_hidden()
            .py(px(BOX_PADDING))
            // The popup's own box encloses the rows.
            .when(!this.in_popup(), |frame| {
                frame.bg(rgb(theme::BG_CHROME)).border_1().border_color(rgb(theme::BORDER)).rounded(px(4.))
            });
        if let Some(line) = this.no_match_text(cx) {
            let line = div().h_full().flex().items_center().px(px(TEXT_INSET)).text_size(px(13.)).text_color(rgb(theme::FG_MUTED)).child(line);
            return frame.child(line).into_any_element();
        }
        let fit = Fit::at(this, window, height);
        let slider = fit.slider;
        let focused = this.focus_in_list(window, cx);
        let rows = uniform_list("project-rows", this.items.len(), {
            let entity = entity.clone();
            move |range, window, cx| {
                let this = entity.read(cx);
                range.map(|index| this.row(entity.clone(), index, fit, focused, window, cx)).collect::<Vec<_>>()
            }
        })
        .track_scroll(&this.scroll)
        .size_full();
        // Laid out in its lane: by default the kit paints the thumb at the list's right edge, over the rows.
        let lane = Scrollbar::vertical(&this.scroll).mode(ScrollbarMode::Always).viewport_from_layout().styles(|styles| {
            styles
                .track(|t| t.width(px(10.)))
                .thumb(|t| t.bg(rgba(theme::SCROLL_THUMB)).width(px(10.)).inset(px(0.)))
                .thumb_hover(|t| t.bg(rgba(theme::SCROLL_THUMB_HOVER)).width(px(10.)).inset(px(0.)))
                .thumb_active(|t| t.bg(rgba(theme::SCROLL_THUMB_DRAG)).width(px(10.)).inset(px(0.)))
        });
        frame
            .child(div().size_full().when(slider, |d| d.pr(px(LANE))).child(rows))
            .when(slider, |frame| {
                frame.child(
                    div()
                        .id("project-slider")
                        .test_support()
                        .absolute()
                        .top(px(BOX_PADDING))
                        .bottom(px(BOX_PADDING))
                        .right_0()
                        .w(px(10.))
                        .child(lane),
                )
            })
            .into_any_element()
    }

    fn row(&self, entity: Entity<Self>, index: usize, fit: Fit, focused: bool, window: &Window, cx: &App) -> AnyElement {
        let item: &Item = &self.items[index];
        let highlighted = self.highlight.row() == Some(index);
        let missing = item.is_missing();
        let (name, path) = colours(highlighted, missing);
        let selected = selection_fill(focused);
        // The slider's lane takes room from the row's right end, the remove slot stays where it is.
        let (right, slider) = (fit.right(), fit.slider);
        let cut = fit.cut(item, window);
        let fill = (highlighted || self.hovered == Some(index)).then(|| {
            let fill_colour = if highlighted { selected } else { theme::LIST_HOVER };
            div()
                .id(SharedString::from(format!("project-fill-{index}")))
                .test_support()
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(INSET))
                .right(px(if slider { 0. } else { INSET }))
                .rounded(px(3.))
                .bg(rgb(fill_colour))
        });
        let line_one = div()
            .flex()
            .h(px(LINE))
            .gap(px(GAP))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(!missing, |name| name.font_weight(FontWeight::SEMIBOLD))
                    .text_color(rgb(name))
                    .child(cut.name),
            )
            .child(
                h_flex()
                    .flex_none()
                    .gap(px(6.))
                    .text_color(rgb(path))
                    .when(missing, |slot| {
                        slot.child(Icon::new(Lucide::TriangleAlert).w(px(14.)).h(px(14.)).text_color(rgb(theme::WARNING)))
                    })
                    .child(item.words()),
            )
            .child(self.remove_slot(&entity, index, window, cx));
        let text = v_flex()
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .right_0()
            .pl(px(TEXT_INSET))
            .pr(px(right))
            .py(px(3.))
            .text_size(px(13.))
            .line_height(px(LINE))
            .child(line_one)
            .child(div().h(px(LINE)).truncate().text_color(rgb(path)).child(cut.path));
        div()
            .id(SharedString::from(format!("project-row-{index}")))
            .test_support()
            .relative()
            .w_full()
            .h(px(ROW_HEIGHT))
            .children(fill)
            .child(text)
            // The full path only where the row cuts it: the name alone adds nothing the user cannot read.
            .when(cut.path_cut, |row| {
                let shown_path = item.shown_path.clone();
                row.tooltip(move |window, cx| Tooltip::new(shown_path.clone()).build(window, cx))
            })
            .on_hover({
                let entity = entity.clone();
                move |hovered, _, cx| {
                    entity.update(cx, |this, cx| {
                        let now = hovered.then_some(index);
                        // Leaving a row after the pointer entered another must not clear the new one.
                        if now.is_some() || this.hovered == Some(index) {
                            this.hovered = now;
                            cx.notify();
                        }
                    })
                }
            })
            .on_click(move |_, _, cx| entity.update(cx, |this, cx| this.choose(index, cx)))
            .into_any_element()
    }
}

impl ProjectList {
    /// The 20 x 20 slot at the right end of line 1: the remove button when the row shows it, else empty so nothing
    /// moves. Only the highlighted row's button is a Tab stop.
    fn remove_slot(&self, entity: &Entity<Self>, index: usize, window: &Window, cx: &App) -> impl IntoElement {
        let slot = div().relative().flex_none().w(px(SLOT)).h(px(SLOT));
        if !self.remove_shown(index) {
            return slot;
        }
        let tab_stop = self.highlight.row() == Some(index);
        let entity = entity.clone();
        let mut button = Button::new(SharedString::from(format!("project-remove-{index}")))
            .ghost()
            .icon(Icon::new(Lucide::X).w(px(16.)).h(px(16.)))
            .tooltip(REMOVE_TOOLTIP)
            .w(px(SLOT))
            .h(px(SLOT))
            .rounded(px(4.))
            .focus_ring(false)
            .tab_stop(tab_stop)
            .on_click(move |_, window, cx| {
                // The row under the button must not take the press as a choice.
                cx.stop_propagation();
                entity.update(cx, |this, cx| this.remove(index, window, cx));
            });
        if tab_stop {
            button = button.track_focus(&self.remove_focus);
        }
        let outlined = tab_stop && theme::focus_visible(&self.remove_focus, window, cx);
        slot.child(button).when(outlined, |slot| slot.child(theme::focus_outline_at(format!("focus-project-remove-{index}"), theme::OUTLINE_INSIDE)))
    }
}

#[cfg(feature = "test-support")]
impl ProjectList {
    pub(super) fn shown_row(&self, index: usize) -> crate::window::ShownProject {
        let item = &self.items[index];
        let (name_color, path_color) = colours(self.highlight.row() == Some(index), item.is_missing());
        crate::window::ShownProject {
            name: item.name.clone(),
            path: item.shown_path.clone(),
            time: item.words(),
            name_color,
            path_color,
            warning: item.is_missing(),
        }
    }
}
