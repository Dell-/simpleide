//! How the bar and the header of Compare are drawn, also where their room is short.

use gpui_kit::{Modifiers, Rgba, ScaledPixels, VisualTestContext, point, px, rgb, rgba};

use super::*;

impl Fixture {
    /// Rests the pointer on the first letters of the element's text for longer than a tooltip waits.
    pub(crate) fn rest_on(&self, id: impl Into<gpui_kit::ElementId>, cx: &mut TestAppContext) {
        let (x, y, width, height) = self.rect(id, cx);
        let mut pointer = VisualTestContext::from_window(self.window.into(), cx);
        pointer.simulate_mouse_move(point(px(x + (width / 2.).min(30.)), px(y + height / 2.)), None, Modifiers::default());
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        self.frame(cx);
    }

    /// The solid fills of the last frame that `wanted` takes, as (x, y, width, height), top to bottom.
    pub(crate) fn fills(&self, wanted: impl Fn(Rgba) -> bool, cx: &mut TestAppContext) -> Vec<Rect> {
        cx.update_window(self.window.into(), |_, window, _| {
            let scale = window.scale_factor();
            let at = |scaled: ScaledPixels| f64::from(scaled) as f32 / scale;
            let mut fills: Vec<Rect> = window
                .painted_quads()
                .iter()
                .filter(|quad| quad.background.as_solid().is_some_and(|fill| wanted(fill.into())))
                .map(|quad| {
                    let (origin, size) = (quad.bounds.origin, quad.bounds.size);
                    (at(origin.x), at(origin.y), at(size.width), at(size.height))
                })
                .collect();
            fills.sort_by(|a, b| a.1.total_cmp(&b.1));
            fills
        })
        .unwrap()
    }

    /// The first row and the number of rows of each band on a side that looks `DIFF_MISSING` on the editor's
    /// background, counted from the first line, which the typed x always marks as changed. Every fill of a band must
    /// take the side's whole width, so its gutter too.
    fn bands(&self, side: DiffSide, cx: &mut TestAppContext) -> Vec<(u32, u32)> {
        let (under, grey) = (rgb(theme::BG_MAIN), rgb(theme::DIFF_MISSING));
        let looks_grey = |fill: Rgba| {
            let off = |over: f32, under: f32, grey: f32| (under + (over - under) * fill.a - grey).abs() < 0.002;
            off(fill.r, under.r, grey.r) && off(fill.g, under.g, grey.g) && off(fill.b, under.b, grey.b)
        };
        let removed = rgba(theme::DIFF_REMOVED);
        let (_, top, _, row_height) = self.fills(|fill| fill == removed, cx)[0];
        // The bar is as wide as the view, and each side takes a half of it.
        let (bar_x, _, bar_width, _) = self.rect("notice-bar", cx);
        let width = bar_width / 2.;
        let x = if side == DiffSide::Original { bar_x } else { bar_x + width };
        let mut bands: Vec<(u32, u32)> = Vec::new();
        for (fill_x, y, fill_width, height) in self.fills(looks_grey, cx) {
            if (fill_x - x).abs() >= width / 2. {
                continue;
            }
            assert!((fill_x - x).abs() <= 1. && (fill_width - width).abs() <= 1., "{fill_x} {fill_width}: {x} {width}");
            let (row, rows) = ((y - top) / row_height, height / row_height);
            assert!((row - row.round()).abs() < 0.1 && (rows - rows.round()).abs() < 0.1, "at {row}, {rows} rows");
            let (row, rows) = (row.round() as u32, rows.round() as u32);
            match bands.last_mut() {
                Some(band) if band.0 + band.1 == row => band.1 += rows,
                _ => bands.push((row, rows)),
            }
        }
        bands
    }
}

// Breaks (bug): a missing line shown with no band, as the kit's faint fill, on the wrong side or row, without its
// gutter, or a band beside a changed line that has its equal.
#[gpui_kit::test]
fn a_side_without_a_line_of_the_other_shows_a_grey_band_as_high_as_the_missing_lines(cx: &mut TestAppContext) {
    // The first line differs (the typed x) and has its equal; two lines are only in the edits, one only on the disk.
    let (_guard, _path, app) = asked_about(cx, (1280., 800.), CHANGED, "a\nnew\nnewer\nb\nd\n", "a\nb\nc\nd\n");
    app.compare(cx);
    app.frame(cx);
    assert_eq!(app.bands(DiffSide::Original, cx), [(1, 2)]);
    assert_eq!(app.bands(DiffSide::Modified, cx), [(4, 1)]);
}

// Breaks (bug): no band where one side ends first, so the longer side's tail stands beside bare background.
#[gpui_kit::test]
fn lines_added_at_the_end_of_the_file_have_a_band_beside_them(cx: &mut TestAppContext) {
    let (_guard, _path, app) = asked_about(cx, (1280., 800.), CHANGED, "a\nlast\nmore\n", "a\n");
    app.compare(cx);
    app.frame(cx);
    assert_eq!(app.bands(DiffSide::Original, cx), [(1, 2)]);
    assert_eq!(app.bands(DiffSide::Modified, cx), []);
}

// Breaks (bug): the lead as grey as the words after it. That the bar gives this style to the lead alone is not tested.
#[gpui_kit::test]
fn the_lead_of_the_notice_is_white(cx: &mut TestAppContext) {
    let (_guard, _path, app) = asked(cx);
    let white = Some(colored(0xFFFF_FFFF));
    assert_eq!(app.compare(cx).lead, ("Comparing a.txt:".to_string(), white));
}

