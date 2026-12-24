//! What the host keeps, without a process. The oracle does not depend on the code under test: one
//! emulator lives through the whole stream with its size changes, a fresh one takes the parts at their sizes.

use alacritty_terminal::event::VoidListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::{Config, TermMode};
use alacritty_terminal::Term;
use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};

use super::*;

const SIZE: (u16, u16) = (80, 24);
const ENTER: &str = "\x1b[?1049h";
const EXIT: &str = "\x1b[?1049l";
/// How much history the two emulators are compared on.
const HISTORY: i32 = 200;

#[derive(Clone, Copy)]
struct Dims((u16, u16));

impl Dimensions for Dims {
    fn total_lines(&self) -> usize {
        self.screen_lines()
    }
    fn screen_lines(&self) -> usize {
        usize::from((self.0).1)
    }
    fn columns(&self) -> usize {
        usize::from((self.0).0)
    }
}

struct Emulator {
    term: Term<VoidListener>,
    parser: Processor<StdSyncHandler>,
}

impl Emulator {
    fn new(size: (u16, u16)) -> Emulator {
        Emulator { term: Term::new(Config::default(), &Dims(size), VoidListener), parser: Processor::new() }
    }

    fn feed(&mut self, bytes: &[u8]) {
        self.parser.advance(&mut self.term, bytes);
    }

    fn lines(&self, from: i32) -> Vec<String> {
        let grid = self.term.grid();
        let from = from.max(-(grid.history_size() as i32));
        let text = |line| (0..grid.columns()).map(|column| grid[Line(line)][Column(column)].c).collect::<String>();
        (from..grid.screen_lines() as i32).map(|line| text(line).trim_end().to_string()).collect()
    }
}

/// The same output for the code under test and for the oracle's emulator.
struct Terminal {
    kept: Kept,
    lived: Emulator,
    size: (u16, u16),
}

impl Terminal {
    fn new() -> Terminal {
        Terminal::with_caps(MAIN_CAP, ALTERNATE_CAP)
    }

    fn with_caps(main: usize, alternate: usize) -> Terminal {
        Terminal { kept: Kept::with_caps(SIZE.0, SIZE.1, main, alternate), lived: Emulator::new(SIZE), size: SIZE }
    }

    fn write(&mut self, text: impl AsRef<[u8]>) {
        self.kept.push(text.as_ref());
        self.lived.feed(text.as_ref());
    }

    fn resize(&mut self, cols: u16, rows: u16) {
        self.size = (cols, rows);
        self.kept.resized(cols, rows);
        self.lived.term.resize(Dims(self.size));
    }

    fn replayed(&self) -> Emulator {
        let (parts, bytes) = self.kept.parts();
        let mut fresh = Emulator::new(SIZE);
        let mut rest = bytes.as_slice();
        for part in &parts {
            fresh.term.resize(Dims((part.cols, part.rows)));
            let (now, later) = rest.split_at(part.length as usize);
            fresh.feed(now);
            rest = later;
        }
        assert!(rest.is_empty(), "the parts' lengths do not add up to the bytes");
        fresh.term.resize(Dims(self.size));
        fresh
    }

    /// The two screens, the last history lines, the cursor and the modes are those of the emulator that lived through
    /// everything; so is what both make of `probe` after that.
    #[track_caller]
    fn assert_equal_after(&mut self, probe: &str) {
        let mut fresh = self.replayed();
        fresh.feed(probe.as_bytes());
        self.lived.feed(probe.as_bytes());
        let lived = &mut self.lived;
        assert_eq!(*fresh.term.mode(), *lived.term.mode(), "modes");
        assert_eq!(fresh.term.grid().cursor.point, lived.term.grid().cursor.point, "cursor");
        if lived.term.mode().contains(TermMode::ALT_SCREEN) {
            assert_eq!(fresh.lines(0), lived.lines(0), "alternate screen");
            fresh.term.swap_alt();
            lived.term.swap_alt();
            assert_eq!(fresh.lines(-HISTORY), lived.lines(-HISTORY), "main screen under the alternate one");
            fresh.term.swap_alt();
            lived.term.swap_alt();
        } else {
            assert_eq!(fresh.lines(-HISTORY), lived.lines(-HISTORY), "main screen");
        }
    }

    #[track_caller]
    fn assert_equal(&mut self) {
        self.assert_equal_after("");
    }
}

fn numbered(word: &str, count: usize) -> String {
    (1..=count).map(|n| format!("{word} {n}\r\n")).collect()
}

/// Fills the screen from the top of a band: a set scroll region shows in where the lines end up.
const PROBE: &str = "\x1b[2J\x1b[5;1Ha\r\nb\r\nc\r\nd\r\ne\r\nf\r\ng\r\nh\r\ni\r\nj\r\nk\r\nl\r\nm\r\nn\r\no\r\np\r\nq\r\nr\r\ns\r\nt\r\nu\r\nv\r\nw\r\nx\r\ny\r\nz";

