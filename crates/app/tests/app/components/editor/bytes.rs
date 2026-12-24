//! What a save from the real editor leaves of the file it opened: its bytes, its mode, its link.

use std::os::unix::fs::symlink;

use super::*;

type Encode<'a> = &'a dyn Fn(&str) -> Vec<u8>;

fn utf16(text: &str, unit: fn(u16) -> [u8; 2]) -> Vec<u8> {
    std::iter::once(0xfeff).chain(text.encode_utf16()).flat_map(unit).collect()
}

// Breaks (bug): a save that normalises line endings, adds a final newline, strips trailing spaces or loses the
// byte-order mark: lines in `git diff` that the user did not touch.
#[gpui_kit::test]
fn a_save_changes_only_the_bytes_of_the_edited_line(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let plain = |text: &str| text.as_bytes().to_vec();
    let bom = |text: &str| [&b"\xef\xbb\xbf"[..], text.as_bytes()].concat();
    let le = |text: &str| utf16(text, u16::to_le_bytes);
    let be = |text: &str| utf16(text, u16::to_be_bytes);
    let rows: [(&str, &str, Encode); 8] = [
        ("lf", "one\ntwo\nthree\n", &plain),
        ("crlf", "one\r\ntwo\r\nthree\r\n", &plain),
        ("mixed", "one\r\ntwo\nthree\r\nfour\n", &plain),
        ("bom", "one\ntwo\n", &bom),
        ("utf16le", "one\r\ntwo\r\n", &le),
        ("utf16be", "one\ntwo\n", &be),
        ("no-final-newline", "one\ntwo", &plain),
        ("trailing-spaces", "one  \ntwo\t \n   \n\n\n", &plain),
    ];
    for (name, text, bytes) in rows {
        std::fs::write(folder.join(name), bytes(text)).unwrap();
    }
    let app = opened(cx, &folder);
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    for (name, text, bytes) in rows {
        let path = folder.join(name);
        app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
        app.wait_until(name, cx, |app, cx| {
            app.active_tab(cx).as_deref() == Some(name) && app.editor_text(cx).is_some()
        });
        app.type_key("down", None, cx);
        app.type_key("x", Some("x"), cx);
        app.type_key("ctrl-s", None, cx);
        let expected = bytes(&text.replacen("two", "xtwo", 1));
        app.wait_until(name, cx, |_, _| std::fs::read(&path).unwrap() == expected);
    }
}

// Breaks (bug): a save replaces a link by a plain file, or drops the file's mode.
#[gpui_kit::test]
fn a_save_through_a_link_writes_the_target_and_keeps_its_mode(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let (real, link) = (folder.join("real.sh"), folder.join("lnk"));
    std::fs::write(&real, "old\n").unwrap();
    std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o755)).unwrap();
    symlink("real.sh", &link).unwrap();
    let app = opened(cx, &folder);
    app.keep_open(&link, "old\n", cx);
    app.type_key("x", Some("x"), cx);
    app.type_key("ctrl-s", None, cx);
    app.wait_until("the save", cx, |_, _| std::fs::read(&real).unwrap() == b"xold\n");
    assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(std::fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o755);
}
