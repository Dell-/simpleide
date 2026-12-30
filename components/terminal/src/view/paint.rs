//! How the terminal's canvas paints a `terminal::Frame`.

use std::cell::{Cell, OnceCell};

use gpui_kit::*;
use terminal::{CursorShape, Frame, Rgb, Session, Size};

use super::{FONT_SIZE, Grid, LINE_HEIGHT};

/// The width of a beam cursor and the height of an underline one.
const CURSOR_THICKNESS: f32 = 2.;

/// How the cursor is painted: a block that has no focus is a 1 px outline, every other look is filled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CursorLook {
    Filled(Bounds<Pixels>),
    Outline(Bounds<Pixels>),
}

/// The look of a cursor of `shape` over `cell`.
pub fn cursor_look(shape: CursorShape, focused: bool, cell: Bounds<Pixels>) -> CursorLook {
    match shape {
        CursorShape::Block if focused => CursorLook::Filled(cell),
        CursorShape::Block => CursorLook::Outline(cell),
        CursorShape::Beam => CursorLook::Filled(Bounds::new(cell.origin, size(px(CURSOR_THICKNESS), cell.size.height))),
        CursorShape::Underline => CursorLook::Filled(Bounds::new(
            point(cell.origin.x, cell.origin.y + cell.size.height - px(CURSOR_THICKNESS)),
            size(cell.size.width, px(CURSOR_THICKNESS)),
        )),
    }
}

fn color(rgb: Rgb) -> Hsla {
    gpui_kit::rgb((u32::from(rgb.0) << 16) | (u32::from(rgb.1) << 8) | u32::from(rgb.2)).into()
}

/// Resizes the session to the bounds, copies the frame (lock released), then paints it.
pub(super) fn paint(
    bounds: Bounds<Pixels>,
    session: &Session,
    grid: &Cell<Grid>,
    font_cache: &OnceCell<Font>,
    focused: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let base_font = font_cache.get_or_init(|| theme::mono_font(window)).clone();
    let font_size = px(FONT_SIZE);
    let text_system = window.text_system().clone();
    let font_id = text_system.resolve_font(&base_font);
    let cell_w = text_system.advance(font_id, font_size, 'm').map(|s| s.width).unwrap_or(px(8.));
    // Before the first layout the view has no area: no size to tell the shell yet.
    let Some(fit) =
        Size::fitting(f32::from(bounds.size.width), f32::from(bounds.size.height), f32::from(cell_w), LINE_HEIGHT)
    else {
        return;
    };
    let (cols, lines) = (usize::from(fit.cols), usize::from(fit.lines));
    let known = grid.get();
    if (known.cols, known.lines) != (cols, lines) {
        session.resize(fit);
    }
    let frame = session.frame();
    // The row above the first kept line pushes the last one out of the view.
    let down = if session.cut_line_shown() { LINE_HEIGHT } else { 0. };
    let origin = point(bounds.origin.x, bounds.origin.y + px(down));
    let now = Grid { origin, cell_width: cell_w, cols, lines, caret: frame.caret };
    grid.set(now);
    if focused && (known.origin, known.caret) != (now.origin, now.caret) {
        window.invalidate_character_coordinates();
    }
    let rows = Bounds::new(bounds.origin, size(bounds.size.width, px(LINE_HEIGHT * lines as f32)));
    window.with_content_mask(Some(ContentMask { bounds: rows }), |window| {
        paint_frame(&frame, origin, cell_w, &base_font, focused, window, cx);
    });
}

fn paint_frame(
    frame: &Frame,
    origin: Point<Pixels>,
    cell_w: Pixels,
    base_font: &Font,
    focused: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let text_system = window.text_system().clone();
    let line_h = px(LINE_HEIGHT);
    let cell_at = |row: usize, col: usize| point(origin.x + cell_w * col as f32, origin.y + line_h * row as f32);
    let cells = |row, col, n: usize| Bounds::new(cell_at(row, col), size(cell_w * n as f32, line_h));
    for run in &frame.background {
        window.paint_quad(fill(cells(run.row, run.col, run.cells), color(run.color)));
    }
    let selection_colour = rgba(if focused { theme::TERM_SEL } else { theme::TERM_SEL_INACTIVE });
    for span in &frame.selection {
        window.paint_quad(fill(cells(span.row, span.col, span.cells), selection_colour));
    }
    let cursor = frame.cursor.map(|cursor| {
        let cell = cells(cursor.row, cursor.col, cursor.cells);
        (cursor, cursor_look(cursor.shape, focused, cell))
    });
    match cursor.map(|(_, look)| look) {
        Some(CursorLook::Filled(bounds)) => {
            let colour = if focused { theme::FG } else { theme::TERM_CURSOR_INACTIVE };
            window.paint_quad(fill(bounds, rgb(colour)));
        }
        Some(CursorLook::Outline(bounds)) => window.paint_quad(outline(bounds, rgb(theme::FG), BorderStyle::Solid)),
        None => {}
    }
    for run in &frame.text {
        let mut run_font = base_font.clone();
        if run.style.bold {
            run_font.weight = FontWeight::BOLD;
        }
        if run.style.italic {
            run_font.style = FontStyle::Italic;
        }
        // An outline leaves the character under it as it is; a block would have inverted it (screen.rs).
        let uncovered = cursor
            .filter(|(cursor, look)| {
                matches!(look, CursorLook::Outline(_)) && (cursor.row, cursor.col) == (run.row, run.col)
            })
            .map(|(cursor, _)| color(cursor.text));
        let foreground = uncovered.unwrap_or_else(|| color(run.style.foreground));
        let text_run = TextRun {
            len: run.text.len(),
            font: run_font,
            color: foreground,
            background_color: None,
            underline: run.style.underline.then(|| UnderlineStyle {
                thickness: px(1.),
                color: Some(foreground),
                wavy: false,
            }),
            strikethrough: None,
        };
        // A forced width lays every glyph on the cell grid, whatever font it falls back to.
        let shaped = text_system.shape_line(run.text.clone().into(), px(FONT_SIZE), &[text_run], Some(cell_w));
        // A glyph that cannot be drawn is skipped; the rest of the screen still paints.
        let _ = shaped.paint(cell_at(run.row, run.col), line_h, TextAlign::Left, None, window, cx);
    }
}