// Bug: the scrollback lost under vim or another full-screen program.
#[test]
fn shell_output_and_a_full_screen_program_come_back_while_it_runs_and_after_it_left() {
    let mut terminal = Terminal::new();
    terminal.write(numbered("shell", 100));
    terminal.write(format!("{ENTER}\x1b[2J\x1b[Heditor\r\nsecond line"));
    terminal.assert_equal();
    terminal.write(format!("{EXIT}back\r\n"));
    terminal.assert_equal();
}

// Bug: one log for both screens, so a program that redraws evicts the whole history at every restart.
#[test]
fn the_history_under_a_program_that_cut_the_alternate_screen_is_whole() {
    let mut terminal = Terminal::with_caps(8000, 500);
    terminal.write(numbered("shell", 1000));
    terminal.write(ENTER);
    terminal.write(format!("\x1b[2J\x1b[H{}", numbered("redrawn", 200)));
    assert!(terminal.kept.log_cut() && terminal.kept.needs_repaint());
    terminal.write("\x1b[2J\x1b[Hlast frame");
    terminal.assert_equal();
}

// Bug: modes and the scroll region set before a cut are gone, so keys, the mouse and scrolling are wrong.
#[test]
fn a_cut_screen_comes_back_with_its_modes_and_its_scroll_region() {
    let mut alternate = Terminal::with_caps(MAIN_CAP, 200);
    alternate.write(format!("{ENTER}\x1b[?1000h\x1b[?2004h\x1b[3;12r"));
    alternate.write(numbered("redrawn", 100));
    assert!(alternate.kept.needs_repaint());
    let replayed = alternate.replayed();
    assert!(replayed.term.mode().contains(TermMode::MOUSE_REPORT_CLICK | TermMode::BRACKETED_PASTE));
    alternate.assert_equal_after(PROBE);

    let mut main = Terminal::with_caps(200, ALTERNATE_CAP);
    main.write("\x1b[?1h\x1b=\x1b[3;12r");
    main.write("\x1b[20;1Hfiller".repeat(50));
    assert!(main.kept.log_cut());
    // The history of a cut screen is its own matter; the screen after the probe shows the region.
    let mut fresh = main.replayed();
    fresh.feed(PROBE.as_bytes());
    main.lived.feed(PROBE.as_bytes());
    assert_eq!(*fresh.term.mode(), *main.lived.term.mode());
    assert_eq!(fresh.lines(0), main.lived.lines(0));
}

// Bug: modes a full-screen program left different come back as before it started: arrow keys or the mouse wrong
// at the prompt.
#[test]
fn modes_changed_on_the_alternate_screen_hold_after_the_program_left_or_was_killed() {
    let mut terminal = Terminal::new();
    terminal.write(format!("\x1b[?1h$ run\r\n{ENTER}\x1b[?1l\x1b[?1000h\x1b=\x1b[?25l"));
    terminal.assert_equal();
    terminal.write(EXIT);
    terminal.assert_equal();
}

// Bug: a mouse mode or encoding that comes back as another one, because the emulator keeps only the last one set.
#[test]
fn of_the_mouse_modes_and_encodings_the_last_one_set_comes_back() {
    let mut terminal = Terminal::new();
    terminal.write(format!("{ENTER}\x1b[?1003h\x1b[?1000h\x1b[?1006h\x1b[?1005h{EXIT}"));
    terminal.assert_equal();
    terminal.write("\x1b[?1002h\x1b[?1006h");
    terminal.write(format!("{ENTER}{EXIT}"));
    terminal.assert_equal();
}

// Bug: `ESC c` under a full-screen program leaves the main screen uncleared and the cursor in the wrong place. The
// sequence arrives in two reads.
#[test]
fn a_reset_on_the_alternate_screen_clears_everything() {
    let mut terminal = Terminal::new();
    terminal.write(numbered("shell", 60));
    terminal.write(format!("{ENTER}\x1b[?1000h\x1b[3;9rinside\x1b"));
    terminal.write("cafter");
    terminal.assert_equal_after(PROBE);
}

// Bug: a `reset` typed to free a stuck mouse mode is undone by the next full-screen program.
#[test]
fn a_reset_on_the_main_screen_is_not_undone_by_the_next_full_screen_program() {
    let mut terminal = Terminal::new();
    terminal.write("\x1b[?1000h\x1b[?1006h\x1b[3;9r");
    terminal.write("\x1bcprompt\r\n");
    terminal.write(format!("{ENTER}vim{EXIT}"));
    assert!(!terminal.replayed().term.mode().intersects(TermMode::MOUSE_MODE | TermMode::SGR_MOUSE));
    terminal.assert_equal_after(PROBE);
}

