//! A `Reveal`'s place, the text surface's colours, find, and the keys a terminal keeps.

use contract::{FileRequest, TextPosition};
use gpui_kit::component::Theme;
use gpui_kit::component::input::GutterStyle;
use gpui_kit::{Bounds, Modifiers, Pixels, VisualTestContext, font, px, rgb};

use super::*;
use crate::frame::placement::near;

impl Fixture {
    pub(crate) fn text_view<R>(
        &self,
        cx: &mut TestAppContext,
        read: impl FnOnce(&TextView, &gpui_kit::App) -> R,
    ) -> Option<R> {
        cx.update(|cx| {
            let view = self.app.read(cx).active_view(cx)?.downcast::<TextView>().ok()?;
            Some(read(view.read(cx), cx))
        })
    }

    pub(crate) fn cursor_at(&self, cx: &mut TestAppContext) -> Option<(u32, u32)> {
        self.text_view(cx, |view, cx| view.cursor(cx))?
    }

    pub(crate) fn scrolled(&self, cx: &mut TestAppContext) -> f64 {
        self.text_view(cx, |view, cx| view.scroll_top(cx)).flatten().expect("a text")
    }

    pub(crate) fn cursor_and_area(&self, cx: &mut TestAppContext) -> Option<(Bounds<Pixels>, Bounds<Pixels>)> {
        self.text_view(cx, |view, cx| view.cursor_bounds(cx).zip(view.text_bounds(cx)))?
    }

    pub(crate) fn reveal(&self, path: &Path, at: (u32, u32), opening: Opening, cx: &mut TestAppContext) {
        let ports = self.ports(cx);
        let at = Some(TextPosition { line: at.0, column: at.1 });
        cx.update(|cx| {
            (ports.open_file)(FileRequest { path: path.to_path_buf(), at, opening }, cx);
        });
        cx.run_until_parked();
        self.frame(cx);
    }

    pub(super) fn wait_for_cursor(&self, at: (u32, u32), cx: &mut TestAppContext) {
        self.wait_until(&format!("the cursor at {at:?}"), cx, |app, cx| app.cursor_at(cx) == Some(at));
    }

    fn wait_for_cursor_in_the_middle(&self, cx: &mut TestAppContext) {
        self.wait_until("the cursor's line in the middle", cx, |app, cx| {
            app.cursor_and_area(cx).is_some_and(|(row, area)| {
                f32::from(row.center().y - area.center().y).abs() <= f32::from(row.size.height)
            })
        });
    }
}

/// `n` lines "line 1" ... without a last line ending.
pub(crate) fn numbered_lines(n: usize) -> String {
    (1..=n).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n")
}

pub(crate) fn long_file() -> (tempfile::TempDir, PathBuf) {
    let (guard, folder) = dir();
    std::fs::write(folder.join("a.txt"), numbered_lines(300)).unwrap();
    std::fs::write(folder.join("b.txt"), "other\n").unwrap();
    (guard, folder)
}

// Breaks (bug): a position is ignored or off by one between the 1-based request and the editor, or the line is left at
// the edge of the text, or the keys stay outside the text.
#[gpui_kit::test]
fn a_reveal_of_a_new_tab_puts_the_cursor_there_in_the_middle_of_the_text(cx: &mut TestAppContext) {
    let (_guard, folder) = long_file();
    let app = opened(cx, &folder);
    app.reveal(&folder.join("a.txt"), (120, 5), Opening::Reveal, cx);
    app.wait_for_cursor((119, 4), cx);
    app.wait_for_cursor_in_the_middle(cx);
    app.type_key("x", Some("x"), cx);
    assert_eq!(app.editor_text(cx).unwrap().lines().nth(119), Some("linex 120"));
}

// Breaks (bug): a preview asked for with a line (an agent's `open_file`) shows the top of the file, or takes the keyboard.
#[gpui_kit::test]
fn a_reveal_in_a_preview_shows_the_line_and_leaves_the_focus(cx: &mut TestAppContext) {
    let (_guard, folder) = long_file();
    let app = opened(cx, &folder);
    let focused = |cx: &mut TestAppContext| {
        cx.update_window(app.window.into(), |_, window, cx| window.focused(cx).map(|focus| format!("{focus:?}")))
            .unwrap()
    };
    let before = focused(cx);
    for line in [120, 40] {
        app.reveal(&folder.join("a.txt"), (line, 1), Opening::Preview, cx);
        app.wait_for_cursor((line - 1, 0), cx);
        app.wait_for_cursor_in_the_middle(cx);
        assert_eq!(focused(cx), before);
    }
}

