//! A tab dragged to another place in its strip. Followed by hand, not by gpui's `on_drag`: that one starts
//! after 2 px and takes the click with it.

use std::time::{Duration, Instant};

use gpui_kit::*;
use layout::{ItemId, Panel, PanelId};

use super::WorkArea;
use super::tab_item::PREVIEW_ROOM;
use super::tab_motion::{Lift, Pose};
use super::tab_strip::{GAP, STRIP_HEIGHT, child_of};
use crate::shortcuts::Shortcuts;

/// The movement that tells a drag from a click.
const THRESHOLD: f64 = 4.;
/// How far above and below its strip a held tab's pointer still counts as over it: a long sideways pull drifts. Every
/// kind's least panel height is far more than this, so no other strip is ever within reach.
const STRIP_REACH: f32 = 16.;
/// A held tab this near an edge of the strip's tabs, or beyond it, scrolls them.
const SCROLL_EDGE: f32 = 32.;
const SCROLL_STEP: f32 = 10.;
const SCROLL_INTERVAL: Duration = Duration::from_millis(16);

/// A tab pressed with the primary button, until the button is released.
pub(super) struct TabDrag {
    item: ItemId,
    from: Point<Pixels>,
    /// From the tab's left edge to the point it was taken by.
    grab: Pixels,
    /// The focus before the press, which moves it to the tab: a drag that moves nothing puts it back.
    focused: Option<FocusHandle>,
    phase: Phase,
}

enum Phase {
    Pressed,
    Dragging { at: Point<Pixels>, scrolling: Option<Task<()>>, _escape: Subscription },
    /// Given up with the button still held: its release is not a click.
    Ended,
}

/// Where a drop would put the held tab: before the tab now at `gap` (the tab count: after the last).
struct Place {
    panel: PanelId,
    from: usize,
    gap: usize,
}

impl WorkArea {
    pub(super) fn press_tab(&mut self, item: ItemId, at: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        let pinned = self.panel_of(item).and_then(|id| self.layout.panel(id)).is_some_and(|p| p.is_pinned(item));
        // A name field closes with this press, so there is nothing to give the focus back to.
        let focused = Shortcuts::real_focus(window.focused(cx), cx).filter(|_| self.renaming.is_none());
        let grab = self.slot_of(item).map_or(px(0.), |(slot, scroll)| at.x - scroll.x - slot.left());
        self.tab_drag = (!pinned).then_some(TabDrag { item, from: at, grab, focused, phase: Phase::Pressed });
        // A press acts on the tabs' places, so it is shown them.
        self.slides.end();
        cx.notify();
    }

    /// The press was on a control of the tab, which starts no drag.
    pub(super) fn forget_press(&mut self) {
        self.tab_drag = None;
    }

    pub(super) fn is_dragging_tab(&self) -> bool {
        self.tab_drag.as_ref().is_some_and(|drag| matches!(drag.phase, Phase::Dragging { .. }))
    }

    /// Whether a tab is drawn over its neighbours: held, or on its way from the hand to its place.
    pub(crate) fn carries_tab(&self, now: Instant) -> bool {
        self.is_dragging_tab() || self.slides.carrying(now)
    }

    /// `item` closes: a drag of it ends, and no drag gives the focus back to it.
    pub(super) fn end_drag_of(&mut self, item: ItemId, cx: &App) {
        let own = self.focus_of(item, cx);
        self.slides.end();
        let Some(drag) = &mut self.tab_drag else { return };
        drag.focused = drag.focused.take().filter(|focus| Some(focus) != own.as_ref());
        if drag.item == item {
            self.end_drag();
        }
    }

    fn end_drag(&mut self) {
        let Some(drag) = &mut self.tab_drag else { return };
        if matches!(drag.phase, Phase::Dragging { .. }) {
            match drag.focused.take() {
                Some(focus) => self.restore = Some(focus),
                None => self.refocus = true,
            }
        }
        drag.phase = Phase::Ended;
    }

    fn drag_tab_to(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The release was never delivered.
        if event.pressed_button != Some(MouseButton::Left) {
            self.end_drag();
            self.tab_drag = None;
            cx.notify();
            return;
        }
        let Some(drag) = &mut self.tab_drag else { return };
        match &mut drag.phase {
            Phase::Pressed if (event.position - drag.from).magnitude() >= THRESHOLD => {
                drag.phase = Phase::Dragging { at: event.position, scrolling: None, _escape: escape_ends_drag(window, cx) };
            }
            Phase::Dragging { at, .. } => *at = event.position,
            _ => return,
        }
        self.scroll_under_drag(cx);
        cx.notify();
    }

