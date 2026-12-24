//! One tab of a strip: label, description, lock, the close slot with the unsaved dot or the x. Every
//! value is read from the item's `tab(cx)` at the draw; element ids are made from the `ItemId`.

use std::path::{Path, PathBuf};

use contract::{TabLead, TabMark};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, IconName, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use layout::{ItemId, Panel};
use workbench::path_in;

use super::WorkArea;
use super::drawn::{Glyph, Part};
use super::tab_motion::{Lift, Pose, posed};
use super::tab_strip::STRIP_HEIGHT;

/// The gap before a description or a lock.
const AFTER_LABEL: f32 = 6.;

/// What the temporary tab's box adds to its width.
pub(super) const PREVIEW_ROOM: f32 = 4.;

/// The last line of the temporary tab's tooltip.
const TEMPORARY_HINT: &str = "Temporary: the next file you click opens here. Double-click to keep it.";

impl WorkArea {
    pub(crate) fn set_roots(&mut self, folder: &Path, home: Option<PathBuf>) {
        (self.folder, self.home) = (Some(folder.to_path_buf()), home);
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn tab(
        &self,
        panel: &Panel,
        item: ItemId,
        active: bool,
        top_line: u32,
        pose: Pose,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let look = self.tabs[&item].item.tab(cx);
        let asked = self.asks_close(item);
        let dragging = self.is_dragging_tab();
        let hovered = self.hovered == Some(item) && !dragging || asked || self.menu_on(item);
        let renames = self.renames(item);
        let tooltips = !self.has_menu() && !asked && !renames;
        let shows_close = active || hovered;
        let preview = panel.preview() == Some(item);
        let unsaved = look.mark == Some(TabMark::Unsaved);
        let glyph = match () {
            () if unsaved && !hovered => Glyph::Dot,
            () if shows_close => Glyph::Close,
            () => Glyph::Empty,
        };
        let close_tooltip = workbench::close_text::CLOSE_TAB;
        self.drawn.tab(item, &look, glyph, close_tooltip);

        let lead = match look.lead {
            Some(TabLead::Icon(icon)) => Some((icon, theme::FG_MUTED)),
            Some(TabLead::Waiting(icon)) => Some((icon, theme::WARNING)),
            _ => None,
        };
        let lead = lead.map(|(icon, tint)| {
            div().flex_none().mr(px(4.)).child(Icon::new(icon).size(px(12.)).text_color(rgb(tint)))
        });
        let plain = look.description.is_none() && look.mark != Some(TabMark::ReadOnly);
        let label = div()
            .relative()
            .min_w_0()
            .overflow_hidden()
            .text_ellipsis()
            .whitespace_nowrap()
            // Next to a description the label does not shrink: the description is cut first.
            .when(plain, |label| label.flex_1())
            .when(!plain, |label| label.flex_shrink(0.).max_w_full())
            .when(preview, |label| label.italic())
            .when(look.mark == Some(TabMark::Deleted), |label| label.line_through())
            .child(look.label.clone())
            .child(self.drawn.probe_text(Part::Label(item), &look.label));
        let description = look.description.as_ref().map(|text| {
            div()
                .relative()
                .ml(px(AFTER_LABEL))
                .flex_shrink(1.)
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_size(px(12.))
                .text_color(rgb(theme::FG_MUTED))
                .child(text.clone())
                .child(self.drawn.probe_text(Part::Description(item), text))
        });
        let lock = (look.mark == Some(TabMark::ReadOnly)).then(|| {
            div()
                .relative()
                .ml(px(AFTER_LABEL))
                .flex_none()
                .child(Icon::new(Lucide::Lock).size(px(12.)).text_color(rgb(theme::FG_MUTED)))
                .child(self.drawn.probe(Part::Lock(item)))
        });
        let dot_color = if active { theme::FG_STRONG } else { theme::FG };

        let face = h_flex()
            .id(format!("tab-face-{}", item.0))
            .test_support()
            .flex_auto()
            .min_w_0()
            .h_full()
            .pl(px(if preview { 13. } else { 12. }))
            .pr(px(if preview { 9. } else { 6. }))
            .gap(px(4.))
            .items_center()
            .relative()
            .border_r_1()
            .border_color(rgb(theme::BORDER))
            // The active tab is joined to the terminal: no bottom border.
            .when(!active, |tab| tab.border_b_1())
            .bg(rgb(if active || hovered { theme::BG_MAIN } else { theme::BG_CHROME }))
            .text_size(px(13.))
            .text_color(rgb(match (active, hovered) {
                (true, _) => theme::FG_STRONG,
                (false, true) => theme::FG,
                (false, false) => theme::FG_MUTED,
            }))
            .child(self.drawn.probe_box(Part::Tab(item), px(1.), px(if active { 0. } else { 1. })))
            .when(theme::focus_visible(&self.tabs[&item].focus, window, cx), |tab| {
                tab.child(theme::focus_outline(format!("focus-tab-{}", item.0)))
            })
            // A square line would stick out of the lifted tab's round corners; its border is the accent there.
            .when(active && pose.lift != Lift::Lifted, |tab| {
                tab.child(
                    div()
                        .id(("tab-top-line", top_line))
                        .test_support()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(px(1.))
                        .bg(rgb(top_line)),
                )
            })
            .when(preview, |tab| {
                tab.child(
                    div()
                        .id("tab-box")
                        .test_support()
                        .absolute()
                        .left(px(4.))
                        .right(px(4.))
                        .top(px(5.))
                        .h(px(STRIP_HEIGHT - 10.))
                        .border_1()
                        .border_color(rgb(theme::ICON_INACTIVE))
                        .rounded(px(5.)),
                )
            })
            .child(match self.rename_field(item, cx) {
                Some(field) => field.into_any_element(),
                None => h_flex()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .items_center()
                    .children(lead)
                    // The texts share what the lock leaves: only they give way.
                    .child(
                        h_flex()
                            .min_w_0()
                            .overflow_hidden()
                            .when(plain, |texts| texts.flex_1())
                            .child(label)
                            .children(description),
                    )
                    .children(lock)
                    .into_any_element(),
            })
            .child(
                div()
                    .relative()
                    .w(px(20.))
                    .h(px(20.))
                    .flex_none()
                    .child(self.drawn.probe(Part::Slot(item)))
                    .when(glyph == Glyph::Dot, |slot| {
                        slot.child(
                            h_flex().size_full().items_center().justify_center().child(
                                div()
                                    .relative()
                                    .size(px(8.))
                                    .rounded_full()
                                    .bg(rgb(dot_color))
                                    .child(self.drawn.probe(Part::Glyph(item))),
                            ),
                        )
                    })
                    .when(glyph == Glyph::Close, |slot| {
                        slot.child(
                            h_flex()
                                .id(format!("close-{}", item.0))
                                .test_support()
                                .size_full()
                                .items_center()
                                .justify_center()
                                .rounded(px(4.))
                                .when(asked, |slot| slot.bg(rgba(theme::TOOLBAR_ACTIVE)))
                                .hover(|style| style.bg(rgba(theme::TOOLBAR_HOVER)))
                                .when(tooltips, |slot| {
                                    slot.tooltip(move |window, cx| Tooltip::new(close_tooltip).build(window, cx))
                                })
                                .child(
                                    div()
                                        .relative()
                                        .child(Icon::new(IconName::Close).size_4())
                                        .child(self.drawn.probe(Part::Glyph(item))),
                                )
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, _| this.forget_press()))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    // The tab under it must not take the click as a selection.
                                    cx.stop_propagation();
                                    this.ask_close(item, window, cx);
                                })),
                        )
                    }),
            );
        // The slot keeps the tab's place in the layout and takes its events; only the face is ever drawn elsewhere.
        h_flex()
            .id(format!("tab-{}", item.0))
            .test_support()
            .h(px(STRIP_HEIGHT))
            .flex_shrink(1.)
            // The box takes its room from the padding, so that a long name keeps the room of an ordinary tab.
            .min_w(px(if preview { 80. + PREVIEW_ROOM } else { 80. }))
            .max_w(px(if preview { 200. + PREVIEW_ROOM } else { 200. }))
            .track_focus(&self.tabs[&item].focus)
            .child(self.track_bounds(&self.tabs[&item].focus))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                this.hover(item, *hovered, cx);
            }))
            // Captured: the close button's own press, which comes after, takes it back.
            .capture_any_mouse_down(cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                if event.button == MouseButton::Left && !this.renames(item) {
                    this.press_tab(item, event.position, window, cx);
                }
            }))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if this.renames(item) {
                    return;
                }
                this.select(item, cx);
                // A double click makes a preview tab an ordinary one.
                if event.click_count() >= 2 {
                    this.keep_item(item, cx);
                    this.start_rename(item, window, cx);
                }
            }))
            .on_mouse_up(MouseButton::Middle, cx.listener(move |this, _, window, cx| this.ask_close(item, window, cx)))
            .when(tooltips && !dragging && (preview || look.tooltip != (look.label.clone(), None)), |tab| {
                let hint = preview.then_some(TEMPORARY_HINT);
                let (mut path, state) = look.tooltip.clone();
                // A file kind's first line is the item's path, whole: the kept layout reads it too.
                if self.kinds.get(panel.kind()).is_hint() {
                    path = path_in(Path::new(&path), self.folder.as_deref(), self.home.as_deref());
                }
                let shown = (path, state);
                self.drawn.tooltip(item, &shown, hint);
                let (path, state) = shown;
                tab.tooltip(move |window, cx| {
                    let (path, state) = (path.clone(), state.clone());
                    let muted = |line: String| div().text_color(rgb(theme::FG_MUTED)).child(line);
                    Tooltip::element(move |_, _| {
                        v_flex()
                            .child(path.clone())
                            .children(state.clone().map(muted))
                            .children(hint.map(str::to_string).map(muted))
                    })
                    .build(window, cx)
                })
            })
            // The strip's bottom line, where the face has left the slot.
            .when(pose.shift != px(0.), |slot| {
                slot.child(div().absolute().left_0().bottom_0().w_full().h(px(1.)).bg(rgb(theme::BORDER)))
            })
            .child(posed(face, pose, active, cx))
    }

    fn hover(&mut self, item: ItemId, hovered: bool, cx: &mut Context<Self>) {
        if hovered {
            self.hovered = Some(item);
        } else if self.hovered == Some(item) {
            self.hovered = None;
        }
        cx.notify();
    }
}
