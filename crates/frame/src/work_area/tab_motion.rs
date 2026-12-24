//! How a dragged tab and its neighbours are drawn: the look of the held tab and the slides. A tab's slot
//! keeps its place in the layout; only its face is drawn aside, so hit tests and drop targets never see a slide.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui_kit::component::{ActiveTheme as _, ThemeStyled as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use layout::ItemId;

const SLIDE: Duration = Duration::from_millis(120);
const OUTSIDE_OPACITY: f32 = 0.5;
const LIFT_BORDER: u32 = theme::ACCENT;

#[derive(Clone, Copy)]
pub(super) struct Pose {
    pub(super) shift: Pixels,
    pub(super) lift: Lift,
    /// The shown part of the strip's tabs, in the window.
    pub(super) shown: Bounds<Pixels>,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Lift {
    Level,
    /// On its way from the hand to its place: still over its neighbours.
    Above,
    Lifted,
    /// Held where a release changes nothing.
    Faded,
}

#[derive(Clone, Copy)]
struct Slide {
    from: Pixels,
    to: Pixels,
    start: Instant,
    /// The hand had this tab since it was last in its place.
    carried: bool,
    /// In the hand now: `from - to` is what is left to catch up with it.
    held: bool,
}

impl Slide {
    fn at(&self, now: Instant) -> Pixels {
        let left = 1. - (now.duration_since(self.start).as_secs_f32() / SLIDE.as_secs_f32()).min(1.);
        self.to - (self.to - self.from) * (left * left)
    }

    fn moves(&self, now: Instant) -> bool {
        self.from != self.to && now.duration_since(self.start) < SLIDE
    }
}

/// The faces that are not in their slots. A cell, because the strip learns where they belong while it draws.
#[derive(Default)]
pub(super) struct Slides(RefCell<HashMap<ItemId, Slide>>);

impl Slides {
    /// The face's shift in this frame on its way to `to`, whether it still moves, and whether it was carried. A new
    /// `to` starts from where the face is drawn now. The tab of the running drag is remembered also at rest in its
    /// place, so that its return to the hand is told from the drag's start.
    pub(super) fn towards(&self, item: ItemId, to: Pixels, dragged: bool, now: Instant) -> (Pixels, bool, bool) {
        let mut slides = self.0.borrow_mut();
        let still = Slide { from: px(0.), to: px(0.), start: now, carried: false, held: false };
        let mut slide = slides.get(&item).copied().unwrap_or(still);
        if slide.to != to {
            slide = Slide { from: slide.at(now), to, start: now, ..slide };
        }
        slide.held = false;
        let moves = slide.moves(now);
        if moves || to != px(0.) || dragged {
            slides.insert(item, slide);
        } else {
            slides.remove(&item);
        }
        (slide.at(now), moves, slide.carried && moves)
    }

    /// The face's shift while the hand has it at `shift`, and whether it still catches up: a tab that comes back to
    /// the hand slides there, the hand moving on meanwhile.
    pub(super) fn carry(&self, item: ItemId, shift: Pixels, now: Instant) -> (Pixels, bool) {
        let mut slides = self.0.borrow_mut();
        let slide = match slides.get(&item) {
            Some(slide) if slide.held => Slide { from: shift + (slide.from - slide.to), to: shift, ..*slide },
            other => {
                let from = other.map_or(shift, |slide| slide.at(now));
                Slide { from, to: shift, start: now, carried: true, held: true }
            }
        };
        slides.insert(item, slide);
        (slide.at(now), slide.moves(now))
    }

    /// The tab's slot is about to move by `by`: the face stays where it is drawn and slides to the new slot.
    pub(super) fn slot_moves(&self, item: ItemId, by: Pixels, now: Instant) {
        let mut slides = self.0.borrow_mut();
        let (drawn, carried) = slides.get(&item).map_or((px(0.), false), |slide| (slide.at(now), slide.carried));
        slides.insert(item, Slide { from: drawn - by, to: px(0.), start: now, carried, held: false });
    }

    /// Whether a face that was in the hand is still over its neighbours. One just let go has not been drawn since.
    pub(super) fn carrying(&self, now: Instant) -> bool {
        self.0.borrow().values().any(|slide| slide.carried && (slide.held || slide.moves(now)))
    }

    pub(super) fn end(&self) {
        self.0.borrow_mut().clear();
    }
}

pub(super) fn posed<E>(face: E, pose: Pose, active: bool, cx: &App) -> AnyElement
where
    E: Styled + ParentElement + IntoElement + 'static,
{
    let face = face.when(pose.shift != px(0.), |face| face.left(pose.shift));
    match pose.lift {
        Lift::Level => face.into_any_element(),
        Lift::Above => over_neighbours(face, pose.shown),
        Lift::Faded => over_neighbours(face.opacity(OUTSIDE_OPACITY), pose.shown),
        Lift::Lifted => {
            let radius = cx.theme().radius;
            let edge = div()
                .id("tab-lift")
                .test_support()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .border_1()
                .border_color(rgb(LIFT_BORDER))
                .rounded(radius);
            let face = face
                .popover_style(cx)
                .bg(rgb(theme::BG_MAIN))
                .text_color(rgb(if active { theme::FG_STRONG } else { theme::FG }))
                .child(edge);
            over_neighbours(face, pose.shown)
        }
    }
}

/// An invisible shadow. The software renderer compiles the shadow's shader at the first one a process draws, which
/// takes a seventh of a second; drawn while the pointer is over a tab, that is not the first frame of its first drag.
/// It is painted inside its parent, or gpui would clip it away and draw nothing.
pub(super) fn compile_shadow() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |bounds, _, window, _| {
            let shadow = BoxShadow {
                color: transparent_black(),
                offset: point(px(0.), px(0.)),
                blur_radius: px(1.),
                spread_radius: px(0.),
                inset: false,
            };
            let pixel = Bounds::new(bounds.origin, size(px(1.), px(1.)));
            window.paint_drop_shadows(pixel, Corners::default(), &[shadow]);
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Draws the face after its neighbours, cut at the sides of the strip's shown tabs and not above or below them, where
/// the lifted tab's shadow falls. gpui's `deferred` cuts nowhere.
fn over_neighbours(face: impl IntoElement, shown: Bounds<Pixels>) -> AnyElement {
    let mask = Bounds::new(point(shown.left(), px(0.)), size(shown.size.width, Pixels::MAX));
    OverNeighbours { face: Some(face.into_any_element()), mask: ContentMask { bounds: mask } }.into_any_element()
}

struct OverNeighbours {
    face: Option<AnyElement>,
    mask: ContentMask<Pixels>,
}

impl Element for OverNeighbours {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.face.as_mut().map(|face| face.request_layout(window, cx)).unwrap(), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) {
        if let Some(face) = self.face.take() {
            window.defer_draw(face, window.element_offset(), 0, Some(self.mask));
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }
}
