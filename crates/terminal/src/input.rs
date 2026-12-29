//! Keys and pasted text as the bytes a program in the terminal expects.

/// A key as the window system reports it, without any toolkit type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    /// Text the key produced (layout applied, Latin or Cyrillic).
    Text(String),
    /// The key's own character, for Ctrl combinations (`Ctrl+C` is `Char('c')`).
    Char(char),
    Enter,
    Backspace,
    Tab,
    Escape,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Delete,
    /// Function key 1..=12.
    F(u8),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

/// The key as a macOS terminal takes it. Cmd (`cmd`) and Option edit the line as in every text field there, through the
/// shell's own keys, and Option typed with a letter gives the character of the keyboard layout. `None`: not for the shell.
pub fn mac_key(key: Key, mods: Modifiers, cmd: bool) -> Option<(Key, Modifiers)> {
    let ctrl = |c| Some((Key::Char(c), Modifiers { ctrl: true, ..Modifiers::default() }));
    let meta = |c: &str| Some((Key::Text(c.into()), Modifiers { alt: true, ..Modifiers::default() }));
    let option = mods == Modifiers { alt: true, ..Modifiers::default() };
    match key {
        _ if cmd && mods != Modifiers::default() => None,
        Key::Left if cmd => ctrl('a'),
        Key::Right if cmd => ctrl('e'),
        Key::Backspace if cmd => ctrl('u'),
        Key::Delete if cmd => ctrl('k'),
        _ if cmd => None,
        Key::Left if option => meta("b"),
        Key::Right if option => meta("f"),
        Key::Delete if option => meta("d"),
        Key::Text(_) => Some((key, Modifiers { alt: false, ..mods })),
        _ => Some((key, mods)),
    }
}

/// The bytes for a key press, or `None` when the key sends nothing.
/// `app_cursor` is the program's application cursor mode (DECCKM).
pub fn encode_key(key: &Key, mods: Modifiers, app_cursor: bool) -> Option<Vec<u8>> {
    // xterm's modifier parameter: 1 = none, +1 shift, +2 alt, +4 ctrl.
    let param = 1 + u8::from(mods.shift) + 2 * u8::from(mods.alt) + 4 * u8::from(mods.ctrl);
    let bytes = match key {
        Key::Text(text) => text.as_bytes().to_vec(),
        Key::Char(c) => vec![control_byte(*c).filter(|_| mods.ctrl)?],
        // Shift+Enter and Alt+Enter are ESC CR: a new line inside Claude Code's prompt.
        Key::Enter if mods.shift || mods.alt => return Some(b"\x1b\r".to_vec()),
        Key::Enter => b"\r".to_vec(),
        Key::Backspace => vec![0x7f],
        Key::Tab if mods.shift => return Some(b"\x1b[Z".to_vec()),
        Key::Tab => b"\t".to_vec(),
        Key::Escape => vec![0x1b],
        Key::Up => cursor_key('A', param, app_cursor),
        Key::Down => cursor_key('B', param, app_cursor),
        Key::Right => cursor_key('C', param, app_cursor),
        Key::Left => cursor_key('D', param, app_cursor),
        Key::Home => cursor_key('H', param, app_cursor),
        Key::End => cursor_key('F', param, app_cursor),
        Key::Insert => tilde_key(2, param),
        Key::Delete => tilde_key(3, param),
        Key::PageUp => tilde_key(5, param),
        Key::PageDown => tilde_key(6, param),
        Key::F(n @ 1..=4) => {
            let letter = char::from(b'O' + n); // F1..F4 = P..S
            if param > 1 {
                format!("\x1b[1;{param}{letter}").into_bytes()
            } else {
                format!("\x1bO{letter}").into_bytes()
            }
        }
        Key::F(n @ 5..=12) => tilde_key([15, 17, 18, 19, 20, 21, 23, 24][usize::from(n - 5)], param),
        Key::F(_) => return None,
    };
    // Alt sends ESC first; the other keys carry Alt in their own sequence.
    if mods.alt && matches!(key, Key::Text(_) | Key::Char(_) | Key::Backspace) {
        return Some([&[0x1b][..], &bytes].concat());
    }
    Some(bytes)
}

fn control_byte(c: char) -> Option<u8> {
    match c.to_ascii_lowercase() {
        'a'..='z' => Some(c.to_ascii_lowercase() as u8 & 0x1f),
        ' ' | '@' | '2' => Some(0),
        '[' => Some(0x1b),
        '\\' => Some(0x1c),
        ']' => Some(0x1d),
        '^' | '6' => Some(0x1e),
        '_' | '/' => Some(0x1f),
        _ => None,
    }
}

