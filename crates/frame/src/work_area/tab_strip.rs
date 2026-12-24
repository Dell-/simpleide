//! A panel's tab strip: the tabs, then + and the kind's panel actions (Restart Terminal) pinned at the
//! right. A secondary click
//! anywhere on it, or Shift+F10 on a focused tab or +, opens the strip's menu (split_menu.rs).

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::FocusableExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::ShowContextMenu;
use gpui_kit::component::{Disableable as _, Selectable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use layout::{Panel, PanelId};

use super::drawn::Part;
use super::{NewAt, WorkArea, WorkAreaEvent};

pub(super) const STRIP_HEIGHT: f32 = 35.;
/// What sets the temporary tab apart from the next one.
pub(super) const GAP: f32 = 8.;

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
        let top_line = self.tab_top_line(id);
        let (poses, sliding) = self.tab_poses(panel, cx.background_executor().now());
        if sliding {
            window.request_animation_frame();
        }
        let mut tabs: Vec<_> = panel
            .items()
            .iter()
            .zip(poses)
            .map(|(item, pose)| {
                self.tab(panel, *item, *item == panel.active_item(), top_line, pose, window, cx).into_any_element()
            })
            .collect();
        if let Some(gap) = gap_child(panel) {
            tabs.insert(gap, gap_after_temporary());
        }
        let scroll = self.scrolls.get(&id).cloned().unwrap_or_default();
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
            .child(
                h_flex()
                    .id("tabs")
                    .test_support()
                    .track_scroll(&scroll)
                    .h(px(STRIP_HEIGHT))
                    .flex_shrink(1.)
                    .min_w_0()
                    .overflow_x_scroll()
                    .children(tabs),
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

    /// The colour of the line on top of the panel's active tab: the accent in the panel that has the keys.
    pub(super) fn tab_top_line(&self, panel: PanelId) -> u32 {
        theme::tab_top_line(self.layout.focus().is_some_and(|(focused, _)| focused == panel))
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

/// Empty strip for every click and drop: it has no handler of its own.
fn gap_after_temporary() -> AnyElement {
    div()
        .id("tab-gap")
        .test_support()
        .w(px(GAP))
        .h(px(STRIP_HEIGHT))
        .flex_none()
        .border_b_1()
        .border_r_1()
        .border_color(rgb(theme::BORDER))
        .into_any_element()
}
