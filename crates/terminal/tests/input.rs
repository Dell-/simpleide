//! Key and paste encoding: pure, no PTY.

use terminal::{
    Key, Modifiers, MouseAction, MouseEncoding, MouseEvent, PointerButton, encode_key, encode_mouse, encode_paste, mac_key,
};

const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
const SHIFT: Modifiers = Modifiers { shift: true, ..NONE };
const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };
const ALT: Modifiers = Modifiers { alt: true, ..NONE };

fn keys(key: Key, mods: Modifiers) -> Option<Vec<u8>> {
    encode_key(&key, mods, false)
}

#[test]
fn typed_text_goes_through_unchanged_in_any_script() {
    assert_eq!(keys(Key::Text("a".into()), NONE).unwrap(), b"a");
    assert_eq!(
        keys(Key::Text("\u{3b3}\u{3b5}\u{3b9}\u{3ac}".into()), NONE).unwrap(),
        "\u{3b3}\u{3b5}\u{3b9}\u{3ac}".as_bytes()
    );
}

#[test]
fn alt_prefixes_text_with_escape() {
    assert_eq!(keys(Key::Text("x".into()), ALT).unwrap(), b"\x1bx");
}

#[test]
fn ctrl_letters_are_control_characters_and_ctrl_c_interrupts() {
    assert_eq!(keys(Key::Char('c'), CTRL).unwrap(), [3]);
    assert_eq!(keys(Key::Char('d'), CTRL).unwrap(), [4]);
    assert_eq!(keys(Key::Char('['), CTRL).unwrap(), [0x1b]);
    assert_eq!(keys(Key::Char('1'), CTRL), None);
}

#[test]
fn enter_is_cr_and_shift_enter_is_escape_cr_for_claude_code() {
    assert_eq!(keys(Key::Enter, NONE).unwrap(), b"\r");
    assert_eq!(keys(Key::Enter, SHIFT).unwrap(), b"\x1b\r");
}

#[test]
fn editing_keys() {
    assert_eq!(keys(Key::Backspace, NONE).unwrap(), [0x7f]);
    assert_eq!(keys(Key::Tab, NONE).unwrap(), b"\t");
    assert_eq!(keys(Key::Tab, SHIFT).unwrap(), b"\x1b[Z");
    assert_eq!(keys(Key::Escape, NONE).unwrap(), [0x1b]);
    assert_eq!(keys(Key::Delete, NONE).unwrap(), b"\x1b[3~");
    assert_eq!(keys(Key::PageUp, NONE).unwrap(), b"\x1b[5~");
    assert_eq!(keys(Key::PageDown, NONE).unwrap(), b"\x1b[6~");
}

#[test]
fn arrows_follow_the_application_cursor_mode_and_carry_modifiers() {
    assert_eq!(encode_key(&Key::Up, NONE, false).unwrap(), b"\x1b[A");
    assert_eq!(encode_key(&Key::Up, NONE, true).unwrap(), b"\x1bOA");
    assert_eq!(encode_key(&Key::Home, NONE, true).unwrap(), b"\x1bOH");
    assert_eq!(encode_key(&Key::Left, CTRL, true).unwrap(), b"\x1b[1;5D");
    assert_eq!(encode_key(&Key::Right, SHIFT, false).unwrap(), b"\x1b[1;2C");
}

#[test]
fn function_keys() {
    assert_eq!(keys(Key::F(1), NONE).unwrap(), b"\x1bOP");
    assert_eq!(keys(Key::F(5), NONE).unwrap(), b"\x1b[15~");
    assert_eq!(keys(Key::F(12), NONE).unwrap(), b"\x1b[24~");
}

#[test]
fn bracketed_paste_wraps_the_text_and_keeps_its_lines() {
    assert_eq!(encode_paste("a\nb\nc", true), b"\x1b[200~a\nb\nc\x1b[201~");
}

#[test]
fn a_paste_cannot_close_the_brackets_early() {
    assert_eq!(encode_paste("x\x1b[201~y", true), b"\x1b[200~x[201~y\x1b[201~");
}

#[test]
fn plain_paste_turns_newlines_into_enter() {
    assert_eq!(encode_paste("ls\nls", false), b"ls\rls");
}

fn mouse(button: PointerButton, action: MouseAction, mods: Modifiers, row: usize, col: usize) -> MouseEvent {
    MouseEvent { button, action, mods, row, col }
}

fn press(button: PointerButton, row: usize, col: usize) -> MouseEvent {
    mouse(button, MouseAction::Press, NONE, row, col)
}

fn sgr(event: &MouseEvent) -> String {
    String::from_utf8(encode_mouse(event, MouseEncoding::Sgr)).unwrap()
}

#[test]
fn sgr_reports_count_cells_from_one_and_end_with_m_on_release() {
    assert_eq!(sgr(&press(PointerButton::Left, 0, 0)), "\x1b[<0;1;1M");
    assert_eq!(sgr(&press(PointerButton::Middle, 4, 9)), "\x1b[<1;10;5M");
    assert_eq!(sgr(&press(PointerButton::Right, 4, 9)), "\x1b[<2;10;5M");
    let release = mouse(PointerButton::Left, MouseAction::Release, NONE, 4, 9);
    assert_eq!(sgr(&release), "\x1b[<0;10;5m", "SGR keeps the button on release");
}