    /// Whether the release ends a drag, and so is no click. On the pressed tab itself it is one: the hand shook.
    fn release_tab(&mut self, cx: &mut Context<Self>) -> bool {
        let place = self.drop_place();
        let Some(drag) = &self.tab_drag else { return false };
        let (item, click) = (drag.item, matches!(drag.phase, Phase::Pressed) || place.is_none() && self.over_own_tab());
        let over_strip = self.over_own_strip().is_some();
        cx.notify();
        if let Some(place) = place {
            let index = place.gap - usize::from(place.gap > place.from);
            self.slide_to_order(item, &place, cx.background_executor().now());
            self.layout.move_item(item, place.panel, index);
            self.select(item, cx);
        } else if !click && over_strip {
            self.select(item, cx);
        } else if !click {
            self.end_drag();
        }
        self.tab_drag = None;
        !click
    }

    fn over_own_strip(&self) -> Option<(ItemId, PanelId, Point<Pixels>)> {
        let drag = self.tab_drag.as_ref()?;
        let Phase::Dragging { at, .. } = drag.phase else { return None };
        let panel = self.panel_of(drag.item)?;
        let (_, rect) = *self.placement().panels.iter().find(|(id, _)| *id == panel)?;
        let origin = self.field.origin + point(px(rect.x), px(rect.y - STRIP_REACH));
        let strip = Bounds::new(origin, size(px(rect.w), px(STRIP_HEIGHT + 2. * STRIP_REACH)));
        strip.contains(&at).then_some((drag.item, panel, at))
    }

    fn over_own_tab(&self) -> bool {
        let over = || {
            let (item, id, at) = self.over_own_strip()?;
            let scroll = self.scrolls.get(&id)?;
            let shown = scroll.bounds().contains(&at);
            let (slot, _) = self.slot_of(item)?;
            Some(shown && slot.contains(&(at - scroll.offset())))
        };
        over().unwrap_or(false)
    }

    /// The tab's place in the layout, before the strip's scroll, and that scroll.
    fn slot_of(&self, item: ItemId) -> Option<(Bounds<Pixels>, Point<Pixels>)> {
        let panel = self.layout.panel(self.panel_of(item)?)?;
        let scroll = self.scrolls.get(&panel.id())?;
        let index = panel.items().iter().position(|tab| *tab == item)?;
        Some((scroll.bounds_for_item(child_of(panel, index))?, scroll.offset()))
    }

    /// How far each slot of the panel moves, in the panel's order, when `item` is dropped at `place`.
    fn moves(&self, item: ItemId, place: &Place) -> Option<Vec<Pixels>> {
        let panel = self.layout.panel(place.panel)?;
        let scroll = self.scrolls.get(&place.panel)?;
        let slots = (0..panel.items().len()).map(|n| scroll.bounds_for_item(child_of(panel, n)));
        let slots: Vec<_> = slots.collect::<Option<_>>()?;
        let mut order: Vec<_> = (0..slots.len()).collect();
        order.remove(place.from);
        order.insert(place.gap - usize::from(place.gap > place.from), place.from);
        // A temporary tab that is dropped elsewhere stops being one, and its gap goes.
        let temporary = panel.preview().filter(|preview| *preview != item);
        let mut x = slots.first()?.left();
        let mut moves = vec![px(0.); slots.len()];
        for n in order {
            moves[n] = x - slots[n].left();
            x += slots[n].size.width;
            if panel.preview() == Some(item) && n == place.from {
                x -= px(PREVIEW_ROOM);
            }
            if temporary == Some(panel.items()[n]) {
                x += px(GAP);
            }
        }
        Some(moves)
    }

    fn slide_to_order(&mut self, item: ItemId, place: &Place, now: Instant) {
        let (Some(moves), Some(panel)) = (self.moves(item, place), self.layout.panel(place.panel)) else { return };
        for (tab, by) in panel.items().iter().zip(moves) {
            self.slides.slot_moves(*tab, by, now);
        }
    }

    /// The held tab's left edge in the layout, before the strip's scroll: the point it was taken by stays under the
    /// pointer at `x`, as far as the shown places it may take reach.
    fn held_left(&self, panel: &Panel, item: ItemId, x: Pixels) -> Option<Pixels> {
        let grab = self.tab_drag.as_ref()?.grab;
        let (slot, offset) = self.slot_of(item)?;
        let area = self.scrolls.get(&panel.id())?.bounds();
        let (first, _) = self.slot_of(*panel.items().get(panel.first_place(item))?)?;
        let (last, _) = self.slot_of(*panel.items().last()?)?;
        let low = first.left().max(area.left() - offset.x);
        let high = last.right().min(area.right() - offset.x) - slot.size.width;
        Some((x - offset.x - grab).min(high).max(low))
    }

