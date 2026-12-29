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
const TAB_HEIGHT: f32 = 28.;
pub(super) const TAB_INSET_Y: f32 = (STRIP_HEIGHT - TAB_HEIGHT) / 2.;
const TAB_SPACING: f32 = 4.;

/// What the temporary tab's box adds to its width.
pub(super) const PREVIEW_ROOM: f32 = 4.;

/// The box of the temporary tab lies inside the card's border and the focus outline, so each of the three is seen.
const BOX_INSET: f32 = 2.;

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
        focused_panel: bool,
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
            Some(TabLead::Icon(icon)) => Some((icon, theme::FG_MUTED, false)),
            Some(TabLead::Waiting(icon)) => Some((icon, theme::WARNING, true)),
            _ => None,
        };
        let lead = lead.map(|(icon, tint, asks)| {
            let sign =
                || div().id("tab-asks").test_support().text_color(rgb(tint)).font_weight(FontWeight::BOLD).child("?");
            h_flex()
                .flex_none()
                .mr(px(4.))
                .gap(px(1.))
                .child(Icon::new(icon).size(px(12.)).text_color(rgb(tint)))
                .when(asks, |lead| lead.child(sign()))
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
        let background = match (active, focused_panel, hovered) {
            (true, true, _) => theme::LIST_ACTIVE,
            (true, false, _) => theme::TAB_INACTIVE_PANEL,
            (false, _, true) => theme::LIST_HOVER,
            (false, _, false) => theme::BG_CHROME,
        };
        let border = if active && focused_panel { theme::ACCENT } else { theme::WIDGET_BORDER };
        let card = div()
            .id(("tab-card", if active { border } else { 0 }))
            .test_support()
            .absolute()
            .left_0()
            .right(px(TAB_SPACING))
            .top(px(TAB_INSET_Y))
            .h(px(TAB_HEIGHT))
            .rounded(px(6.))
            .bg(rgb(background))
            .when(active, |card| card.border_1().border_color(rgb(border)));

        let face = h_flex()
            .id(format!("tab-face-{}", item.0))
            .test_support()
            .flex_auto()
            .min_w_0()
            .h_full()
            .pl(px(if preview { 12. } else { 10. }))
            .pr(px(if preview { 10. } else { 8. }))
            .gap(px(4.))
            .items_center()
            .relative()
            .when(pose.lift != Lift::Lifted, |tab| tab.child(card))
            .text_size(px(13.))
            .text_color(rgb(match (active, hovered) {
                (true, _) => theme::FG_STRONG,
                (false, true) => theme::FG,
                (false, false) => theme::FG_MUTED,
            }))
            .child(self.drawn.probe(Part::Tab(item)))
            .when(theme::focus_visible(&self.tabs[&item].focus, window, cx), |tab| {
                tab.child(
                    div()
                        .id(format!("focus-tab-{}", item.0))
                        .test_support()
                        .absolute()
                        .left(px(1.))
                        .right(px(TAB_SPACING + 1.))
                        .top(px(TAB_INSET_Y + 1.))
                        .h(px(TAB_HEIGHT - 2.))
                        .rounded(px(5.))
                        .border_1()
                        .border_color(rgb(theme::ACCENT)),
                )
            })
            .when(preview, |tab| {
                tab.child(
                    div()
                        .id("tab-box")
                        .test_support()
                        .absolute()
                        .left(px(BOX_INSET))
                        .right(px(TAB_SPACING + BOX_INSET))
                        .top(px(TAB_INSET_Y + BOX_INSET))
                        .h(px(TAB_HEIGHT - 2. * BOX_INSET))
                        .rounded(px(4.))
                        .border_1()
                        .border_color(rgb(theme::ICON_INACTIVE)),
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
                                        .child(Icon::new(IconName::Close).size(px(14.)))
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
            .flex_shrink(0.)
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
