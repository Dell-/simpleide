//! The two sliders of a large view over the kit's scrollbar, which knows only pixels: the shares of the file are put
//! into them before each frame, and what the user drags is taken back out.

use std::cell::RefCell;
use std::rc::Rc;

use editor::large::scroll::Thumb;
use gpui_kit::base::ScrollbarHandle;
use gpui_kit::*;

#[derive(Default)]
struct State {
    viewport: Bounds<Pixels>,
    content: Size<Pixels>,
    offset: Point<Pixels>,
    dragged: Option<Point<Pixels>>,
}

#[derive(Clone, Default)]
pub(super) struct Bar(Rc<RefCell<State>>);

impl Bar {
    /// Shows `thumb` on the vertical slider of a view of `viewport`.
    pub(super) fn show_down(&self, viewport: Bounds<Pixels>, thumb: Thumb) {
        let height = f32::from(viewport.size.height);
        let content = (f64::from(height) / thumb.size.max(f64::EPSILON)) as f32;
        let offset = -(thumb.position * f64::from(content)) as f32;
        self.show(viewport, size(viewport.size.width, px(content)), point(px(0.), px(offset)));
    }

    /// Shows the place `x` of `max` on the horizontal slider of a view of `viewport`.
    pub(super) fn show_across(&self, viewport: Bounds<Pixels>, x: Pixels, max: Pixels) {
        let content = size(viewport.size.width + max, viewport.size.height);
        self.show(viewport, content, point(-x, px(0.)));
    }

    fn show(&self, viewport: Bounds<Pixels>, content: Size<Pixels>, offset: Point<Pixels>) {
        let mut state = self.0.borrow_mut();
        state.viewport = viewport;
        state.content = content;
        state.offset = offset;
    }

    /// The share of the content above the view where the user put the thumb, once per drag step.
    pub(super) fn dragged_down(&self) -> Option<f64> {
        let mut state = self.0.borrow_mut();
        let offset = state.dragged.take()?;
        Some(f64::from(f32::from(-offset.y)) / f64::from(f32::from(state.content.height)).max(1.))
    }

    pub(super) fn dragged_across(&self) -> Option<Pixels> {
        self.0.borrow_mut().dragged.take().map(|offset| -offset.x)
    }
}

impl ScrollbarHandle for Bar {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.0.borrow().viewport
    }

    fn offset(&self) -> Point<Pixels> {
        self.0.borrow().offset
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        let mut state = self.0.borrow_mut();
        state.offset = offset;
        state.dragged = Some(offset);
    }

    fn content_size(&self) -> Size<Pixels> {
        self.0.borrow().content
    }
}
