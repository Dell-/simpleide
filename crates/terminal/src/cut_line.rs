//! The line that tells of output the host did not keep: a row of the view above the first kept line, not of the grid,
//! so no selection or copy has it.

use std::cell::Cell;

use crate::screen::{Screen, Scroll, Scrollback};

pub(crate) struct CutLine {
    /// The scrollback's length when last looked at; none once there is nothing to tell.
    kept: Cell<Option<usize>>,
    /// The view was moved up past the first kept line.
    above: Cell<bool>,
}

impl CutLine {
    pub fn new(log_cut: bool) -> CutLine {
        CutLine { kept: Cell::new(log_cut.then_some(0)), above: Cell::new(false) }
    }

    /// Ends the line for good once the scrollback is full, or shorter than it was: it was cleared.
    pub fn follow(&self, screen: &Screen) -> Option<Scrollback> {
        let kept = self.kept.get()?;
        let now = screen.scrollback()?;
        let lasts = !now.full && now.lines >= kept;
        self.kept.set(lasts.then_some(now.lines));
        lasts.then_some(now)
    }

    /// A new size moves lines between the screen and the scrollback: that is no clearing. The alternate screen hides
    /// how many are left.
    pub fn resized(&self, screen: &Screen) {
        if self.kept.get().is_some() {
            self.kept.set(Some(screen.scrollback().map_or(0, |scrollback| scrollback.lines)));
        }
    }

    pub fn shown(&self, screen: &Screen) -> bool {
        self.above.get() && self.follow(screen).is_some_and(|scrollback| scrollback.back == scrollback.lines)
    }

    pub fn scroll(&self, screen: &Screen, scroll: Scroll) {
        let scroll = match scroll {
            // The first line down only takes the row away.
            Scroll::Lines(lines) if lines < 0 && self.shown(screen) => Scroll::Lines(lines + 1),
            other => other,
        };
        let scrollback = self.follow(screen);
        let up = match scroll {
            Scroll::Lines(lines) => usize::try_from(lines).unwrap_or(0),
            Scroll::PageUp => scrollback.map_or(0, |scrollback| scrollback.page),
            Scroll::Top => usize::MAX,
            Scroll::PageDown | Scroll::Bottom => 0,
        };
        self.above.set(scrollback.is_some_and(|scrollback| up > scrollback.lines - scrollback.back));
        screen.scroll(scroll);
    }
}
