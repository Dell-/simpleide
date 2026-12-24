//! What the popups (panel list, split menu, restart question) share: the look of the box and the cursor
//! that skips disabled rows.

use gpui_kit::*;

use crate::{WIDGET_BG, WIDGET_BORDER};

/// The box of a popup: widget colours, border, rounded corners and a shadow. The backdrop, the anchoring and the
/// click-outside rule differ per popup and stay with each.
pub fn frame<E: Styled>(popup: E) -> E {
    popup.bg(rgb(WIDGET_BG)).border_1().border_color(rgb(WIDGET_BORDER)).rounded(px(4.)).shadow_lg()
}

/// Up and Down skip the disabled rows; at either end the cursor stays.
pub fn next_enabled(enabled: &[bool], from: Option<usize>, down: bool) -> Option<usize> {
    let is_enabled = |k: &usize| enabled[*k];
    let next = if down {
        (from.map_or(0, |k| k + 1)..enabled.len()).find(is_enabled)
    } else {
        (0..from.unwrap_or(enabled.len())).rev().find(is_enabled)
    };
    next.or(from)
}
