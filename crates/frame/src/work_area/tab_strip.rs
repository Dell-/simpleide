//! A panel's tab strip: the tabs, then + and the kind's panel actions (Restart Terminal) pinned at the
//! right. A secondary click
//! anywhere on it, or Shift+F10 on a focused tab or +, opens the strip's menu (split_menu.rs).

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::{FocusableExt as _, Scrollbar, ScrollbarHandle, ScrollbarMode, ScrollbarPlacement};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem, ShowContextMenu};
use gpui_kit::component::{Disableable as _, Icon, Selectable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use layout::{Panel, PanelId};

use super::drawn::Part;
use super::tab_item::TAB_INSET_Y;
use super::{NewAt, WorkArea, WorkAreaEvent};

pub(super) const STRIP_HEIGHT: f32 = 35.;
/// What sets the temporary tab apart from the next one.
pub(super) const GAP: f32 = 8.;
const OVERFLOW_WIDTH: f32 = 36.;
/// The button of the hidden tabs, among the controls of its panel.
const OVERFLOW: &str = "tab-overflow";
const SCROLLBAR_TRACK_WIDTH: f32 = 5.;
const SCROLLBAR_THUMB_WIDTH: f32 = 2.;
const TAB_STRIP_INSET: f32 = 6.;
const EDGE_FADE_WIDTH: f32 = 12.;

/// Keep the scrollbar inside the strip's rounded edge, with the same scroll range as the tabs.
#[derive(Clone)]
struct TabScrollbar(ScrollHandle);

impl ScrollbarHandle for TabScrollbar {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        let bounds = self.0.bounds();
        let inset = px(theme::PANEL_CORNER_RADIUS).min(bounds.size.width / 2.);
        Bounds::new(bounds.origin + point(inset, px(0.)), size(bounds.size.width - inset * 2., bounds.size.height))
    }

    fn offset(&self) -> Point<Pixels> {
        self.0.offset()
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        self.0.set_offset(offset);
    }

    fn content_size(&self) -> Size<Pixels> {
        let viewport = self.viewport_bounds().size;
        size(viewport.width + self.0.max_offset().x, viewport.height)
    }
}

/// The place of the tab at `index` among the scrolled children, where the gap after the temporary tab is one too.
pub(super) fn child_of(panel: &Panel, index: usize) -> usize {
    index + usize::from(gap_child(panel).is_some_and(|gap| index >= gap))
}

/// The gap's place among the scrolled children; `None` when there is no temporary tab or no tab after it.
fn gap_child(panel: &Panel) -> Option<usize> {
    let preview = panel.preview()?;
    let after = panel.items().iter().position(|item| *item == preview)? + 1;
    (after < panel.items().len()).then_some(after)
}

