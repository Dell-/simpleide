//! Scrolling by the wheel and the sliders, jumps and `Reveal` in the large file view.

use std::collections::HashSet;

use editor_component::test_support::Limits;
use gpui_kit::px;

use super::large::{BLOCK, CAP, Release, folder_with, large_setup, numbered_lines, numbers, size_limit};
use super::large_support::{NOTCH_DOWN, SMALL_BLOCK, close, in_the_middle, share, step};
use super::*;

// Breaks (bug): a jump of the view when the scan finishes, a wheel that moves by lines the index does not know, a
// thumb that is not the view's share.
#[gpui_kit::test]
fn the_scroll_bar_goes_by_bytes_then_by_lines_without_moving_the_view(cx: &mut TestAppContext) {
    // Short lines then long ones: the share of bytes differs from the share of lines.
    let text = "s\n".repeat(1_000) + &("l".repeat(100) + "\n").repeat(1_000);
    let len = text.len() as u64;
    let (_guard, folder) = folder_with(&[("big.log", text.as_bytes())]);
    let app = opened(cx, &folder);
    let probe = large_setup(cx, size_limit(100), SMALL_BLOCK);
    let _release = Release(probe.clone());
    probe.hold(2_048, 0);
    app.open_kept(&folder.join("big.log"), cx);
    app.wait_for_rows(cx);
    app.wait_within(CAP, "the held scan", cx, |_, _| probe.reads().contains(&2_048));
    app.frame(cx);
    let full = app.full(cx);
    let shown = app.large_drawn(cx).rows.len() as u64;
    close(app.thumb(cx), 0., share(2 * shown - 1, len));

    app.wheel(NOTCH_DOWN, cx);
    step(&probe, 2_048);
    app.wait_for_top(6, cx);
    close(app.thumb(cx), share(6, len), share(2 * shown - 1, len));

    probe.release_all();
    app.wait_for_scan(cx);
    app.frame(cx);
    assert_eq!(app.large_top(cx), 6, "the view does not move");
    assert_eq!(app.large_drawn(cx).rows[0].number, Some(4));
    close(app.thumb(cx), share(3, 2_001), share(full, 2_001));
}

// Breaks (bug): a thumb that fills the track of a file of few long lines, a drag that cannot reach the rows a line
// continues on.
#[gpui_kit::test]
fn the_scroll_bar_reaches_the_rows_inside_very_long_lines(cx: &mut TestAppContext) {
    let text = "x".repeat(400_000) + "\n" + &"y".repeat(400_000) + "\nend\n";
    let len = text.len() as u64;
    let (_guard, folder) = folder_with(&[("big.log", text.as_bytes())]);
    let app = opened(cx, &folder);
    let probe = large_setup(cx, size_limit(100), SMALL_BLOCK);
    let _release = Release(probe.clone());
    // The rows read this block once; the scan waits at it.
    probe.hold(2_048, 1);
    app.open_kept(&folder.join("big.log"), cx);
    app.wait_for_rows(cx);
    app.wait_within(CAP, "the held scan", cx, |_, _| probe.reads().iter().filter(|at| **at == 2_048).count() == 2);
    app.frame(cx);
    let area = app.large_drawn(cx).area;
    let x = area.right() - px(5.);
    let (start, middle) = ((x, area.top() + px(5.)), (x, area.center().y));
    let inside = |top: u64| top > len / 4 && top < 3 * len / 4;

    app.drag(start, middle, cx);
    step(&probe, 2_048);
    app.wait_within(CAP, "a row in the middle", cx, |app, cx| inside(app.large_top(cx)));

    probe.release_all();
    app.wait_for_scan(cx);
    app.view_key("ctrl-home", cx);
    app.wait_for_top(0, cx);
    let thumb = app.thumb(cx);
    assert!(thumb.size < 0.5, "{thumb:?}");
    app.drag(start, middle, cx);
    app.wait_within(CAP, "a row in the middle", cx, |app, cx| inside(app.large_top(cx)));
    app.view_key("ctrl-end", cx);
    app.wait_for_row("the end", cx, |row| row.text == "end" && row.number == Some(3));
}

