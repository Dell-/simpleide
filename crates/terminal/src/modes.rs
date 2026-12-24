//! The mode tracker: follows DECSET / DECRST of 1, 25, 1049, 1000, 1002, 1003, 1004, 1005, 1006, 1007
//! (the input encoding relies on it), 2004, DECKPAM / DECKPNM, the scroll region and `ESC c` over the output bytes
//! with a small byte state machine, across chunk boundaries.

use crate::escape::{Scanner, Sequence};

/// The tracked modes. `initial()` is a fresh terminal as alacritty starts it: the cursor shown and alternate scroll on, everything else off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Modes {
    /// 1 (DECCKM).
    pub app_cursor: bool,
    /// 25 (DECTCEM).
    pub cursor_visible: bool,
    /// 1049; the emulator ignores 47 and 1047.
    pub alt_screen: bool,
    /// 1000.
    pub mouse_click: bool,
    /// 1002.
    pub mouse_drag: bool,
    /// 1003.
    pub mouse_motion: bool,
    /// 1004.
    pub focus_events: bool,
    /// 1005.
    pub mouse_utf8: bool,
    /// 1006.
    pub mouse_sgr: bool,
    /// 2004.
    pub bracketed_paste: bool,
    /// 1007 (alternate scroll: the wheel sends cursor keys on the alternate screen).
    pub alternate_scroll: bool,
    /// DECKPAM (`ESC =`) on, DECKPNM (`ESC >`) off.
    pub app_keypad: bool,
}

impl Modes {
    /// The flag a DECSET / DECRST number sets.
    fn flag(&mut self, mode: u16) -> Option<&mut bool> {
        Some(match mode {
            1 => &mut self.app_cursor,
            25 => &mut self.cursor_visible,
            1049 => &mut self.alt_screen,
            1000 => &mut self.mouse_click,
            1002 => &mut self.mouse_drag,
            1003 => &mut self.mouse_motion,
            1004 => &mut self.focus_events,
            1005 => &mut self.mouse_utf8,
            1006 => &mut self.mouse_sgr,
            1007 => &mut self.alternate_scroll,
            2004 => &mut self.bracketed_paste,
            _ => return None,
        })
    }

    /// As the emulator does it: of the mouse reports, and of their encodings, the last one set replaces the others.
    fn set(&mut self, mode: u16, on: bool) {
        if on {
            match mode {
                1000 | 1002 | 1003 => (self.mouse_click, self.mouse_drag, self.mouse_motion) = (false, false, false),
                1005 | 1006 => (self.mouse_utf8, self.mouse_sgr) = (false, false),
                _ => {}
            }
        }
        if let Some(flag) = self.flag(mode) {
            *flag = on;
        }
    }

    pub fn initial() -> Modes {
        Modes {
            app_cursor: false,
            cursor_visible: true,
            alt_screen: false,
            mouse_click: false,
            mouse_drag: false,
            mouse_motion: false,
            focus_events: false,
            mouse_utf8: false,
            mouse_sgr: false,
            bracketed_paste: false,
            alternate_scroll: true,
            app_keypad: false,
        }
    }
}

/// Has no value: the tracker follows every byte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModeError {}

/// The numbers `prefix()` and `absolute()` write, the alternate screen first so the rest lands on the right screen.
const PREFIX_ORDER: [u16; 11] = [1049, 1, 25, 1000, 1002, 1003, 1004, 1005, 1006, 1007, 2004];

#[derive(Debug, Clone)]
pub struct ModeTracker {
    scanner: Scanner,
    modes: Modes,
    /// The scroll region, one for both screens: its first line and, unless it reaches the last, its last one.
    region: Option<(u32, Option<u32>)>,
}

impl Default for ModeTracker {
    fn default() -> Self {
        ModeTracker::new()
    }
}

impl ModeTracker {
    pub fn new() -> ModeTracker {
        ModeTracker { scanner: Scanner::default(), modes: Modes::initial(), region: None }
    }