impl WorkArea {
    pub(super) fn strip(&self, panel: &Panel, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let id = panel.id();
        self.drawn.begin(id);
        let gone = self.gone;
        let kind = *self.kinds.get(panel.kind());
        let makes_items = !kind.is_hint();
        let plus = self.plus_focus.get(&id).cloned().unwrap_or_else(|| cx.focus_handle());
        let focused = self.layout.focus().is_some_and(|(panel, _)| panel == id);
        let (poses, sliding) = self.tab_poses(panel, cx.background_executor().now());
        if sliding {
            window.request_animation_frame();
        }
        let mut tabs: Vec<_> = panel
            .items()
            .iter()
            .zip(poses)
            .map(|(item, pose)| {
                self.tab(panel, *item, *item == panel.active_item(), focused, pose, window, cx).into_any_element()
            })
            .collect();
        if let Some(gap) = gap_child(panel) {
            tabs.insert(gap, gap_after_temporary());
        }
        let scroll = self.scrolls.get(&id).cloned().unwrap_or_default();
        let overflowing = self.overflowing_tabs.contains(&id);
        let edge = |content: AnyElement| {
            h_flex().h(px(STRIP_HEIGHT)).flex_none().border_b_1().border_color(rgb(theme::BORDER)).child(content)
        };
        let button = |id: String, icon: Lucide, tooltip: String, enabled: bool| {
            Button::new(id)
                .ghost()
                .focus_ring(false)
                .icon(icon)
                .tooltip(tooltip)
                .disabled(!enabled)
                .w(px(28.))
                .h(px(28.))
                .rounded(px(5.))
        };
        h_flex()
            .id("tab-strip")
            .test_support()
            // Captured, so that the press neither focuses the tab or + under it (the focus does not move)
            // nor reaches their click handlers.
            .capture_any_mouse_down(cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                if event.button == MouseButton::Right {
                    window.prevent_default();
                    let tab = this.tab_at(id, event.position);
                    this.open_menu(id, tab, event.position, false, window, cx);
                }
            }))
            .on_action(
                cx.listener(move |this, _: &ShowContextMenu, window, cx| this.open_menu_from_keyboard(id, window, cx)),
            )
            .h(px(STRIP_HEIGHT))
            .flex_none()
            .bg(rgb(theme::BG_CHROME))
            .rounded_tl(px(theme::PANEL_CORNER_RADIUS))
            .rounded_tr(px(theme::PANEL_CORNER_RADIUS))
            .child(
                div()
                    .relative()
                    .flex_shrink(1.)
                    .min_w_0()
                    // Keep the rounded edge outside the content's scroll clip.
                    .pl(px(TAB_STRIP_INSET))
                    .child(
                        h_flex()
                            .id("tabs")
                            .test_support()
                            .track_scroll(&scroll)
                            .h(px(STRIP_HEIGHT))
                            .overflow_x_scroll()
                            .children(tabs),
                    )
                    .child(self.watch_tab_overflow(id, &scroll, overflowing, cx))
                    .when(overflowing, |strip| {
                        strip.child(tab_edge_fades(&scroll)).child(
                            div()
                                .id("tab-overflow-scrollbar")
                                .test_support()
                                .absolute()
                                .top_0()
                                .left(px(TAB_STRIP_INSET + theme::PANEL_CORNER_RADIUS))
                                .right(px(theme::PANEL_CORNER_RADIUS))
                                .h_full()
                                .child(
                                    Scrollbar::horizontal(&TabScrollbar(scroll.clone()))
                                        .mode(ScrollbarMode::Hover)
                                        .placement(ScrollbarPlacement::TopRight)
                                        .styles(|styles| {
                                            styles
                                                .track(|t| {
                                                    t.width(px(SCROLLBAR_TRACK_WIDTH))
                                                        .bg(transparent_black())
                                                        .border_color(transparent_black())
                                                })
                                                .thumb(|t| {
                                                    t.bg(rgba(theme::SCROLL_THUMB))
                                                        .width(px(SCROLLBAR_THUMB_WIDTH))
                                                        .inset(px(1.))
                                                })
                                                .thumb_hover(|t| t.bg(rgba(theme::SCROLL_THUMB_HOVER)))
                                                .thumb_active(|t| t.bg(rgba(theme::SCROLL_THUMB_DRAG)))
                                        }),
                                ),
                        )
                    }),
            )
            .children(makes_items.then(|| {
                edge(
                    h_flex()
                        .px(px(8.))
                        .child(
                            div()
                                .relative()
                                .child(
                                    button(
                                        format!("new-{}", kind.key),
                                        Lucide::Plus,
                                        super::reason_or(&format!("New {}", kind.name), gone),
                                        !gone,
                                    )
                                    .track_focus(&plus)
                                    .on_click(cx.listener(move |_, _, _, cx| {
                                        cx.emit(WorkAreaEvent::New(kind.id, NewAt::Tab(id)))
                                    })),
                                )
                                .child(self.track_bounds(&plus))
                                .when(theme::focus_visible(&plus, window, cx), |slot| {
                                    slot.child(theme::focus_outline(format!("focus-new-{}", kind.key)))
                                }),
                        )
                        .into_any_element(),
                )
            }))
            .child(
                div()
                    .id("strip-empty")
                    .test_support()
                    .flex_1()
                    .min_w(px(16.))
                    .h_full()
                    .border_b_1()
                    .border_color(rgb(theme::BORDER)),
            )
            .children(overflowing.then(|| {
                let focus = self.action_focus.get(&(id, OVERFLOW)).cloned().unwrap_or_else(|| cx.focus_handle());
                let trigger = button(OVERFLOW.into(), Lucide::ChevronDown, "Show Hidden Tabs".into(), true);
                edge(
                    h_flex()
                        .w(px(OVERFLOW_WIDTH))
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .relative()
                                .child(self.overflow_menu(id, trigger.track_focus(&focus), cx))
                                .child(self.track_bounds(&focus))
                                .when(theme::focus_visible(&focus, window, cx), |slot| {
                                    slot.child(theme::focus_outline("focus-tab-overflow"))
                                }),
                        )
                        .into_any_element(),
                )
            }))
            .children(kind.panel_actions.iter().map(|action| {
                let focus = self.action_focus.get(&(id, action.id)).cloned().unwrap_or_else(|| cx.focus_handle());
                let button_id = format!("{}-{}", action.id, kind.key);
                let state = self.tabs[&panel.active_item()].item.action_state(action.id, cx);
                let disabled = gone || !state.enabled;
                let tooltip = match state.reason {
                    Some(reason) if !state.enabled => reason.to_string(),
                    _ => super::reason_or(action.label, gone),
                };
                self.drawn.action(id, action.id, action.icon, disabled, &tooltip);
                edge(
                    h_flex()
                        // The edge's border takes 1 px of the content: the full strip height keeps the button at 3.5.
                        .h(px(STRIP_HEIGHT))
                        .self_start()
                        .px(px(8.))
                        .child(
                            div()
                                .relative()
                                .child(
                                    button(button_id.clone(), action.icon, tooltip, !disabled)
                                        .track_focus(&focus)
                                        .selected(self.asks(id, action.id))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.use_action(id, action, window, cx)
                                        })),
                                )
                                .child(self.drawn.probe(Part::Action(id, action.id)))
                                .when(theme::focus_visible(&focus, window, cx), |slot| {
                                    slot.child(theme::focus_outline(format!("focus-{button_id}")))
                                }),
                        )
                        .into_any_element(),
                )
            }))
    }

    fn overflow_menu(&self, id: PanelId, trigger: Button, cx: &Context<Self>) -> impl IntoElement + use<> {
        let work = cx.weak_entity();
        trigger.dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, cx| {
            let Some(entity) = work.upgrade() else { return menu };
            let view = entity.read(cx);
            let Some(panel) = view.layout.panel(id) else { return menu };
            let Some(scroll) = view.scrolls.get(&id) else { return menu };
            let viewport = scroll.bounds();
            let offset = scroll.offset().x;
            let mut menu = menu.scrollable(true).accessibility_label("Hidden Tabs");
            for (index, &item) in panel.items().iter().enumerate() {
                let Some(bounds) = scroll.bounds_for_item(child_of(panel, index)) else {
                    continue;
                };
                if bounds.left() + offset >= viewport.left() - px(0.5)
                    && bounds.right() + offset <= viewport.right() + px(0.5)
                {
                    continue;
                }
                let look = view.tabs[&item].item.tab(cx);
                let label = match look.description {
                    Some(description) => format!("{}  {}", look.label, description),
                    None => look.label,
                };
                let work = work.clone();
                let name = label.clone();
                let entry = PopupMenuItem::element(move |_, _| {
                    div()
                        .id(("tab-overflow-item", item.0))
                        .test_support()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(name.clone())
                })
                .accessibility_label(label)
                .on_click(move |_, _, cx| {
                    let _ = work.update(cx, |work, cx| {
                        if work.panel_of(item) == Some(id) {
                            work.select(item, cx);
                        }
                    });
                });
                menu = menu.item(match look.lead {
                    Some(contract::TabLead::Icon(icon) | contract::TabLead::Waiting(icon)) => {
                        entry.icon(Icon::new(icon))
                    }
                    _ => entry,
                });
            }
            menu
        })
    }

    /// Read the scroll extent after layout, discounting the room the overflow button itself takes.
    fn watch_tab_overflow(
        &self,
        panel: PanelId,
        scroll: &ScrollHandle,
        shown: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let scroll = scroll.clone();
        let work = cx.weak_entity();
        canvas(
            move |_, window, cx| {
                let button = if shown { OVERFLOW_WIDTH } else { 0. };
                let overflowing = scroll.max_offset().x > px(button + 0.5);
                if overflowing != shown {
                    window.defer(cx, move |_, cx| {
                        let _ = work.update(cx, |work, cx| {
                            if overflowing {
                                work.overflowing_tabs.insert(panel);
                                work.action_focus.entry((panel, OVERFLOW)).or_insert_with(|| cx.focus_handle());
                                work.reveal_active(panel);
                            } else {
                                work.overflowing_tabs.remove(&panel);
                            }
                            cx.notify();
                        });
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_0()
    }

    /// Records where the control with this focus is painted, for Shift+F10.
    pub(super) fn track_bounds(&self, focus: &FocusHandle) -> impl IntoElement + use<> {
        let (focus, controls) = (focus.clone(), self.strip_controls.clone());
        canvas(move |bounds, _, _| controls.borrow_mut().push((focus.clone(), bounds)), |_, _, _, _| {})
            .absolute()
            .top_0()
            .left_0()
            .size_full()
    }
}

/// Soften clipped tabs without covering the scrollbar or taking pointer events from the strip.
fn tab_edge_fades(scroll: &ScrollHandle) -> impl IntoElement + use<> {
    let scroll = scroll.clone();
    canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            let viewport = scroll.bounds();
            let width = px(EDGE_FADE_WIDTH).min(viewport.size.width / 2.);
            let height = viewport.size.height - px(2. * TAB_INSET_Y);
            let scrolled = -scroll.offset().x;
            let chrome: Hsla = rgb(theme::BG_CHROME).into();
            let solid = linear_color_stop(chrome, 0.);
            let clear = linear_color_stop(chrome.opacity(0.), 1.);
            for (more, left, angle) in
                [(scrolled, viewport.left(), 90.), (scroll.max_offset().x - scrolled, viewport.right() - width, 270.)]
            {
                if more > px(0.5) {
                    let bounds = Bounds::new(point(left, viewport.top() + px(TAB_INSET_Y)), size(width, height));
                    window.paint_quad(fill(bounds, linear_gradient(angle, solid, clear)));
                }
            }
        },
    )
    .absolute()
    .size_0()
}

/// Empty strip for every click and drop: it has no handler of its own.
fn gap_after_temporary() -> AnyElement {
    div()
        .id("tab-gap")
        .test_support()
        .w(px(GAP))
        .h(px(STRIP_HEIGHT))
        .flex_none()
        .border_b_1()
        .border_color(rgb(theme::BORDER))
        .into_any_element()
}
