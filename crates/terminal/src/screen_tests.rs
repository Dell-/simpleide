//! The grid without a PTY: bytes in, frame out.

use alacritty_terminal::vte::ansi::Processor;

use super::*;

fn palette() -> Palette {
    let mut ansi = [Rgb(0, 0, 0); 16];
    ansi[1] = Rgb(0xcd, 0x31, 0x31);
    ansi[4] = Rgb(0x24, 0x72, 0xc8);
    ansi[9] = Rgb(0xf1, 0x4c, 0x4c);
    Palette { ansi, foreground: Rgb(0xcc, 0xcc, 0xcc), background: Rgb(0x1f, 0x1f, 0x1f) }
}

fn screen(cols: usize, lines: usize) -> Screen {
    let listener = Listener { on_event: Arc::new(|_| {}), pty: Arc::default(), palette: palette() };
    Screen::new(cols, lines, listener)
}

// Breaks (bug): the name a program gives its window, or its taking back, does not reach the tab.
#[test]
fn a_title_is_reported_and_an_empty_one_too() {
    let (told, heard) = std::sync::mpsc::channel();
    let on_event = move |event| {
        let _ = told.send(event);
    };
    let listener = Listener { on_event: Arc::new(on_event), pty: Arc::default(), palette: palette() };
    feed(&Screen::new(20, 3, listener), "\x1b]0;✳ work\x07\x1b]0;\x07");
    let titles: Vec<_> = heard.try_iter().filter(|event| matches!(event, SessionEvent::Title(_))).collect();
    assert_eq!(titles, [SessionEvent::Title("✳ work".into()), SessionEvent::Title(String::new())]);
}

// Breaks (bug): with the cursor hidden, as Claude Code has it, the system is not told where text goes.
#[test]
fn a_hidden_cursor_still_has_its_place() {
    let screen = screen(20, 3);
    feed(&screen, "\r\nab\x1b[?25l");
    let frame = screen.frame();
    assert!(frame.cursor.is_none());
    assert_eq!(frame.caret, Some((1, 2)));
}

fn feed(screen: &Screen, bytes: &str) {
    Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::default()
        .advance(&mut *screen.term.lock(), bytes.as_bytes());
}

fn run_with<'a>(frame: &'a Frame, text: &str) -> &'a TextRun {
    frame
        .text
        .iter()
        .find(|r| r.text.contains(text))
        .unwrap_or_else(|| panic!("no run with {text:?}: {:?}", frame.text))
}

#[test]
fn colours_attributes_and_cursor_place_are_resolved() {
    let s = screen(40, 5);
    feed(&s, "\x1b[1;31mR\x1b[0m \x1b[38;5;46mG\x1b[0m \x1b[38;2;0;0;255mB\x1b[0m");
    let f = s.frame();
    let red = run_with(&f, "R");
    assert_eq!(red.style.foreground, Rgb(0xf1, 0x4c, 0x4c), "bold red is drawn in bright red");
    assert!(red.style.bold);
    assert_eq!(run_with(&f, "G").style.foreground, Rgb(0, 255, 0));
    assert_eq!(run_with(&f, "B").style.foreground, Rgb(0, 0, 255));
    assert_eq!(f.cursor.map(|c| (c.row, c.col)), Some((0, 5)));
}

#[test]
fn italic_and_underline_are_in_the_style() {
    let s = screen(40, 5);
    feed(&s, "\x1b[3;4mx");
    let style = run_with(&s.frame(), "x").style;
    assert!(style.italic && style.underline);
}

#[test]
fn a_coloured_background_is_a_run_and_the_default_one_is_not() {
    let s = screen(40, 5);
    feed(&s, "a\x1b[44m  \x1b[0mb");
    let f = s.frame();
    assert_eq!(f.background, [BackgroundRun { row: 0, col: 1, cells: 2, color: Rgb(0x24, 0x72, 0xc8) }]);
}

#[test]
fn inverse_swaps_the_colours() {
    let s = screen(40, 5);
    feed(&s, "\x1b[7mx");
    let f = s.frame();
    assert_eq!(f.background[0].color, palette().foreground);
    assert_eq!(run_with(&f, "x").style.foreground, palette().background);
}

#[test]
fn a_wide_character_takes_two_cells_and_the_next_one_follows() {
    let s = screen(40, 5);
    feed(&s, "\u{65e5}b");
    let f = s.frame();
    assert_eq!(run_with(&f, "\u{65e5}").cells, 2);
    assert_eq!(run_with(&f, "b").col, 2);
}

