//! The loading bar, the one thing that moves.

use std::time::Duration;

use gpui_kit::*;

/// 2 px as wide as its parent, a 90 px segment sliding, 1.2 s a pass. It repaints for as long as it is drawn.
pub fn loading_bar() -> Div {
    let segment = div().absolute().top_0().h_full().w(px(90.)).bg(rgb(crate::ACCENT)).with_animation(
        "loading-bar",
        Animation::new(Duration::from_millis(1200)).repeat(),
        |segment, progress| segment.left(relative(progress)),
    );
    div().relative().overflow_hidden().w_full().h(px(2.)).child(segment)
}