// Bug: output scrolls inside a band of the screen after a restart.
#[test]
fn a_scroll_region_comes_back_as_the_terminal_had_it() {
    let mut left_set = Terminal::new();
    left_set.write(format!("$ run\r\n{ENTER}\x1b[3;9rinside{EXIT}"));
    left_set.assert_equal_after(PROBE);

    let mut reset_inside = Terminal::new();
    reset_inside.write(format!("\x1b[3;9r{ENTER}\x1b[r{EXIT}"));
    reset_inside.assert_equal_after(PROBE);

    let mut resized = Terminal::new();
    resized.write("\x1b[3;9rbefore");
    resized.resize(80, 30);
    resized.write(format!("{ENTER}{EXIT}"));
    resized.assert_equal_after(PROBE);
}

// Bug: a screen garbled by a resize that happened under a full-screen program, hours before the restart.
#[test]
fn a_resize_under_a_full_screen_program_is_replayed_before_the_main_screen_returns() {
    let mut terminal = Terminal::new();
    terminal.resize(117, 40);
    let long: String = (1..=80).map(|n| format!("{n} {}\r\n", "x".repeat(100))).collect();
    terminal.write(&long);
    terminal.write(ENTER);
    terminal.resize(60, 20);
    terminal.write("narrow editor");
    terminal.assert_equal();
    terminal.write(EXIT);
    terminal.write("after\r\n");
    terminal.assert_equal();
}

// Bug: a dragged window edge drops output, or costs a reflow per step.
#[test]
fn a_dragged_window_edge_keeps_every_byte_in_at_most_32_parts() {
    let mut terminal = Terminal::new();
    let long = numbered("long", 100);
    terminal.write(&long);
    for step in 0..40 {
        terminal.resize(81 + step, 24);
        terminal.write("tick\r\n");
    }
    terminal.resize(130, 24);
    terminal.write(&long);
    let (parts, bytes) = terminal.kept.parts();
    assert!(parts.len() <= PARTS_PER_SCREEN, "{} parts", parts.len());
    assert_eq!(bytes.len(), 2 * long.len() + 40 * "tick\r\n".len());
    assert_eq!(parts.iter().map(|part| part.length as usize).sum::<usize>(), bytes.len());
    let size_of = |part: Option<&Part>| part.map(|part| (part.cols, part.rows, part.length as usize));
    assert_eq!(size_of(parts.first()), Some((80, 24, long.len())));
    assert_eq!(size_of(parts.last()), Some((130, 24, long.len())));
}

// Bug: text that vanishes on leaving a "screen" the emulator does not have.
#[test]
fn output_after_47_and_1047_is_on_the_main_screen() {
    let mut terminal = Terminal::new();
    terminal.write("\x1b[?1047hfirst\x1b[?1047l\r\n\x1b[?47hsecond\x1b[?47l\r\n");
    assert_eq!(terminal.kept.parts().0.len(), 1);
    assert!(terminal.kept.alternate.is_none());
    terminal.assert_equal();
}

// Bug: "Earlier output was not kept." above a complete history, or a nudge nobody needs.
#[test]
fn only_a_lost_main_byte_is_a_cut_and_only_a_cut_alternate_screen_needs_a_repaint() {
    let mut terminal = Terminal::with_caps(100, 100);
    terminal.write("$ \r\n");
    terminal.write(ENTER);
    assert!(!terminal.kept.needs_repaint());
    terminal.write("x".repeat(300));
    assert!(!terminal.kept.log_cut() && terminal.kept.needs_repaint());
    terminal.write(EXIT);
    assert!(!terminal.kept.needs_repaint());
    terminal.write(ENTER);
    assert!(!terminal.kept.needs_repaint(), "a new entry starts with a whole screen");
    terminal.write(EXIT);
    terminal.write("y".repeat(300));
    assert!(terminal.kept.log_cut() && !terminal.kept.needs_repaint());
}

// Bug: a closed file's text kept in the host.
#[test]
fn nothing_of_the_alternate_screen_is_kept_after_the_exit() {
    let mut terminal = Terminal::new();
    terminal.write(format!("{ENTER}secret text{EXIT}"));
    let (_, bytes) = terminal.kept.parts();
    assert!(!String::from_utf8_lossy(&bytes).contains("secret"));
}

// Bug: memory without a bound, or a replay that begins inside a sequence and prints its rest.
#[test]
fn a_ring_stays_in_its_cap_and_is_never_cut_inside_a_sequence() {
    for cap in 20..60 {
        let mut terminal = Terminal::with_caps(cap, cap);
        terminal.write("\x1b[38;5;123mab\x1b]0;a title\x07".repeat(20));
        terminal.write(ENTER);
        terminal.write("\x1b[38;5;45mcd\x1b]0;a title\x07".repeat(20));
        assert!(terminal.kept.main.log.len() <= cap);
        assert!(terminal.kept.alternate.as_ref().is_some_and(|ring| ring.log.len() <= cap));
        let shown = terminal.replayed().lines(-HISTORY).concat();
        assert!(shown.chars().all(|c| "abcd ".contains(c)), "cap {cap}: {shown:?}");
    }
}