#[test]
fn the_cursor_is_hidden_when_the_program_hides_it() {
    let s = screen(40, 5);
    feed(&s, "\x1b[?25l");
    assert_eq!(s.frame().cursor, None);
}

#[test]
fn the_character_under_the_cursor_is_readable_on_the_block() {
    let s = screen(40, 5);
    feed(&s, "ab\x1b[1D");
    let frame = s.frame();
    let under = run_with(&frame, "b");
    assert_eq!(under.style.foreground, palette().background);
}

#[test]
fn the_cursor_keeps_the_colour_its_character_has_without_the_block() {
    let s = screen(40, 5);
    feed(&s, "\x1b[31mab\x1b[1D");
    let frame = s.frame();
    let cursor = frame.cursor.unwrap();
    assert_eq!(cursor.text, Rgb(0xcd, 0x31, 0x31), "an outline cursor draws the letter in its own colour");
    assert_eq!(run_with(&frame, "b").style.foreground, palette().background, "the block still inverts it");
}

#[test]
fn a_full_screen_program_leaves_the_earlier_output_back() {
    let s = screen(40, 5);
    feed(&s, "before");
    feed(&s, "\x1b[?1049h\x1b[2JFULL");
    assert!(run_with(&s.frame(), "FULL").row == 0 && s.frame().text.iter().all(|r| !r.text.contains("before")));
    feed(&s, "\x1b[?1049l");
    let f = s.frame();
    assert!(f.text.iter().all(|r| !r.text.contains("FULL")));
    run_with(&f, "before");
}

#[test]
fn the_alternate_screen_is_visible_while_a_program_uses_it() {
    let s = screen(40, 5);
    assert!(!s.alt_screen());
    feed(&s, "\x1b[?1049h");
    assert!(s.alt_screen());
    feed(&s, "\x1b[?1049l");
    assert!(!s.alt_screen());
}

#[test]
fn modes_set_by_the_program_are_visible() {
    let s = screen(40, 5);
    assert!(!s.app_cursor() && !s.bracketed_paste());
    feed(&s, "\x1b[?1h\x1b[?2004h");
    assert!(s.app_cursor() && s.bracketed_paste());
}

#[test]
fn resize_changes_the_frame_size() {
    let s = screen(40, 5);
    s.resize(20, 8);
    let f = s.frame();
    assert_eq!((f.cols, f.lines), (20, 8));
}

fn first_row_number(frame: &Frame) -> u32 {
    frame.text.iter().find(|r| r.row == 0).unwrap().text.trim().parse().unwrap()
}

#[test]
fn scrollback_keeps_ten_thousand_lines_and_scrolls_to_the_top_and_back() {
    let s = screen(40, 24);
    let lines: String = (1..=20000).map(|n| format!("{n}\r\n")).collect();
    feed(&s, &lines);
    let bottom = first_row_number(&s.frame());
    s.scroll(Scroll::Top);
    let top = first_row_number(&s.frame());
    assert!(top <= 10001, "line 10001 must be reachable, the top shows {top}");
    assert_eq!(s.frame().cursor, None, "no cursor while scrolled back");
    s.scroll(Scroll::PageDown);
    assert_eq!(first_row_number(&s.frame()), top + 24, "a page is the screen height");
    s.scroll(Scroll::Bottom);
    assert_eq!(first_row_number(&s.frame()), bottom);
}

#[test]
fn new_output_does_not_move_a_scrolled_back_view() {
    let s = screen(40, 5);
    feed(&s, &(1..=100).map(|n| format!("{n}\r\n")).collect::<String>());
    s.scroll(Scroll::Lines(10));
    let before = first_row_number(&s.frame());
    feed(&s, "more\r\n");
    assert_eq!(first_row_number(&s.frame()), before, "the view keeps its lines, not the bottom");
}

#[test]
fn a_selection_is_text_and_a_span_in_the_frame() {
    let s = screen(40, 5);
    feed(&s, "hello world");
    s.select_start(0, 6);
    s.select_to(0, 10);
    assert_eq!(s.selection_text().as_deref(), Some("world"));
    assert_eq!(s.frame().selection, [Span { row: 0, col: 6, cells: 5 }]);
    s.select_clear();
    assert_eq!(s.selection_text(), None);
    assert!(s.frame().selection.is_empty());
}

#[test]
fn the_cursor_covers_both_cells_of_a_wide_character() {
    let s = screen(40, 5);
    feed(&s, "\u{4e2d}\x1b[2D");
    assert_eq!(s.frame().cursor.map(|c| (c.col, c.cells)), Some((0, 2)));
    feed(&s, "\x1b[2Ca\x1b[1D");
    assert_eq!(s.frame().cursor.map(|c| (c.col, c.cells)), Some((2, 1)));
}