    /// How the panel's tabs are drawn in this frame, in the panel's order, and whether any of them is still sliding.
    pub(super) fn tab_poses(&self, panel: &Panel, now: Instant) -> (Vec<Pose>, bool) {
        let held = self.tab_drag.as_ref().filter(|drag| matches!(drag.phase, Phase::Dragging { .. }));
        let held = held.map(|drag| drag.item);
        let over = self.over_own_strip().filter(|(_, id, _)| *id == panel.id());
        let moves = over.and_then(|(item, _, _)| self.moves(item, &self.drop_place()?));
        let shown = self.scrolls.get(&panel.id()).map(ScrollHandle::bounds).unwrap_or_default();
        let mut sliding = false;
        let poses = panel.items().iter().enumerate().map(|(n, &item)| {
            if let Some((_, _, at)) = over.filter(|(held, _, _)| *held == item)
                && let Some(left) = self.held_left(panel, item, at.x)
                && let Some((slot, _)) = self.slot_of(item)
            {
                let (shift, moving) = self.slides.carry(item, left - slot.left(), now);
                sliding |= moving;
                return Pose { shift, lift: Lift::Lifted, shown };
            }
            let to = moves.as_ref().map_or(px(0.), |moves| moves[n]);
            let (shift, moving, carried) = self.slides.towards(item, to, held == Some(item), now);
            sliding |= moving;
            let lift = match () {
                () if held == Some(item) => Lift::Faded,
                () if carried => Lift::Above,
                () => Lift::Level,
            };
            Pose { shift, lift, shown }
        });
        let poses = poses.collect();
        (poses, sliding)
    }

    /// `None` where a release would change nothing. A neighbour gives way when the held tab's leading edge passes the
    /// middle of its place in the layout, so the room made is the one nearest to the held tab.
    fn drop_place(&self) -> Option<Place> {
        let (item, id, at) = self.over_own_strip()?;
        let panel = self.layout.panel(id)?;
        let scroll = self.scrolls.get(&id)?;
        let from = panel.items().iter().position(|tab| *tab == item)?;
        let left = self.held_left(panel, item, at.x)?;
        let right = left + self.slot_of(item)?.0.size.width;
        let middle = |n| scroll.bounds_for_item(child_of(panel, n)).map(|slot| slot.center().x);
        let after = (from + 1..panel.items().len()).map_while(middle).take_while(|middle| *middle < right).count();
        let before = (panel.first_place(item)..from).rev().map_while(middle).take_while(|middle| *middle > left).count();
        let gap = if after > 0 { from + 1 + after } else { from - before };
        (gap != from && gap != from + 1).then_some(Place { panel: id, from, gap })
    }

    fn scrolled_offset(&self) -> Option<(ScrollHandle, Point<Pixels>)> {
        let (_, panel, at) = self.over_own_strip()?;
        let scroll = self.scrolls.get(&panel)?;
        let area = scroll.bounds();
        let step = if at.x < area.left() + px(SCROLL_EDGE) {
            px(SCROLL_STEP)
        } else if at.x > area.right() - px(SCROLL_EDGE) {
            px(-SCROLL_STEP)
        } else {
            return None;
        };
        let offset = scroll.offset();
        let x = (offset.x + step).clamp(-scroll.max_offset().x, Pixels::ZERO);
        (x != offset.x).then(|| (scroll.clone(), point(x, offset.y)))
    }

    /// Scrolls on for as long as the tab is held near an edge: a still pointer sends no events.
    fn scroll_under_drag(&mut self, cx: &mut Context<Self>) {
        if self.scrolled_offset().is_none() {
            return;
        }
        let Some(TabDrag { phase: Phase::Dragging { scrolling, .. }, .. }) = &mut self.tab_drag else { return };
        if scrolling.is_some() {
            return;
        }
        *scrolling = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(SCROLL_INTERVAL).await;
                let moved = this.update(cx, |work, cx| {
                    let Some((scroll, offset)) = work.scrolled_offset() else {
                        if let Some(TabDrag { phase: Phase::Dragging { scrolling, .. }, .. }) = &mut work.tab_drag {
                            *scrolling = None;
                        }
                        return false;
                    };
                    scroll.set_offset(offset);
                    cx.notify();
                    true
                });
                if !moved.unwrap_or(false) {
                    break;
                }
            }
        }));
    }
}

/// Escape ends the drag and reaches nothing else: neither the shell nor the editor.
fn escape_ends_drag(window: &Window, cx: &mut Context<WorkArea>) -> Subscription {
    let own = window.window_handle();
    let work = cx.weak_entity();
    cx.intercept_keystrokes(move |event, window, cx| {
        if event.keystroke.key == "escape" && window.window_handle() == own {
            cx.stop_propagation();
            work.update(cx, |work, cx| {
                work.end_drag();
                cx.notify();
            })
            .ok();
        }
    })
}

/// While a tab is held, the pointer is followed wherever it goes. Painted after the panels, so that the tabs have seen a
/// release before it is kept from their click handlers.
pub(super) fn follow_pointer(work: Entity<WorkArea>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, _, window, cx| {
            if work.read(cx).is_dragging_tab() {
                window.set_window_cursor_style(CursorStyle::ClosedHand);
            }
            let moved = work.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase.capture() {
                    moved.update(cx, |work, cx| work.drag_tab_to(event, window, cx));
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase.capture() && event.button == MouseButton::Left && work.update(cx, |work, cx| work.release_tab(cx)) {
                    cx.stop_propagation();
                }
            });
        },
    )
    .absolute()
}
