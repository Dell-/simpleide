//! Keys and pasted text reach a program in the pseudoconsole and come back, on a real Windows.
//! A failure names only what the test waited for: a screen may show a line of the PC user's history.
#![cfg(all(windows, feature = "test-support"))]

mod windows_common;

use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};

use terminal::{Key, Modifiers, Session};
use windows_common::{
    ARROWS_BEFORE_AND_AFTER_MODE_1, cmd, enter, powershell, start, start_powershell, wait_until,
};

const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
const SHIFT: Modifiers = Modifiers { shift: true, ..NONE };
const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };
const ALT: Modifiers = Modifiers { alt: true, ..NONE };

fn prompt_in(folder: &std::path::Path) -> Session {
    let (session, _events) = start_powershell(powershell::windows_powershell().to_str().unwrap(), folder);
    wait_until("the prompt", || rows(&session).iter().any(|row| row.starts_with("PS ")));
    session
}

fn rows(session: &Session) -> Vec<String> {
    session.reader().last_lines(500).lines().map(|row| row.trim_end().to_string()).collect()
}

fn count(session: &Session, row: &str) -> usize {
    rows(session).iter().filter(|shown| *shown == row).count()
}

fn wait_for_row(session: &Session, row: &str) {
    wait_until(row, || count(session, row) > 0);
}

fn press(session: &Session, key: Key, mods: Modifiers) {
    assert!(session.send_key(&key, mods), "{key:?} sends nothing");
}

fn text(session: &Session, text: &str) {
    press(session, Key::Text(text.into()), NONE);
}

#[test]
fn each_key_reaches_a_program_as_that_key() {
    let dir = tempfile::tempdir().unwrap();
    let session = prompt_in(dir.path());
    enter(
        &session,
        "'ready'; while (($k = [Console]::ReadKey($true)).KeyChar -ne 'q') \
         { \"key $([int]$k.Modifiers) $($k.Key)\" }; 'end'",
    );
    wait_for_row(&session, "ready");

    // The numbers are .NET's ConsoleModifiers: 1 Alt, 2 Shift, 4 Control.
    let mut keys = vec![
        (Key::Up, NONE, "0 UpArrow"),
        (Key::Down, NONE, "0 DownArrow"),
        (Key::Left, NONE, "0 LeftArrow"),
        (Key::Right, NONE, "0 RightArrow"),
        (Key::Home, NONE, "0 Home"),
        (Key::End, NONE, "0 End"),
        (Key::PageUp, NONE, "0 PageUp"),
        (Key::PageDown, NONE, "0 PageDown"),
        (Key::Insert, NONE, "0 Insert"),
        (Key::Delete, NONE, "0 Delete"),
        (Key::Backspace, NONE, "0 Backspace"),
        (Key::Tab, NONE, "0 Tab"),
        (Key::Tab, SHIFT, "2 Tab"),
        (Key::Escape, NONE, "0 Escape"),
        (Key::Enter, NONE, "0 Enter"),
        (Key::Text("f".into()), ALT, "1 F"),
        (Key::Backspace, ALT, "1 Backspace"),
        (Key::Left, CTRL, "4 LeftArrow"),
        (Key::Up, SHIFT, "2 UpArrow"),
        // Not an arrow: PowerShell's ReadKey was seen to report nothing for an arrow with Alt.
        (Key::F(2), ALT, "1 F2"),
        (Key::F(5), SHIFT, "2 F5"),
        (Key::F(1), CTRL, "4 F1"),
    ];
    let names = ["F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12"];
    let plain: Vec<String> = names.iter().map(|name| format!("0 {name}")).collect();
    keys.extend((1..).zip(&plain).map(|(n, seen)| (Key::F(n), NONE, seen.as_str())));

    let reports = || rows(&session).into_iter().filter(|row| row.starts_with("key ")).collect::<Vec<_>>();
    for (sent, (key, mods, seen)) in keys.iter().enumerate() {
        press(&session, key.clone(), *mods);
        wait_until(seen, || reports().len() > sent);
    }
    text(&session, "q");
    wait_for_row(&session, "end");

    let expected: Vec<String> = keys.iter().map(|(_, _, seen)| format!("key {seen}")).collect();
    assert_eq!(reports(), expected);
}

