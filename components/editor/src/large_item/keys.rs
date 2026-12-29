//! What the large view's navigation keys do; `crate::shortcuts` gives their keys.

use editor::large::Reach;
use gpui_kit::component::input::{Escape, Search};
use gpui_kit::*;

use super::LargeView;

actions!(editor_large, [LineUp, LineDown, PageUp, PageDown, First, Last]);
actions!(
    editor_large,
    [
        SelectAll,
        Copy,
        SelectUp,
        SelectDown,
        SelectPageUp,
        SelectPageDown,
        SelectHome,
        SelectEnd,
        SelectFirst,
        SelectLast
    ]
);

pub(crate) const CONTEXT: &str = "LargeText";

fn on(view: &Entity<LargeView>, act: fn(&mut LargeView, &mut Context<LargeView>)) -> impl Fn(&mut App) + 'static {
    let view = view.clone();
    move |cx: &mut App| view.update(cx, act)
}

/// `element` with the view's context and keys, to be the element that holds the focus.
pub(crate) fn with_keys<E: InteractiveElement>(element: E, view: &Entity<LargeView>) -> E {
    let (up, down) = (on(view, |view, cx| view.scroll(-1, cx)), on(view, |view, cx| view.scroll(1, cx)));
    let (page_up, page_down) = (on(view, |view, cx| view.page(-1, cx)), on(view, |view, cx| view.page(1, cx)));
    let (first, last) = (on(view, LargeView::first), on(view, LargeView::last));
    let element = find_keys(selection_keys(element, view), view);
    element
        .key_context(CONTEXT)
        .on_action(move |_: &LineUp, _, cx| up(cx))
        .on_action(move |_: &LineDown, _, cx| down(cx))
        .on_action(move |_: &PageUp, _, cx| page_up(cx))
        .on_action(move |_: &PageDown, _, cx| page_down(cx))
        .on_action(move |_: &First, _, cx| first(cx))
        .on_action(move |_: &Last, _, cx| last(cx))
}

fn find_keys<E: InteractiveElement>(element: E, view: &Entity<LargeView>) -> E {
    let (opened, closed) = (view.clone(), view.clone());
    element
        .on_action(move |_: &Search, window, cx| opened.update(cx, |view, cx| view.open_find(window, cx)))
        .on_action(move |_: &Escape, window, cx| {
            if closed.read(cx).shown_bar().is_some() {
                closed.update(cx, |view, cx| view.close_find(window, cx));
            } else {
                cx.propagate();
            }
        })
}

fn selection_keys<E: InteractiveElement>(element: E, view: &Entity<LargeView>) -> E {
    let (all, copy) = (on(view, LargeView::select_all), on(view, LargeView::copy));
    let up = on(view, |view, cx| view.extend(Reach::Rows(-1), cx));
    let down = on(view, |view, cx| view.extend(Reach::Rows(1), cx));
    let (page_up, page_down) =
        (on(view, |view, cx| view.extend_page(-1, cx)), on(view, |view, cx| view.extend_page(1, cx)));
    let home = on(view, |view, cx| view.extend(Reach::LineStart, cx));
    let end = on(view, |view, cx| view.extend(Reach::LineEnd, cx));
    let first = on(view, |view, cx| view.extend_to_edge(false, cx));
    let last = on(view, |view, cx| view.extend_to_edge(true, cx));
    element
        .on_action(move |_: &SelectAll, _, cx| all(cx))
        .on_action(move |_: &Copy, _, cx| copy(cx))
        .on_action(move |_: &SelectUp, _, cx| up(cx))
        .on_action(move |_: &SelectDown, _, cx| down(cx))
        .on_action(move |_: &SelectPageUp, _, cx| page_up(cx))
        .on_action(move |_: &SelectPageDown, _, cx| page_down(cx))
        .on_action(move |_: &SelectHome, _, cx| home(cx))
        .on_action(move |_: &SelectEnd, _, cx| end(cx))
        .on_action(move |_: &SelectFirst, _, cx| first(cx))
        .on_action(move |_: &SelectLast, _, cx| last(cx))
}
