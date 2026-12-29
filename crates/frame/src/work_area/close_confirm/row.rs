//! Text and icon layout shared by the tab and window close questions.

use gpui_kit::component::{Icon, IconName, h_flex};
use gpui_kit::*;
use workbench::close_text;

const ROW_ICON_SIZE: f32 = 16.;
const ROW_ICON_GAP: f32 = 8.;
pub(super) const ROW_INSET: f32 = ROW_ICON_SIZE + ROW_ICON_GAP;

/// A row's line with the program's name in the mono face; the line as is when no name was read.
pub(crate) fn row_text(line: &str, running: &close_text::Running, window: &Window) -> StyledText {
    let text = StyledText::new(line.to_string());
    match row_runs(line, running, window) {
        Some(runs) => text.with_runs(runs),
        None => text,
    }
}

pub(super) fn row_runs(line: &str, running: &close_text::Running, window: &Window) -> Option<Vec<TextRun>> {
    let (close_text::Running::Front(Some(name)) | close_text::Running::Background(Some(name))) = running else {
        return None;
    };
    let rest = line.strip_prefix(name.as_str())?;
    let run = |len, font| TextRun { font, color: rgb(theme::FG).into(), ..window.text_style().to_run(len) };
    Some(vec![run(name.len(), theme::mono_font(window)), run(rest.len(), window.text_style().font())])
}

pub(crate) fn icon_row(icon: IconName, tint: u32, lines: impl IntoElement) -> impl IntoElement {
    h_flex()
        .gap(px(ROW_ICON_GAP))
        .items_start()
        .child(Icon::new(icon).w(px(ROW_ICON_SIZE)).h(px(ROW_ICON_SIZE)).mt(px(1.5)).flex_none().text_color(rgb(tint)))
        .child(div().id("close-question-text").test_support().flex_1().min_w_0().child(lines))
}