#[test]
fn the_keys_that_edit_a_line_edit_it_in_psreadline() {
    let dir = tempfile::tempdir().unwrap();
    let session = prompt_in(dir.path());

    text(&session, "\"ac\"");
    press(&session, Key::Left, NONE);
    press(&session, Key::Left, NONE);
    text(&session, "b");
    press(&session, Key::Right, NONE);
    press(&session, Key::Right, NONE);
    text(&session, "+\"d\"");
    press(&session, Key::Enter, NONE);
    wait_for_row(&session, "abcd");

    text(&session, "fg");
    press(&session, Key::Home, NONE);
    text(&session, "\"e");
    press(&session, Key::End, NONE);
    text(&session, "h\"");
    press(&session, Key::Enter, NONE);
    wait_for_row(&session, "efgh");

    text(&session, "\"iXj\"");
    press(&session, Key::Left, NONE);
    press(&session, Key::Left, NONE);
    press(&session, Key::Backspace, NONE);
    press(&session, Key::Enter, NONE);
    wait_for_row(&session, "ij");

    text(&session, "\"kXl\"");
    for _ in 0..3 {
        press(&session, Key::Left, NONE);
    }
    press(&session, Key::Delete, NONE);
    press(&session, Key::Enter, NONE);
    wait_for_row(&session, "kl");

    // Alt+. puts the last argument of the line before.
    press(&session, Key::Text(".".into()), ALT);
    press(&session, Key::Enter, NONE);
    wait_until("the last argument again", || count(&session, "kl") == 2);
}

fn typed_line(session: &Session) -> String {
    let prompt = rows(session).into_iter().rfind(|row| row.starts_with("PS ")).unwrap_or_default();
    prompt.split_once('>').map_or(String::new(), |(_, line)| line.trim().to_string())
}

#[test]
fn up_gives_a_line_the_test_typed_and_never_an_older_one() {
    let dir = tempfile::tempdir().unwrap();
    let session = prompt_in(dir.path());
    enter(&session, "\"first\"");
    wait_for_row(&session, "first");
    enter(&session, "\"second\"");
    wait_for_row(&session, "second");

    press(&session, Key::Up, NONE);
    wait_until("the second line", || typed_line(&session) == "\"second\"");
    press(&session, Key::Up, NONE);
    wait_until("the first line", || typed_line(&session) == "\"first\"");
    for _ in 0..6 {
        press(&session, Key::Up, NONE);
    }

    // PSReadLine's oldest line is the script the test started it with, which names the job's folder.
    let folder = dir.path().file_name().unwrap().to_str().unwrap();
    wait_until("nothing older than the test's start script", || {
        let line = typed_line(&session);
        line.starts_with("Set-PSReadLineOption") && line.contains(folder)
    });
}

#[test]
fn cyrillic_arrives_as_it_was_typed_and_comes_back() {
    let dir = tempfile::tempdir().unwrap();
    let session = prompt_in(dir.path());
    let word = "\u{43f}\u{440}\u{438}\u{432}\u{456}\u{442}";

    text(&session, &format!("$w = \"{word}\"; [int[]][char[]]$w -join ','; $w"));
    press(&session, Key::Enter, NONE);

    wait_for_row(&session, "1087,1088,1080,1074,1110,1090");
    wait_until("the word itself", || count(&session, word) == 1);
}

#[test]
fn pasted_lines_run_one_by_one_in_psreadline() {
    let dir = tempfile::tempdir().unwrap();
    let session = prompt_in(dir.path());

    session.paste("\"pa\" + \"ste\"\r\n\"tw\" + \"ice\"\n");

    wait_for_row(&session, "paste");
    wait_for_row(&session, "twice");
}

