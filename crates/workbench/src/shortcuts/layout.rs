use super::{Key, System};

/// The signs that a Ukrainian layout of Linux reports for others of the US keyboard: written, reported.
const LINUX: [(char, char); 7] = [('`', '\''), ('/', '.'), ('?', ','), ('@', '"'), ('$', ';'), ('^', ':'), ('&', '?')];
/// The same, for a press with Ctrl only.
const LINUX_WITH_CTRL: [(char, char); 4] = [('~', '^'), ('{', '['), ('}', ']'), ('|', '\\')];

/// The active keyboard layout, as far as it changes what a key reports.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    #[default]
    AsWritten,
    UkrainianLinux,
    UkrainianWindows,
}

impl Layout {
    /// `name` as gpui tells it.
    pub fn of(system: System, name: &str) -> Layout {
        match (system, name) {
            (System::Linux, "Ukrainian" | "Ukrainian (Windows)") => Layout::UkrainianLinux,
            (System::Windows, "Ukrainian" | "Ukrainian (Enhanced)") => Layout::UkrainianWindows,
            _ => Layout::AsWritten,
        }
    }

    /// No for a key with a sign unless the layout is `AsWritten`.
    pub fn can_record(self, key: &Key) -> bool {
        self == Layout::AsWritten || !key.as_str().ends_with(|c: char| c.is_ascii_punctuation())
    }

    /// The key that the physical key of `key` reports, where that is another one and it is known.
    pub(super) fn report(self, key: &Key) -> Option<Key> {
        if self != Layout::UkrainianLinux {
            return None;
        }
        let mut modifiers = key.as_str().chars();
        let written = modifiers.next_back()?;
        let modifiers = modifiers.as_str();
        let with_ctrl: &[(char, char)] = if modifiers.starts_with("ctrl-") { &LINUX_WITH_CTRL } else { &[] };
        let (_, reported) = LINUX.iter().chain(with_ctrl).find(|(sign, _)| *sign == written)?;
        Key::parse(&format!("{modifiers}{reported}"))
    }
}
