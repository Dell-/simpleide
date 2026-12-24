//! The look of the Markdown preview: the page, its headings, quotes and tables, and the code of a fence in
//! the colours the editor gives that language.

use std::ops::Range;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};

use gpui_kit::base::text::{CodeBlock, TextView, TextViewStyle};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;

use super::surface;
use crate::highlighter;

type Colours = dyn Fn(&CodeBlock) -> Vec<(Range<usize>, HighlightStyle)> + Send + Sync;

/// One for all previews: the kit colours a fence again when it gets another highlighter.
static COLOURS: LazyLock<Arc<Colours>> = LazyLock::new(|| {
    Arc::new(|block| {
        let picked = block.lang().and_then(|info| highlighter::of_fence(&info));
        picked.map_or_else(Vec::new, |picked| highlighter::runs(picked, &block.code()))
    })
});

/// The page of `text`; its local images are looked for from `folder`.
pub(super) fn page(text: String, folder: PathBuf, cx: &App) -> impl IntoElement {
    div()
        .w_full()
        .max_w(px(theme::PREVIEW_WIDTH))
        .mx_auto()
        .px_6()
        .pt_2()
        .pb_8()
        .text_size(px(theme::PREVIEW_TEXT_SIZE))
        .line_height(relative(1.6))
        .child(
            TextView::markdown("markdown-preview-text", text)
                .style(style(cx))
                .shared_code_block_highlighter(COLOURS.clone())
                .image_source(move |uri| surface::local_image(&folder, uri)),
        )
}

fn style(cx: &App) -> TextViewStyle {
    let part = StyleRefinement::default;
    let mono = cx.theme().mono_font_family.clone();
    let mut code = part()
        .rounded(px(6.))
        .border_color(rgb(theme::BORDER))
        .font_family(mono.clone())
        .text_size(px(theme::PREVIEW_CODE_SIZE))
        .line_height(relative(1.5))
        .whitespace_nowrap();
    // A long line of code and a wide table move sideways in their own frame.
    code.overflow.x = Some(Overflow::Scroll);
    let mut table = part().rounded(px(6.)).border_color(rgb(theme::INPUT_BORDER));
    table.overflow.x = Some(Overflow::Scroll);
    TextViewStyle::default()
        .with_dark(true)
        .with_foreground(rgb(theme::FG).into())
        .with_muted_foreground(rgb(theme::FG_MUTED).into())
        .with_strong(HighlightStyle { color: Some(rgb(theme::FG_STRONG).into()), ..HighlightStyle::default() })
        .with_link(rgb(theme::LINK).into())
        .with_selection(rgb(theme::SELECTION).into())
        .with_border(rgb(theme::INPUT_BORDER).into())
        .with_code_background(rgb(theme::CODE_BLOCK).into())
        .with_paragraph_gap(rems(0.9))
        .with_heading(heading)
        .with_code_block(code)
        .with_inline_code_style(
            part()
                .font_family(mono)
                .text_size(px(theme::PREVIEW_CODE_SIZE))
                .text_color(rgb(theme::PREVIEW_CODE))
                .bg(rgb(theme::INPUT_BG))
                .rounded(px(4.))
                .px(px(4.))
                // Given, so that the ground follows the line's height: by itself the kit takes the height of a capital, which
                // some mono fonts do not tell.
                .py(px(1.)),
        )
        .with_blockquote_style(
            part()
                .border_l(px(3.))
                .border_color(rgb(theme::ACCENT))
                .bg(rgb(theme::CODE_BLOCK))
                .rounded_r(px(4.))
                .px_4()
                .py_2(),
        )
        .with_table(table)
        .with_table_head(
            part().bg(rgb(theme::LIST_HOVER)).text_color(rgb(theme::FG_STRONG)).font_weight(FontWeight::SEMIBOLD),
        )
        .with_table_row_hover(rgb(theme::CODE_BLOCK).into())
}

/// The two upper levels part the page with a line under them.
fn heading(level: u8) -> StyleRefinement {
    let size = match level {
        1 => 28.,
        2 => 21.,
        3 => 17.5,
        4 => 15.5,
        _ => 14.,
    };
    let look = StyleRefinement::default().text_size(px(size)).font_weight(FontWeight::SEMIBOLD);
    match level {
        1 | 2 => look
            .text_color(rgb(theme::FG_STRONG))
            .pb(px(6.))
            .mb(px(12.))
            .border_b_1()
            .border_color(rgb(theme::INPUT_BORDER)),
        6 => look.text_color(rgb(theme::FG_MUTED)),
        _ => look.text_color(rgb(theme::FG_STRONG)),
    }
}