#[test]
fn the_wheel_is_button_64_and_65() {
    assert_eq!(sgr(&press(PointerButton::WheelUp, 2, 3)), "\x1b[<64;4;3M");
    assert_eq!(sgr(&press(PointerButton::WheelDown, 2, 3)), "\x1b[<65;4;3M");
}

#[test]
fn modifiers_and_motion_add_to_the_button_code() {
    let all = Modifiers { shift: true, ctrl: true, alt: true };
    assert_eq!(sgr(&mouse(PointerButton::Left, MouseAction::Press, SHIFT, 0, 0)), "\x1b[<4;1;1M");
    assert_eq!(sgr(&mouse(PointerButton::Left, MouseAction::Press, ALT, 0, 0)), "\x1b[<8;1;1M");
    assert_eq!(sgr(&mouse(PointerButton::Left, MouseAction::Press, CTRL, 0, 0)), "\x1b[<16;1;1M");
    assert_eq!(sgr(&mouse(PointerButton::WheelUp, MouseAction::Press, all, 0, 0)), "\x1b[<92;1;1M");
    assert_eq!(sgr(&mouse(PointerButton::Left, MouseAction::Motion, NONE, 0, 0)), "\x1b[<32;1;1M");
    assert_eq!(sgr(&mouse(PointerButton::None, MouseAction::Motion, NONE, 0, 0)), "\x1b[<35;1;1M");
}

#[test]
fn the_default_encoding_adds_32_to_every_byte_and_reports_release_as_button_3() {
    let enc = |event: &MouseEvent| encode_mouse(event, MouseEncoding::Default);
    assert_eq!(enc(&press(PointerButton::Left, 4, 9)), b"\x1b[M \x2a\x25".to_vec());
    let release = mouse(PointerButton::Left, MouseAction::Release, NONE, 4, 9);
    assert_eq!(enc(&release), b"\x1b[M#\x2a\x25".to_vec());
    assert_eq!(enc(&press(PointerButton::WheelDown, 0, 0)), b"\x1b[Ma!!".to_vec());
}

#[test]
fn the_default_encoding_cannot_say_a_cell_beyond_223_and_sends_nothing_then() {
    let enc = |row, col| encode_mouse(&press(PointerButton::Left, row, col), MouseEncoding::Default);
    assert_eq!(enc(222, 222), vec![0x1b, b'[', b'M', 32, 255, 255], "the last cell that fits");
    assert!(enc(0, 223).is_empty() && enc(223, 0).is_empty());
}

#[test]
fn the_utf8_encoding_writes_big_cells_as_characters_and_stops_at_2015() {
    let enc = |row, col| encode_mouse(&press(PointerButton::Left, row, col), MouseEncoding::Utf8);
    assert_eq!(enc(4, 9), b"\x1b[M \x2a\x25".to_vec());
    let mut wide = b"\x1b[M ".to_vec();
    wide.extend("\u{14c}!".as_bytes());
    assert_eq!(enc(0, 299), wide, "column 300 is U+014C");
    assert_eq!(enc(2014, 2014), "\x1b[M \u{7ff}\u{7ff}".as_bytes(), "the last cell that fits");
    assert!(enc(0, 2015).is_empty() && enc(2015, 0).is_empty());
}

// Breaks (bug): on macOS Cmd or Option with an arrow or Backspace does nothing in the shell's line, Option with a letter
// sends ESC before the character, or a Cmd key of the app reaches the shell.
#[test]
fn macos_edits_the_line_with_cmd_and_option_and_types_with_option() {
    let sent = |key: Key, mods, cmd| mac_key(key, mods, cmd).and_then(|(key, mods)| keys(key, mods));
    for (key, mods, cmd, bytes) in [
        (Key::Left, NONE, true, "\x01"),
        (Key::Right, NONE, true, "\x05"),
        (Key::Backspace, NONE, true, "\x15"),
        (Key::Delete, NONE, true, "\x0b"),
        (Key::Left, ALT, false, "\x1bb"),
        (Key::Right, ALT, false, "\x1bf"),
        (Key::Backspace, ALT, false, "\x1b\x7f"),
        (Key::Delete, ALT, false, "\x1bd"),
        (Key::Text("\u{2202}".into()), ALT, false, "\u{2202}"),
        (Key::Enter, ALT, false, "\x1b\r"),
        (Key::Left, NONE, false, "\x1b[D"),
        (Key::Char('c'), CTRL, false, "\x03"),
    ] {
        assert_eq!(sent(key.clone(), mods, cmd).as_deref(), Some(bytes.as_bytes()), "{key:?} {mods:?} cmd {cmd}");
    }
    assert_eq!(sent(Key::Text("k".into()), NONE, true), None);
    assert_eq!(sent(Key::Left, SHIFT, true), None);
}
