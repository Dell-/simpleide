//! A key as a system writes it, this computer's or another one's.

use contract::shortcuts::PerSystem;
use workbench::shortcuts::System;

use crate::shortcuts::of_system;

struct Modifier {
    spelled: &'static str,
    sign: &'static str,
    word: PerSystem<&'static str>,
}

/// In the order a cap has them.
const MODIFIERS: [Modifier; 4] = [
    modifier("ctrl-", "⌃", PerSystem::mac_or_pc("Control", "Ctrl")),
    modifier("alt-", "⌥", PerSystem::mac_or_pc("Option", "Alt")),
    modifier("shift-", "⇧", PerSystem::same("Shift")),
    modifier("cmd-", "⌘", PerSystem { macos: "Command", windows: "Win", linux: "Super" }),
];

const fn modifier(spelled: &'static str, sign: &'static str, word: PerSystem<&'static str>) -> Modifier {
    Modifier { spelled, sign, word }
}

/// The signs that Shift makes on a US keyboard, and the keys they are made from. A key spells the sign; a cap names
/// what is pressed.
const SHIFTED: &str = "~!@#$%^&*()_+{}|:\"<>?";
const UNSHIFTED: &str = "`1234567890-=[]\\;',./";

pub(super) fn drawn(key: &str, system: System) -> String {
    let (held, name) = press(key);
    let mac = system == System::Macos;
    let mut parts: Vec<String> = held
        .iter()
        .map(|modifier| if mac { modifier.sign } else { of_system(modifier.word, system) }.to_owned())
        .collect();
    parts.push(match name {
        "backspace" if mac => "⌫".to_owned(),
        "delete" if mac => "⌦".to_owned(),
        "enter" if mac => "⏎".to_owned(),
        "left" if mac => "←".to_owned(),
        "right" if mac => "→".to_owned(),
        "up" if mac => "↑".to_owned(),
        "down" if mac => "↓".to_owned(),
        _ => named(name),
    });
    parts.join(if mac { "" } else { "+" })
}

/// The key in words, for the accessible name.
pub(super) fn words(key: &str, system: System) -> String {
    let (mut held, name) = press(key);
    let mac = system == System::Macos;
    if mac {
        // Spoken as Apple names a key: Command first.
        held.sort_by_key(|modifier| ["cmd-", "alt-", "ctrl-", "shift-"].iter().position(|&it| it == modifier.spelled));
    }
    let mut parts: Vec<String> = held.iter().map(|modifier| of_system(modifier.word, system).to_owned()).collect();
    parts.push(match name {
        "backspace" if mac => "Delete".to_owned(),
        "delete" if mac => "Forward Delete".to_owned(),
        "enter" if mac => "Return".to_owned(),
        _ => named(name),
    });
    parts.join(" ")
}

/// The modifiers to hold, in a cap's order, and the key to press.
fn press(key: &str) -> (Vec<&'static Modifier>, &str) {
    let mut name = key;
    let mut spelled = Vec::new();
    // A key spells them in another order than a cap has them.
    for prefix in ["ctrl-", "alt-", "cmd-", "shift-"] {
        if let Some(rest) = name.strip_prefix(prefix) {
            spelled.push(prefix);
            name = rest;
        }
    }
    if let [sign] = name.as_bytes()
        && let Some(at) = SHIFTED.find(char::from(*sign))
    {
        spelled.push("shift-");
        name = &UNSHIFTED[at..=at];
    }
    (MODIFIERS.iter().filter(|modifier| spelled.contains(&modifier.spelled)).collect(), name)
}

/// The key's name where every system writes it alike.
fn named(name: &str) -> String {
    match name {
        "pageup" => "Page Up".to_owned(),
        "pagedown" => "Page Down".to_owned(),
        "escape" => "Esc".to_owned(),
        _ => {
            let mut rest = name.chars();
            rest.next().map(|first| first.to_ascii_uppercase()).into_iter().chain(rest).collect()
        }
    }
}