#[test]
fn a_paste_reaches_a_program_that_asked_for_brackets_inside_them() {
    let dir = tempfile::tempdir().unwrap();
    let session = prompt_in(dir.path());
    // 0x200 is ENABLE_VIRTUAL_TERMINAL_INPUT: without it the console drops the brackets before the program reads.
    enter(
        &session,
        "Add-Type -Name Console -Namespace Test -MemberDefinition '\
         [DllImport(\"kernel32.dll\")] public static extern IntPtr GetStdHandle(int which); \
         [DllImport(\"kernel32.dll\")] public static extern bool SetConsoleMode(IntPtr handle, int mode);'; \
         [void][Test.Console]::SetConsoleMode([Test.Console]::GetStdHandle(-10), 0x200); \
         [Console]::Write([char]27 + '[?2004h'); 'ready'; $s = 'got'; \
         while (($c = [Console]::ReadKey($true).KeyChar) -ne 'q') { $s += \" $([int]$c)\" }; $s",
    );
    wait_for_row(&session, "ready");

    session.paste("ab");
    text(&session, "q");

    wait_until("the pasted bytes", || rows(&session).iter().any(|row| row.starts_with("got ")));
    let got = rows(&session).into_iter().find(|row| row.starts_with("got ")).unwrap();
    assert_eq!(got, "got 27 91 50 48 48 126 97 98 27 91 50 48 49 126");
}

// Bug: the window never learns a program's mode 1, so a program with VT input gets the arrows in the normal form.
#[test]
fn the_arrows_reach_a_program_that_set_mode_1_in_the_application_form() {
    let dir = tempfile::tempdir().unwrap();
    let session = prompt_in(dir.path());
    enter(&session, ARROWS_BEFORE_AND_AFTER_MODE_1);

    for word in ["ready-normal", "ready-application"] {
        wait_for_row(&session, word);
        for key in [Key::Up, Key::Down, Key::Right, Key::Left] {
            press(&session, key, NONE);
        }
        text(&session, "q");
    }

    wait_for_row(&session, "application 27 79 65 27 79 66 27 79 67 27 79 68");
    assert_eq!(count(&session, "normal 27 91 65 27 91 66 27 91 67 27 91 68"), 1);
}

#[test]
fn ctrl_c_interrupts_a_running_program() {
    let dir = tempfile::tempdir().unwrap();
    let session = prompt_in(dir.path());
    enter(&session, "ping -t 127.0.0.1");
    wait_until("a reply of ping", || rows(&session).iter().any(|row| row.contains("TTL=")));

    press(&session, Key::Char('c'), CTRL);
    // Ctrl+C also drops what is typed before the prompt is back.
    wait_until("the prompt again", || rows(&session).iter().filter(|row| row.starts_with("PS ")).count() == 2);
    enter(&session, "\"aft\" + \"er\"");

    wait_for_row(&session, "after");
}

/// Set for the helpers' process; without it a helper is a test that does nothing.
const CASE: &str = "TERMINAL_CTRL_C_CASE";
/// The flag a restarted window and a window opened from another one are started with.
const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;

#[test]
fn helper_interrupts_ping_in_cmd() {
    if std::env::var_os(CASE).is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (session, _events) = start(&cmd(), &["/d"], dir.path());
    let folder = format!("{}>", dir.path().file_name().unwrap().to_str().unwrap());
    let prompts = || rows(&session).iter().filter(|row| row.contains(&folder)).count();
    wait_until("the prompt", || prompts() == 1);
    enter(&session, "ping -t 127.0.0.1");
    wait_until("a reply of ping", || rows(&session).iter().any(|row| row.contains("TTL=")));

    press(&session, Key::Char('c'), CTRL);
    wait_until("the prompt again", || prompts() == 2);
}

#[test]
fn helper_interrupts_ping_in_powershell() {
    if std::env::var_os(CASE).is_some() {
        ctrl_c_interrupts_a_running_program();
    }
}

fn run_in_a_process(helper: &str, flags: u32) {
    let ran = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", helper])
        .env(CASE, "1")
        .creation_flags(flags)
        .stdin(Stdio::null())
        .output()
        .unwrap();

    let said = String::from_utf8_lossy(&ran.stdout);
    assert!(ran.status.success() && said.contains("1 passed"), "{helper}: {said}");
}

#[test]
fn a_process_in_a_console_group_as_usual_interrupts_a_program() {
    run_in_a_process("helper_interrupts_ping_in_cmd", 0);
    run_in_a_process("helper_interrupts_ping_in_powershell", 0);
}

#[test]
fn a_process_in_a_group_of_its_own_interrupts_a_program_of_cmd() {
    run_in_a_process("helper_interrupts_ping_in_cmd", CREATE_NEW_PROCESS_GROUP);
}

#[test]
fn a_process_in_a_group_of_its_own_interrupts_a_program_of_powershell() {
    run_in_a_process("helper_interrupts_ping_in_powershell", CREATE_NEW_PROCESS_GROUP);
}