// Breaks (bug): an agent shows a line of the file the user types in, and the next keys land at that line.
#[gpui_kit::test]
fn a_reveal_in_a_preview_of_the_text_typed_in_moves_no_cursor(cx: &mut TestAppContext) {
    let (_guard, folder) = long_file();
    let a = folder.join("a.txt");
    let app = opened(cx, &folder);
    app.open_file(a.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text(&numbered_lines(300), cx);
    app.type_key("x", Some("x"), cx);
    app.reveal(&a, (200, 1), Opening::Preview, cx);
    app.wait_until("the line", cx, |app, cx| app.scrolled(cx) != 0.);
    assert_eq!(app.cursor_at(cx), Some((0, 1)));
    app.type_key("y", Some("y"), cx);
    assert_eq!(app.editor_text(cx).unwrap().lines().next(), Some("xyline 1"));
}

// Breaks (bug): an open tab is only activated; a line or column past the end is not clamped; a line already on screen
// scrolls; unsaved text is replaced by the file's.
#[gpui_kit::test]
fn a_reveal_of_an_open_tab_moves_there_and_keeps_its_edits(cx: &mut TestAppContext) {
    let (_guard, folder) = long_file();
    let a = folder.join("a.txt");
    let app = opened(cx, &folder);
    app.open_file(a.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text(&numbered_lines(300), cx);
    app.type_key("x", Some("x"), cx);
    let edited = app.editor_text(cx).unwrap();

    app.reveal(&a, (5, 1), Opening::Reveal, cx);
    app.wait_for_cursor((4, 0), cx);
    assert_eq!(app.scrolled(cx), 0., "a line on screen does not scroll");

    app.open_file(folder.join("b.txt").to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("other\n", cx);
    app.reveal(&a, (250, 99), Opening::Reveal, cx);
    app.wait_for_cursor((249, 8), cx);
    app.wait_for_cursor_in_the_middle(cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some(edited.as_str()));

    app.reveal(&a, (0, 0), Opening::Reveal, cx);
    app.wait_for_cursor((0, 0), cx);
    app.reveal(&a, (999, 3), Opening::Reveal, cx);
    app.wait_for_cursor((299, 2), cx);
    app.open_file(a.to_str().unwrap(), Opening::Reveal, cx);
    assert_eq!(app.cursor_at(cx), Some((299, 2)), "no position: the cursor stays");
}

// Breaks (bug): of two requests for a file being read the older place wins, one with no position drops the place asked
// for, or a new tab with no position does not start at its first line.
#[gpui_kit::test]
fn the_latest_position_asked_during_a_read_is_the_one_shown(cx: &mut TestAppContext) {
    for (asked, shown) in
        [(&[Some((120, 5)), Some((7, 2))][..], (6, 1)), (&[Some((120, 5)), None][..], (119, 4)), (&[None][..], (0, 0))]
    {
        let (_guard, folder) = long_file();
        let a = folder.join("a.txt");
        let app = opened(cx, &folder);
        let hold = cx.update(|cx| Hold::new(Step::Open, cx));
        for at in asked {
            match at {
                Some(at) => app.reveal(&a, *at, Opening::Reveal, cx),
                None => _ = app.open_file(a.to_str().unwrap(), Opening::Reveal, cx),
            }
        }
        app.wait_until("the read", cx, |_, _| hold.arrived() == 1);
        hold.release_one();
        app.wait_for_editor_text(&numbered_lines(300), cx);
        app.wait_for_cursor(shown, cx);
    }
}

// Breaks (bug): a preview asked for while the file is being read for a `Reveal` drops the position.
#[gpui_kit::test]
fn a_preview_asked_during_the_read_keeps_the_revealed_position(cx: &mut TestAppContext) {
    let (_guard, folder) = long_file();
    let a = folder.join("a.txt");
    let app = opened(cx, &folder);
    let hold = cx.update(|cx| Hold::new(Step::Open, cx));
    app.reveal(&a, (120, 5), Opening::Reveal, cx);
    app.open_file(a.to_str().unwrap(), Opening::Preview, cx);
    app.wait_until("the read", cx, |_, _| hold.arrived() == 1);
    hold.release_one();
    app.wait_for_cursor((119, 4), cx);
}

// Breaks (bug): a `Reveal` into a Markdown tab that shows the rendered text shows no place at all.
#[gpui_kit::test]
fn a_reveal_shows_the_source_of_a_markdown_file(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let path = folder.join("a.md");
    std::fs::write(&path, "one\n\ntwo\n").unwrap();
    let app = opened(cx, &folder);
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("one\n\ntwo\n", cx);
    app.click("markdown-toggle", cx);
    assert!(app.shows("markdown-preview", cx), "precondition: the rendered text");
    app.reveal(&path, (3, 2), Opening::Reveal, cx);
    app.wait_for_cursor((2, 1), cx);
    assert!(!app.shows("markdown-preview", cx));
}

// Breaks (bug): the grey that Compare needs for its band (`theme`) also under the code of a Markdown preview, whose
// words are then hard to read.
#[gpui_kit::test]
fn a_code_block_of_the_markdown_preview_keeps_its_dark_ground(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let text = "one\n\n```\ncode\n```\n";
    std::fs::write(folder.join("a.md"), text).unwrap();
    let app = opened(cx, &folder);
    app.open_file(folder.join("a.md").to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text(text, cx);
    app.click("markdown-toggle", cx);
    app.frame(cx);
    let mut ground = app.fills(|fill| fill == rgb(theme::CODE_BLOCK), cx);
    let preview = app.bounds_of("markdown-preview", cx);
    ground.retain(|&(x, y, w, h)| {
        x > f32::from(preview.left()) && y > f32::from(preview.top())
            && x + w <= f32::from(preview.right()) && y + h <= f32::from(preview.bottom())
            && w > 100. && h > 30.
    });
    ground.dedup();
    assert_eq!(ground.len(), 1, "{ground:?}");
}

// Breaks (bug): the kit's own palette on the Editor.
#[gpui_kit::test]
fn the_text_surface_has_the_editor_colours(cx: &mut TestAppContext) {
    let (_guard, folder) = long_file();
    let app = opened(cx, &folder);
    app.open_file(folder.join("b.txt").to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("other\n", cx);
    cx.update(|cx| {
        let theme = Theme::global(cx);
        let surface = &theme.highlight_theme.style;
        assert_eq!(surface.editor_background, Some(rgb(0x1e1f22).into()));
        assert_eq!(surface.editor_active_line, Some(rgb(0x26282d).into()));
        assert_eq!(theme.colors.selection, rgb(0x2e436e).into());
        assert_eq!(theme.colors.caret, rgb(0xbcbec3).into());
    });
    let numbers = app.text_view(cx, |view, _| view.gutter_style()).unwrap();
    let expected = GutterStyle::default()
        .with_line_number_color(rgb(0x8c8f96).into())
        .with_active_line_number_color(rgb(0xbcbec3).into());
    assert_eq!(numbers, expected);
}

/// `alpha` on lines 1 and 200 of 300, `needle` on line 250 only, opened with the focus in the text.
pub(super) fn searched_file(cx: &mut TestAppContext) -> (tempfile::TempDir, String, Fixture) {
    let (guard, folder) = dir();
    let path = folder.join("a.txt");
    let text = format!("alpha\n{}\nalpha\n{}\nneedle\n{}", numbered_lines(198), numbered_lines(49), numbered_lines(50));
    std::fs::write(&path, &text).unwrap();
    let app = opened(cx, &folder);
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text(&text, cx);
    (guard, text, app)
}

impl Fixture {
    pub(super) fn find(&self, query: &str, cx: &mut TestAppContext) {
        self.type_key("ctrl-f", None, cx);
        for letter in query.chars() {
            let key: &'static str = letter.to_string().leak();
            self.type_key(key, Some(key), cx);
        }
    }
}

// Breaks (bug): Ctrl+F does not reach the kit's search, Enter and Shift+Enter do not step between matches, or Escape
// leaves the keys in the bar or the cursor at its old place, so the typing changes text the user does not see.
#[gpui_kit::test]
fn ctrl_f_finds_in_the_file_and_escape_selects_the_current_match(cx: &mut TestAppContext) {
    let (_guard, text, app) = searched_file(cx);
    app.find("alpha", cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some(text.as_str()), "the typing goes to the search field");
    app.type_key("enter", None, cx);
    app.wait_until("the second match", cx, |app, cx| app.scrolled(cx) < -1000.);
    app.type_key("shift-enter", None, cx);
    app.wait_until("the first match", cx, |app, cx| app.scrolled(cx) > -100.);
    app.type_key("enter", None, cx);

    app.type_key("escape", None, cx);
    app.type_key("x", Some("x"), cx);
    assert_eq!(app.editor_text(cx), Some(text.replacen("\nalpha\n", "\nx\n", 1)));
}

// Breaks (bug): a query whose first match is off screen leaves the view where it was, and Enter passes that match by.
#[gpui_kit::test]
fn a_new_query_brings_its_match_into_view(cx: &mut TestAppContext) {
    let (_guard, text, app) = searched_file(cx);
    app.find("needle", cx);
    app.wait_until("the match on screen", cx, |app, cx| {
        app.cursor_and_area(cx).is_some_and(|(row, area)| row.top() >= area.top() && row.bottom() <= area.bottom())
            && app.scrolled(cx) < -1000.
    });
    app.type_key("escape", None, cx);
    app.type_key("x", Some("x"), cx);
    assert_eq!(app.editor_text(cx), Some(text.replace("needle", "x")));
}

// Breaks (bug): "whole words only" leaves the view on text that no longer matches.
#[gpui_kit::test]
fn the_whole_word_toggle_brings_its_match_into_view(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let path = folder.join("a.txt");
    let text = format!("needles\n{}\nneedle\n", numbered_lines(300));
    std::fs::write(&path, &text).unwrap();
    let app = opened(cx, &folder);
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text(&text, cx);
    app.find("needle", cx);
    app.click("find-word", cx);
    app.wait_until("the whole word on screen", cx, |app, cx| app.scrolled(cx) < -1000.);
}

// Breaks (bug): the close of a find bar that was only opened takes the cursor to the match of an earlier search, where the
// next key replaces it.
#[gpui_kit::test]
fn a_find_bar_opened_and_closed_leaves_the_cursor(cx: &mut TestAppContext) {
    let (_guard, text, app) = searched_file(cx);
    app.find("needle", cx);
    app.type_key("escape", None, cx);
    app.type_key("ctrl-home", None, cx);

    app.type_key("ctrl-f", None, cx);
    app.type_key("escape", None, cx);
    app.type_key("x", Some("x"), cx);
    assert_eq!(app.editor_text(cx), Some(format!("x{text}")));
}

// Breaks (bug): the close of the find bar takes the cursor back from where the user has gone on working.
#[gpui_kit::test]
fn closing_the_find_bar_after_an_edit_elsewhere_leaves_the_cursor(cx: &mut TestAppContext) {
    let (_guard, text, app) = searched_file(cx);
    app.find("needle", cx);
    app.wait_until("the match on screen", cx, |app, cx| app.scrolled(cx) < -1000.);
    app.click_text(cx);
    app.type_key("h", Some("h"), cx);

    app.type_key("ctrl-f", None, cx);
    app.type_key("escape", None, cx);
    app.type_key("y", Some("y"), cx);
    let edited = app.editor_text(cx).unwrap();
    assert_eq!(edited.replacen("hy", "", 1), text);
}

// Breaks (bug): the kit's blinking cursor: a focused editor repaints twice a second for ever.
#[gpui_kit::test]
fn an_idle_focused_editor_asks_for_no_repaint(cx: &mut TestAppContext) {
    let (_guard, _, app) = searched_file(cx);
    // A press in the text is what starts the kit's cursor.
    let (_, area) = app.cursor_and_area(cx).unwrap();
    let mut window = VisualTestContext::from_window(app.window.into(), cx);
    window.simulate_click(area.center(), Modifiers::default());
    window.run_until_parked();
    app.frame(cx);
    app.pass_time(2, cx);
    let editor = app.text_view(cx, |view, _| view.editor_state()).flatten().expect("a text");
    let repaints = std::rc::Rc::new(std::cell::Cell::new(0));
    let counted = repaints.clone();
    let _watch = cx.update(|cx| cx.observe(&editor, move |_, _| counted.set(counted.get() + 1)));
    app.pass_time(5, cx);
    assert_eq!(repaints.get(), 0);
}

// Breaks (bug): the editor falls back to the kit's row spacing or the gutter shifts the text.
#[gpui_kit::test]
fn the_text_is_13_px_in_22_px_rows_4_px_under_the_strip(cx: &mut TestAppContext) {
    let (_guard, _, app) = searched_file(cx);
    app.frame(cx);
    let state = app.text_view(cx, |view, _| view.editor_state()).flatten().expect("an editor");
    let first = cx.update(|cx| state.read(cx).range_to_bounds(&(0..1))).expect("the first letter");
    let panel = app.panels(cx)[0].id;
    let (left, top, ..) = app.panel_rect(panel, cx);
    let advance = cx
        .update_window(app.window.into(), |_, window, cx| {
            let text = window.text_system();
            let font = text.resolve_font(&font(Theme::global(cx).mono_font_family.clone()));
            text.advance(font, px(13.), 'a').unwrap().width
        })
        .unwrap();
    assert_eq!(first.size.height, px(22.));
    assert_eq!(first.top(), px(top + 35. + 4.));
    let text_start = px(left + 36.) + advance * 3.;
    assert!((first.left() - text_start).abs() <= px(1.), "the text starts at {:?}", first.left() - px(left));
    assert!((first.size.width - advance).abs() < px(0.1), "{:?} is not 13 px text ({advance:?})", first.size.width);
}

// Breaks (bug): with real files, a rounded split under a shown Terminal, or a panel squeezed under its minimum
// when there is no room.
#[gpui_kit::test]
fn a_real_file_opens_at_two_thirds_and_not_at_all_without_room(cx: &mut TestAppContext) {
    let components: &[contract::Component] =
        &[file_tree_component::COMPONENT, editor_component::COMPONENT, terminal_component::COMPONENT];
    let (_guard, folder) = long_file();
    let a = folder.join("a.txt");
    let app = open_list(cx, components, Some(&folder));
    app.open_file(a.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text(&numbered_lines(300), cx);
    let (editor, terminal) = app.two_rects("a.txt", cx);
    assert!(near(editor, (280., 30., 996., 490.)), "{editor:?}");
    assert!(near(terminal, (280., 521., 996., 245.)), "{terminal:?}");

    app.close_tab("a.txt", cx);
    app.resize(640., 400., cx);
    let upper = app.panels(cx)[0].id;
    app.split_down(upper, cx);
    app.frame(cx);
    let before = app.panels(cx);
    app.open_file(a.to_str().unwrap(), Opening::Keep, cx);
    app.wait_until("the toast", cx, |app, cx| !app.notices(cx).is_empty());
    assert_eq!(app.panels(cx), before);
}

// Breaks (bug): a key of the editor is bound for the whole window, so a shell never gets Ctrl+F, Ctrl+Z or Ctrl+S.
#[gpui_kit::test]
fn a_terminal_beside_the_editor_gets_ctrl_f_ctrl_z_and_ctrl_s(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::write(folder.join("raw"), "stty raw -echo\nprintf READY\ncat -v\n").unwrap();
    let components: &[contract::Component] =
        &[file_tree_component::COMPONENT, editor_component::COMPONENT, terminal_component::COMPONENT];
    let app = open_list(cx, components, Some(&folder));
    app.run("sh raw", cx);
    app.wait_for_text("READY", cx);
    app.keys("ctrl-f ctrl-z ctrl-s", cx);
    app.wait_until("the three bytes", cx, |app, cx| app.terminal_text(cx).contains("^F^Z^S"));
}

// Breaks (bug): Ctrl+Home from the far right of a line far down leaves the start of the text out of view, to the left,
// until the next key.
#[gpui_kit::test]
fn ctrl_home_from_far_right_brings_the_start_into_view(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let path = folder.join("w.txt");
    let long = "w".repeat(2000);
    let text = format!("{long}\n{}\n{long}\n", numbered_lines(300));
    std::fs::write(&path, &text).unwrap();
    let app = opened(cx, &folder);
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text(&text, cx);
    app.reveal(&path, (302, 1900), Opening::Reveal, cx);
    app.wait_for_cursor((301, 1899), cx);
    // The next key brings the view sideways to the cursor, a thousand columns and more to the right.
    app.type_key("left", None, cx);
    let (cursor, area) = app.cursor_and_area(cx).expect("the far end");
    assert!(area.contains(&cursor.origin), "{cursor:?} outside {area:?}");

    app.type_key("ctrl-home", None, cx);
    assert_eq!(app.cursor_at(cx), Some((0, 0)));
    let (cursor, area) = app.cursor_and_area(cx).expect("the start");
    assert!(area.contains(&cursor.origin), "{cursor:?} outside {area:?}");
}