    /// Follows `chunk`; an escape sequence may be cut at the end of one chunk and continue in the next.
    pub fn feed(&mut self, chunk: &[u8]) {
        let mut rest = chunk;
        loop {
            rest = &rest[self.scanner.plain(rest)..];
            let Some((&byte, after)) = rest.split_first() else {
                return;
            };
            self.step(byte);
            rest = after;
        }
    }

    pub(crate) fn plain(&self, bytes: &[u8]) -> usize {
        self.scanner.plain(bytes)
    }

    /// Follows one byte; `true` when it finished `ESC c`, which makes the terminal a fresh one.
    pub(crate) fn step(&mut self, byte: u8) -> bool {
        match self.scanner.step(byte) {
            Some(Sequence::Esc(b'=')) => self.modes.app_keypad = true,
            Some(Sequence::Esc(b'>')) => self.modes.app_keypad = false,
            Some(Sequence::Esc(b'c')) => {
                (self.modes, self.region) = (Modes::initial(), None);
                return true;
            }
            Some(Sequence::Csi { private: true, params, last: last @ (b'h' | b'l') }) => {
                for mode in params.iter().filter_map(|&mode| u16::try_from(mode).ok()) {
                    self.modes.set(mode, last == b'h');
                }
            }
            Some(Sequence::Csi { private: false, params, last: b'r' }) => {
                let top = params.first().copied().unwrap_or(1).max(1);
                let bottom = params.get(1).copied().filter(|&bottom| bottom != 0);
                if bottom.is_none_or(|bottom| top < bottom) {
                    self.region = (top > 1 || bottom.is_some()).then_some((top, bottom));
                }
            }
            _ => {}
        }
        false
    }

    pub(crate) fn alt_screen(&self) -> bool {
        self.modes.alt_screen
    }

    /// A change of the terminal's size takes the scroll region away.
    pub(crate) fn clear_region(&mut self) {
        self.region = None;
    }

    /// Sets the scroll region, or the whole screen when there is none; either moves the cursor home.
    pub(crate) fn region_sequence(&self) -> Vec<u8> {
        match self.region {
            None => b"\x1b[r".to_vec(),
            Some((top, None)) => format!("\x1b[{top}r").into_bytes(),
            Some((top, Some(bottom))) => format!("\x1b[{top};{bottom}r").into_bytes(),
        }
    }

    /// Every tracked mode written out, the ones that are off first: brings a terminal in any state to `modes()`.
    pub(crate) fn absolute(&self) -> Vec<u8> {
        let mut now = self.modes;
        let mut numbers = PREFIX_ORDER.map(|mode| (now.flag(mode).is_some_and(|on| *on), mode));
        numbers.sort_by_key(|&(on, _)| on);
        let mut bytes = Vec::new();
        for (on, mode) in numbers {
            let end = if on { 'h' } else { 'l' };
            bytes.extend_from_slice(format!("\x1b[?{mode}{end}").as_bytes());
        }
        bytes.extend_from_slice(if self.modes.app_keypad { b"\x1b=" } else { b"\x1b>" });
        bytes
    }

    /// The modes after everything fed so far.
    pub fn modes(&self) -> Result<Modes, ModeError> {
        Ok(self.modes)
    }

    /// The bytes (DECSET / DECRST / DECKPAM / DECKPNM sequences) that bring a fresh terminal, or a fresh tracker
    /// fed with them, to `modes()`. Only what differs from a fresh terminal.
    pub fn prefix(&self) -> Result<Vec<u8>, ModeError> {
        let mut now = self.modes;
        let mut fresh = Modes::initial();
        let mut bytes = Vec::new();
        for mode in PREFIX_ORDER {
            let (now, fresh) = (now.flag(mode).copied(), fresh.flag(mode).copied());
            if now != fresh {
                let end = if now == Some(true) { 'h' } else { 'l' };
                bytes.extend_from_slice(format!("\x1b[?{mode}{end}").as_bytes());
            }
        }
        if self.modes.app_keypad {
            bytes.extend_from_slice(b"\x1b=");
        }
        Ok(bytes)
    }
}