// Breaks (bug): a scan before the jump (a 4 GB file's first minute), a last line missing or an empty view after it.
#[gpui_kit::test]
fn the_end_is_shown_before_the_scan_reaches_it(cx: &mut TestAppContext) {
    for (final_break, drag) in [(true, false), (false, false), (true, true), (false, true)] {
        let mut text = numbered_lines(3_000);
        if !final_break {
            text.pop();
        }
        let len = text.len() as u64;
        let (_guard, folder) = folder_with(&[("big.log", text.as_bytes())]);
        let app = opened(cx, &folder);
        let probe = large_setup(cx, size_limit(100), SMALL_BLOCK);
        let _release = Release(probe.clone());
        probe.hold(1_024, 0);
        app.open_kept(&folder.join("big.log"), cx);
        app.wait_for_rows(cx);
        app.wait_within(CAP, "the held scan", cx, |_, _| probe.reads().contains(&1_024));
        app.frame(cx);
        let before = probe.reads().len();
        if drag {
            let area = app.large_drawn(cx).area;
            let x = area.right() - px(5.);
            app.drag((x, area.top() + px(10.)), (x, area.bottom() + px(200.)), cx);
        } else {
            app.view_key("ctrl-end", cx);
        }
        step(&probe, 1_024);
        let last = if final_break { "" } else { "line 3000" };
        let drawn = app.wait_for_row("the last row", cx, |row| row.text == last && row.number.is_none());
        let rows = &drawn.rows;
        assert_eq!(rows.last().unwrap().text, last, "final break {final_break}, drag {drag}");
        assert!(rows.iter().all(|row| row.number.is_none()), "{:?}", numbers(rows));
        let bottom = rows.last().unwrap().bounds.bottom();
        assert!(bottom <= drawn.area.bottom(), "the last row is whole");
        assert!(bottom + px(theme::EDITOR_LINE_HEIGHT) > drawn.area.bottom(), "and at the bottom");
        if final_break {
            assert_eq!(rows[rows.len() - 2].text, "line 3000");
        }
        let end = len - 2 * SMALL_BLOCK as u64;
        let read = probe.reads()[before..].to_vec();
        let tail: HashSet<u64> = read.iter().copied().filter(|offset| *offset >= end).collect();
        // The held scan's next block is the only other read.
        assert!((1..=2).contains(&tail.len()), "{read:?}");
        assert!(read.iter().filter(|offset| **offset < end).count() <= 1, "{read:?}");
        probe.release_all();
        app.wait_for_scan(cx);
        app.wait_for_row("the numbers", cx, |row| row.number == Some(if final_break { 3_001 } else { 3_000 }));
    }
}

// Breaks (bug): the view jumping to a wrong line, rows of a place not yet read, a window frozen during a long scan.
#[gpui_kit::test]
fn a_reveal_past_the_scan_waits_under_the_loading_bar_and_lands_in_the_middle(cx: &mut TestAppContext) {
    let (_guard, folder) = folder_with(&[("big.log", &b"\n".repeat(2_000_000))]);
    let path = folder.join("big.log");
    let app = opened(cx, &folder);
    let probe = large_setup(cx, Limits::PRODUCT, BLOCK);
    let _release = Release(probe.clone());
    probe.hold(BLOCK as u64, 0);
    // A new tab, of a file found large only after its loading tab.
    app.reveal(&path, (1_500_000, 1), Opening::Reveal, cx);
    app.wait_within(Duration::from_secs(60), "the rows at the top", cx, |app, cx| !app.large_drawn(cx).rows.is_empty());
    app.wait_within(CAP, "the held scan", cx, |_, _| probe.reads().contains(&(BLOCK as u64)));
    // Nothing but the top. The first rows come without numbers, and again with them once their block is scanned.
    app.wait_for_first(1, cx);
    assert!(app.shows("large-loading", cx));
    let view = app.large(cx).unwrap();
    let draws = cx.update(|cx| view.read(cx).draws());
    app.resize(1_000., 600., cx);
    assert!(cx.update(|cx| view.read(cx).draws()) > draws, "the window draws");

    probe.release_all();
    let drawn = app.wait_for_row("line 1500000", cx, |row| row.number == Some(1_500_000));
    in_the_middle(&drawn, 1_500_000);
    app.wait_within(CAP, "the bar to go", cx, |app, cx| {
        app.large_lines(cx).is_some() && !app.shows("large-loading", cx)
    });

    // The tab already open.
    app.reveal(&path, (10_000, 1), Opening::Reveal, cx);
    let drawn = app.wait_for_row("line 10000", cx, |row| row.number == Some(10_000));
    in_the_middle(&drawn, 10_000);
    // A line on screen does not move the view.
    let top = app.large_top(cx);
    app.reveal(&path, (10_001, 1), Opening::Reveal, cx);
    assert_eq!(app.large_top(cx), top);
    app.reveal(&path, (9_999_999, 1), Opening::Reveal, cx);
    app.wait_for_row("the end", cx, |row| row.number == Some(2_000_001));
    // The keys are the view's at once.
    app.view_key("ctrl-home", cx);
    app.wait_for_first(1, cx);
}
