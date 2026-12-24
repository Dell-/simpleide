//! Two texts side by side, as the compare view and a proposed change show them: the kit's diff in the theme's colours.

use std::borrow::Cow;

use editor::compare;
use gpui_kit::component::diff::{
    Diff, DiffChangeIndicator, DiffDecoration, DiffFile, DiffHunkSeparator, DiffLineRange, DiffMode, DiffSide,
    DiffState,
};
use gpui_kit::*;

use crate::highlighter::{self, Picked};
use crate::notice_bar::one_line;

/// What the kit shows of the change from `old` to `new`, and the marks of the changed lines. `written` turns the patch,
/// line by line the same, into what is drawn. Scans both; run it on a
/// background executor.
pub(crate) fn diff(
    old: &str,
    new: &str,
    name: &str,
    picked: Option<Picked>,
    written: impl Fn(&str) -> Cow<'_, str>,
) -> Result<(Vec<DiffFile>, Vec<DiffDecoration>), String> {
    let patch = compare::patch(old, new, name);
    let files = DiffFile::parse(&written(&patch.text))
        .map_err(|error| format!("line {}: {}", error.line(), error.message()))?;
    // Without this the kit asks for colours only in the languages it knows itself.
    let files: Vec<DiffFile> = match picked {
        Some(picked) => files.into_iter().map(|file| file.with_language(picked.name())).collect(),
        None => files,
    };
    let file = files.first().map(|file| file.path().clone()).unwrap_or_default();
    let sides = [
        (DiffSide::Original, patch.removed, theme::DIFF_REMOVED),
        (DiffSide::Modified, patch.inserted, theme::DIFF_INSERTED),
    ];
    let marked = sides
        .into_iter()
        .flat_map(|(side, runs, color)| {
            let file = file.clone();
            runs.into_iter().map(move |run| {
                let lines = DiffLineRange::new(file.clone(), side, run.start, run.end - 1);
                DiffDecoration::new(lines).with_background(rgba(color))
            })
        })
        .collect();
    Ok((files, marked))
}

pub(crate) fn state(files: Vec<DiffFile>, picked: Option<Picked>, cx: &mut App) -> Entity<DiffState> {
    cx.new(|cx| {
        let state = DiffState::new(files, cx).with_mode(DiffMode::Split).with_context_lines(Some(3));
        match picked {
            Some(picked) => state.with_syntax_highlighter(move |_, text| highlighter::runs(picked, text)),
            None => state,
        }
    })
}

/// The line that names both sides: an element id and the words of each.
pub(crate) fn sides(left: (&'static str, SharedString), right: (&'static str, SharedString)) -> Div {
    let cell = |(id, words)| div().flex_1().min_w_0().px(px(12.)).child(one_line(id, words, Vec::new()));
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(24.))
        .border_b_1()
        .border_color(rgb(theme::BORDER))
        .text_size(px(12.))
        .text_color(rgb(theme::FG_MUTED))
        .child(cell(left).border_r_1().border_color(rgb(theme::BORDER)))
        .child(cell(right))
}

pub(crate) fn view(state: &Entity<DiffState>, marked: &[DiffDecoration], wrap: bool) -> Div {
    let diff = Diff::new(state)
        .header_visible(false)
        // The rows take the theme's colours, not the kit's.
        .change_background(false)
        .change_indicator(DiffChangeIndicator::None)
        .hunk_separator(DiffHunkSeparator::Simple)
        .decorations(marked.to_vec())
        .soft_wrap(wrap)
        .border_0()
        .size_full();
    let drawn = canvas(|_, _, _| (), |_, _, _, cx| contract::probe::stamp("compare_paint", cx));
    div().flex_1().min_h_0().child(diff).child(drawn.absolute().size_0())
}