// Breaks (bug): the header wraps out of its 24 px row, or the cut time cannot be read at all.
#[gpui_kit::test]
fn the_header_is_one_line_and_its_cut_time_is_in_a_tooltip(cx: &mut TestAppContext) {
    let (_guard, _path, app) = asked_in(cx, (640., 400.), CHANGED - 365 * 24 * 3600);
    let header = app.compare(cx).header.0;
    assert_eq!(header, "On disk (changed 10 Dec 2025, 09:41)");
    let (_, _, _, height) = app.rect("compare-on-disk", cx);
    assert!(height < 24., "one line, not {height} px");
    assert!(!app.painted(cx).contains(&header));
    app.rest_on("compare-on-disk", cx);
    assert!(app.painted(cx).contains(&header), "{:?}", app.painted(cx));
}

// Breaks (bug): the bar stops short of the panel's edges, or its buttons are of another size or place.
#[gpui_kit::test]
fn the_bar_fills_the_panel_with_its_buttons_at_the_right(cx: &mut TestAppContext) {
    let (_guard, _path, app) = asked(cx);
    app.compare(cx);
    let (x, y, width, height) = app.rect("notice-bar", cx);
    let panel = app.panel_numbers(cx)[0];
    let (panel_x, _, panel_width, _) = app.panel_rect(panel, cx);
    assert_eq!((x, width, height), (panel_x, panel_width, 36.));
    let (bx, by, bw, bh) = app.rect("compare-back", cx);
    assert_eq!((bx + bw, by, bh), (x + width - 8., y + 4., 28.));
    app.rest_on("notice-text", cx);
    let painted = app.painted(cx);
    assert!(!painted.iter().any(|text| text.starts_with("Comparing a.txt:")), "a whole text has no tooltip: {painted:?}");
}

// Breaks (bug): in a narrow panel the buttons leave the text no room, or the cut text cannot be read.
#[gpui_kit::test]
fn a_narrow_bar_puts_its_buttons_in_a_second_row_and_tells_the_cut_text(cx: &mut TestAppContext) {
    let (_guard, _path, app) = asked_in(cx, (580., 400.), CHANGED);
    app.compare(cx);
    let (x, y, width, height) = app.rect("notice-bar", cx);
    assert!(width < 320., "the panel is {width} px wide");
    assert_eq!(height, 72.);
    let (ox, oy, _, _) = app.rect("compare-overwrite", cx);
    let (bx, by, bw, _) = app.rect("compare-back", cx);
    assert_eq!((oy, by, bx + bw), (y + 40., y + 40., x + width - 8.));
    assert!(ox >= x);
    app.rest_on("notice-text", cx);
    let whole = "Comparing a.txt: the disk's version (left) with your edits (right).";
    assert!(app.painted(cx).iter().any(|text| text == whole), "{:?}", app.painted(cx));
}

// Breaks (bug): the changed part of a line takes the kit's green and red, on which the text is hard to read.
#[gpui_kit::test]
fn the_changed_part_of_a_line_is_the_design_colour(cx: &mut TestAppContext) {
    let (_guard, _path, _app) = asked(cx);
    let (inserted, removed) = cx.update(|cx| {
        let theme = gpui_kit::component::Theme::global(cx);
        // The kit paints the part at this share of the two theme colours.
        (theme.success.opacity(0.3), theme.danger.opacity(0.3))
    });
    for (drawn, wanted) in [(inserted, 0x9CCC_2C33), (removed, 0xFF00_0033)] {
        let wanted = colored(wanted);
        let off = [drawn.h - wanted.h, drawn.s - wanted.s, drawn.l - wanted.l, drawn.a - wanted.a];
        assert!(off.iter().all(|by| by.abs() < 0.001), "{drawn:?} is not {wanted:?}");
    }
}

// Breaks (bug): differences far apart need scrolling through all the lines between them, or the hidden lines cannot be
// read.
#[gpui_kit::test]
fn unchanged_lines_are_folded_but_three_around_a_change_and_a_click_shows_them(cx: &mut TestAppContext) {
    let ours: Vec<String> = (1..=40).map(|line| format!("line {line}\n")).collect();
    let mut theirs = ours.clone();
    theirs[39] = "the last line, changed\n".into();
    let (_guard, _path, app) = asked_about(cx, (1280., 1000.), CHANGED, &ours.concat(), &theirs.concat());
    app.compare(cx);
    app.frame(cx);
    // The numbers name the lines: the kit does not tell a test the words of a line of source.
    let shows = |line: u32, cx: &mut TestAppContext| {
        app.painted(cx).contains(&format!("Select Modified line {line}"))
    };
    let folded = "Expand 32 unchanged lines".to_string();
    assert!(app.painted(cx).contains(&folded), "{:?}", app.painted(cx));
    for (line, shown) in [(1, true), (4, true), (5, false), (36, false), (37, true), (40, true)] {
        assert_eq!(shows(line, cx), shown, "line {line}: {:?}", app.painted(cx));
    }
    app.click(("expand", 4_usize), cx);
    app.frame(cx);
    assert!(shows(5, cx) && shows(20, cx), "{:?}", app.painted(cx));
    assert!(!app.painted(cx).contains(&folded));
}
