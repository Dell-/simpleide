/// In the order a key spells them; each with the spellings it is read from.
const MODIFIERS: [(&str, &[&str]); 4] =
    [("ctrl-", &["ctrl-"]), ("alt-", &["alt-"]), ("cmd-", &["cmd-", "super-", "win-"]), ("shift-", &["shift-"])];

const NAMED: [&str; 27] = [
    "enter",
    "tab",
    "space",
    "escape",
    "backspace",
    "delete",
    "insert",
    "home",
    "end",
    "pageup",
    "pagedown",
    "up",
    "down",
    "left",
    "right",
    "f1",
    "f2",
    "f3",
    "f4",
    "f5",
    "f6",
    "f7",
    "f8",
    "f9",
    "f10",
    "f11",
    "f12",
];

/// One press of a known key: `ctrl-`, `alt-`, `cmd-`, `shift-` in this order, then the key.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Key(String);

impl Key {
    pub fn parse(text: &str) -> Option<Key> {
        let mut rest = text;
        let mut spelled = String::new();
        let mut shift = false;
        for (modifier, spellings) in MODIFIERS {
            let Some(after) = spellings.iter().find_map(|spelling| rest.strip_prefix(spelling)) else {
                continue;
            };
            spelled.push_str(modifier);
            shift |= modifier == "shift-";
            rest = after;
        }
        // Systems report Shift with a sign or a digit as the sign it makes, without Shift.
        let known = match rest.as_bytes() {
            [one] => one.is_ascii_graphic() && !one.is_ascii_uppercase() && (!shift || one.is_ascii_lowercase()),
            _ => NAMED.contains(&rest),
        };
        known.then(|| Key(spelled + rest))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}
