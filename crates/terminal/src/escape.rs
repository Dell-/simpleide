//! The one escape-sequence grammar of the host side: the mode tracker reads the finished sequences from it, the log asks
//! whether a cut would land inside one and the replay where it is between two. A byte state machine, no emulator, so it never allocates past a few parameters.

const ESC: u8 = 0x1b;
const BEL: u8 = 0x07;
/// CAN and SUB abort a sequence.
const ABORTS: [u8; 2] = [0x18, 0x1a];
const MAX_PARAMS: usize = 16;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum State {
    #[default]
    Ground,
    Esc,
    Csi,
    /// OSC, DCS, SOS, PM, APC: a string up to BEL or ST.
    Str,
    StrEsc,
}

/// A finished sequence the tracker cares about.
#[derive(Debug, PartialEq, Eq)]
pub enum Sequence<'a> {
    /// `ESC <last>` with no intermediate byte.
    Esc(u8),
    /// `CSI [?] params last` with numeric parameters only.
    Csi { private: bool, params: &'a [u32], last: u8 },
}

#[derive(Debug, Clone, Default)]
pub struct Scanner {
    state: State,
    private: bool,
    /// An intermediate or a non-numeric parameter byte was seen: the sequence is not one we read.
    other: bool,
    params: Vec<u32>,
    current: u32,
    has_current: bool,
}

impl Scanner {
    /// True between sequences: a cut here splits nothing.
    pub fn is_ground(&self) -> bool {
        self.state == State::Ground
    }

    /// True after the `ESC` that may end a string.
    pub(crate) fn in_string_end(&self) -> bool {
        self.state == State::StrEsc
    }

    /// How many of the first `bytes` change nothing: between sequences only an `ESC` begins one.
    pub(crate) fn plain(&self, bytes: &[u8]) -> usize {
        if !self.is_ground() {
            return 0;
        }
        bytes.iter().position(|&byte| byte == ESC).unwrap_or(bytes.len())
    }

    /// Consumes one byte; returns the sequence it finished, if it is one of the readable kinds.
    pub fn step(&mut self, byte: u8) -> Option<Sequence<'_>> {
        match self.state {
            State::Ground => {
                if byte == ESC {
                    self.begin();
                }
                None
            }
            State::Esc => self.step_esc(byte),
            State::Csi => self.step_csi(byte),
            State::Str => {
                match byte {
                    BEL => self.state = State::Ground,
                    ESC => self.state = State::StrEsc,
                    b if ABORTS.contains(&b) => self.state = State::Ground,
                    _ => {}
                }
                None
            }
            State::StrEsc => {
                if byte == b'\\' {
                    self.state = State::Ground;
                    return None;
                }
                self.begin();
                self.step_esc(byte)
            }
        }
    }

    fn begin(&mut self) {
        self.state = State::Esc;
        self.private = false;
        self.other = false;
        self.params.clear();
        self.current = 0;
        self.has_current = false;
    }

    fn step_esc(&mut self, byte: u8) -> Option<Sequence<'_>> {
        match byte {
            ESC => {}
            b'[' => self.state = State::Csi,
            b']' | b'P' | b'X' | b'^' | b'_' => self.state = State::Str,
            0x20..=0x2f => self.other = true,
            b if ABORTS.contains(&b) => self.state = State::Ground,
            _ => {
                self.state = State::Ground;
                return (!self.other).then_some(Sequence::Esc(byte));
            }
        }
        None
    }

    fn step_csi(&mut self, byte: u8) -> Option<Sequence<'_>> {
        match byte {
            ESC => self.begin(),
            b if ABORTS.contains(&b) => self.state = State::Ground,
            b'0'..=b'9' => {
                self.current = self.current.saturating_mul(10).saturating_add(u32::from(byte - b'0'));
                self.has_current = true;
            }
            b';' => self.push_param(),
            b'?' if !self.private && !self.has_current && self.params.is_empty() => self.private = true,
            0x40..=0x7e => {
                self.state = State::Ground;
                if self.has_current {
                    self.push_param();
                }
                return (!self.other).then_some(Sequence::Csi { private: self.private, params: &self.params, last: byte });
            }
            _ => self.other = true,
        }
        None
    }

    fn push_param(&mut self) {
        if self.params.len() < MAX_PARAMS {
            self.params.push(self.current);
        }
        self.current = 0;
        self.has_current = false;
    }
}
