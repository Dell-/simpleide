//! What waits for a shell to take it. It may hold a password: no type here has `Debug`, and none of it reaches a log,
//! a notice or an error.

use contract::BoundDispatch;
use terminal::{Key, Modifiers};

const MOST_ENTRIES: usize = 256;
const MOST_BYTES: usize = 1 << 20;

pub(crate) enum Input {
    Key(Key, Modifiers),
    Paste(String),
}

impl Input {
    fn bytes(&self) -> usize {
        match self {
            Input::Key(Key::Text(text), _) | Input::Paste(text) => text.len(),
            Input::Key(..) => 1,
        }
    }
}

#[derive(Default)]
pub(crate) struct Held {
    /// Another part's command and its grant: typed before the rest.
    pub(crate) first: Option<(String, BoundDispatch)>,
    pub(crate) entries: Vec<Input>,
    bytes: usize,
    /// An entry did not fit: nothing more is taken, else it would run ahead of those held or without the rest.
    full: bool,
}

impl Held {
    /// Whether something is held and not sent yet, so that new input must not overtake it.
    pub(crate) fn holds(&self) -> bool {
        self.full || self.first.is_some() || !self.entries.is_empty()
    }

    /// The user takes the terminal: a command that still waits is given up, with what its program put behind it. The user
    /// cannot have typed before, since the focus that lets them type takes the terminal.
    pub(crate) fn give_up_command(&mut self) {
        if self.first.is_some() {
            *self = Self::default();
        }
    }

    /// Takes `input` behind what is held; false when there is no room.
    pub(crate) fn push(&mut self, input: Input) -> bool {
        let bytes = self.bytes + input.bytes();
        self.full |= self.entries.len() == MOST_ENTRIES || bytes > MOST_BYTES;
        if !self.full {
            self.bytes = bytes;
            self.entries.push(input);
        }
        !self.full
    }
}