#[test]
fn the_cursor_shape_follows_the_program_and_only_the_block_inverts_the_text() {
    let s = screen(40, 5);
    feed(&s, "ab\x1b[1D");
    assert_eq!(s.frame().cursor.map(|c| c.shape), Some(CursorShape::Block));
    feed(&s, "\x1b[6 q");
    let frame = s.frame();
    assert_eq!(frame.cursor.map(|c| c.shape), Some(CursorShape::Beam));
    assert_eq!(run_with(&frame, "b").style.foreground, palette().foreground, "a beam leaves the letter alone");
    feed(&s, "\x1b[4 q");
    assert_eq!(s.frame().cursor.map(|c| c.shape), Some(CursorShape::Underline));
}

#[test]
fn clearing_the_selection_says_whether_there_was_one() {
    let s = screen(40, 5);
    feed(&s, "hello");
    assert!(!s.select_clear());
    s.select_start(0, 0);
    s.select_to(0, 3);
    assert!(s.select_clear());
    assert!(!s.select_clear());
}

#[test]
fn the_view_is_scrolled_back_until_it_returns_to_the_bottom() {
    let s = screen(40, 5);
    feed(&s, &(1..=100).map(|n| format!("{n}\r\n")).collect::<String>());
    assert!(!s.scrolled_back());
    s.scroll(Scroll::PageUp);
    assert!(s.scrolled_back());
    s.scroll(Scroll::Bottom);
    assert!(!s.scrolled_back());
}

#[test]
fn the_mouse_tracking_a_program_asked_for_is_visible() {
    let s = screen(40, 5);
    assert_eq!(s.mouse_tracking(), None);
    feed(&s, "\x1b[?1000h");
    assert_eq!(s.mouse_tracking(), Some(MouseTracking::Click));
    feed(&s, "\x1b[?1002h");
    assert_eq!(s.mouse_tracking(), Some(MouseTracking::Drag));
    feed(&s, "\x1b[?1003h");
    assert_eq!(s.mouse_tracking(), Some(MouseTracking::Motion));
    feed(&s, "\x1b[?1000l\x1b[?1002l\x1b[?1003l");
    assert_eq!(s.mouse_tracking(), None);
}

#[test]
fn the_mouse_encoding_follows_the_program() {
    let s = screen(40, 5);
    assert_eq!(s.mouse_encoding(), MouseEncoding::Default);
    feed(&s, "\x1b[?1005h");
    assert_eq!(s.mouse_encoding(), MouseEncoding::Utf8);
    feed(&s, "\x1b[?1006h");
    assert_eq!(s.mouse_encoding(), MouseEncoding::Sgr);
}

#[test]
fn alternate_scroll_is_on_the_alternate_screen_unless_the_program_turns_it_off() {
    let s = screen(40, 5);
    assert!(!s.alternate_scroll(), "the main screen has the scrollback");
    feed(&s, "\x1b[?1049h");
    assert!(s.alternate_scroll(), "on by default (xterm)");
    feed(&s, "\x1b[?1007l");
    assert!(!s.alternate_scroll());
}

// Breaks (bug): the name of a file is lost where the line wraps, or a link's own target is not used.
#[test]
fn a_file_name_is_read_over_the_edge_and_out_of_a_link() {
    let s = screen(12, 6);
    let link = |uri: &str, text: &str| format!("\x1b]8;;{uri}\x1b\\{text}\x1b]8;;\x1b\\\r\n");
    feed(&s, "at src/states/Ship.cpp:14\r\n");
    feed(&s, &link("file:///w/Ship.cpp", "Ship:7"));
    feed(&s, &link("https://host/a.rs", "a.rs"));
    let at = |row, col| s.file_name_at(row, col).map(|name| (name.path, name.line));
    let ship = Some(("src/states/Ship.cpp".to_string(), Some(14)));
    assert_eq!((at(0, 0), at(0, 5), at(1, 3), at(2, 0)), (None, ship.clone(), ship.clone(), ship));
    assert_eq!(at(3, 1), Some(("/w/Ship.cpp".to_string(), Some(7))));
    assert_eq!((at(4, 1), at(9, 9)), (None, None));
}

// Breaks (bug): what the Windows pseudoconsole writes first, asking for its own key input and for focus reports, shows
// as text on a new terminal.
#[test]
fn the_opening_bytes_of_a_windows_pseudoconsole_leave_the_screen_empty() {
    let screen = screen(20, 3);
    feed(&screen, "\x1b[?9001h\x1b[?1004h");
    assert_eq!(screen.frame().text, []);
}