fn cursor_key(letter: char, param: u8, app_cursor: bool) -> Vec<u8> {
    if param > 1 {
        format!("\x1b[1;{param}{letter}").into_bytes()
    } else if app_cursor {
        format!("\x1bO{letter}").into_bytes()
    } else {
        format!("\x1b[{letter}").into_bytes()
    }
}

fn tilde_key(code: u8, param: u8) -> Vec<u8> {
    if param > 1 { format!("\x1b[{code};{param}~").into_bytes() } else { format!("\x1b[{code}~").into_bytes() }
}

/// Pasted text: wrapped in the bracketed paste markers when the program asked for them, else with newlines as Enter.
pub fn encode_paste(text: &str, bracketed: bool) -> Vec<u8> {
    if bracketed {
        // An ESC inside the text could close the brackets early and run the rest as typed commands.
        let safe = text.replace('\x1b', "");
        return format!("\x1b[200~{safe}\x1b[201~").into_bytes();
    }
    text.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
}

/// Typed text for a shell: control characters removed but line breaks and tabs, each line break one CR,
/// trailing line breaks and tabs dropped, then exactly one CR at the end; no bytes when nothing is left.
pub fn encode_typed(text: &str) -> Vec<u8> {
    let kept: String = text.chars().filter(|c| matches!(c, '\r' | '\n' | '\t') || !c.is_control()).collect();
    let body = kept.trim_end_matches(['\r', '\n', '\t']);
    if body.is_empty() {
        return Vec::new();
    }
    let mut typed = body.replace("\r\n", "\r").replace('\n', "\r");
    typed.push('\r');
    typed.into_bytes()
}

/// How much of the mouse a program asked for (DECSET 1000 / 1002 / 1003).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseTracking {
    /// Presses, releases and the wheel.
    Click,
    /// Also motion while a button is held.
    Drag,
    /// Also motion with no button.
    Motion,
}

/// How the program wants the reports written (DECSET 1006 / 1005, else the default).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseEncoding {
    Default,
    Utf8,
    Sgr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerButton {
    Left,
    Middle,
    Right,
    WheelUp,
    WheelDown,
    /// Motion with no button held.
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseAction {
    Press,
    Release,
    Motion,
}

/// One mouse event at a cell of the visible screen (0-based).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MouseEvent {
    pub button: PointerButton,
    pub action: MouseAction,
    pub mods: Modifiers,
    pub row: usize,
    pub col: usize,
}

/// The report bytes of a mouse event, as xterm writes them; none for a cell the encoding cannot say.
pub fn encode_mouse(event: &MouseEvent, encoding: MouseEncoding) -> Vec<u8> {
    let release = event.action == MouseAction::Release;
    let mut code = match event.button {
        PointerButton::Left => 0,
        PointerButton::Middle => 1,
        PointerButton::Right => 2,
        PointerButton::None => 3,
        PointerButton::WheelUp => 64,
        PointerButton::WheelDown => 65,
    };
    // Only SGR names the button of a release; the other encodings cannot.
    if release && encoding != MouseEncoding::Sgr {
        code = 3;
    }
    code += 4 * u32::from(event.mods.shift) + 8 * u32::from(event.mods.alt) + 16 * u32::from(event.mods.ctrl);
    if event.action == MouseAction::Motion {
        code += 32;
    }
    let (col, row) = (event.col + 1, event.row + 1);
    // The default and UTF-8 encodings have no way to say a cell beyond their range: no report (alacritty).
    let limit = match encoding {
        MouseEncoding::Sgr => usize::MAX,
        MouseEncoding::Utf8 => 2015,
        MouseEncoding::Default => 223,
    };
    if col > limit || row > limit {
        return Vec::new();
    }
    match encoding {
        MouseEncoding::Sgr => format!("\x1b[<{code};{col};{row}{}", if release { 'm' } else { 'M' }).into_bytes(),
        MouseEncoding::Utf8 => {
            let mut bytes = b"\x1b[M".to_vec();
            for value in [code as usize, col, row] {
                let mut buf = [0; 4];
                bytes.extend(char::from_u32(32 + value as u32).unwrap_or(' ').encode_utf8(&mut buf).as_bytes());
            }
            bytes
        }
        MouseEncoding::Default => {
            vec![0x1b, b'[', b'M', 32 + code as u8, 32 + col as u8, 32 + row as u8]
        }
    }
}
