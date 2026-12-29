//! The look-up of a launch's program: its legal names and the shell start it shares with a session. The shell starts in
//! a temporary home (HOME and the four XDG homes together).
#![cfg(unix)]

mod temp_home;

use std::time::{Duration, Instant};

use temp_home::temp_home_env;
use terminal::lookup::{ProgramName, shell_start};
use terminal::{Palette, Rgb, Session, SessionConfig, Size};

const LIMIT: Duration = Duration::from_secs(10);

// Breaks: a name with a shell metacharacter, a space, a leading dash or nothing is accepted, so a command could be
// injected into a shell's line. A bug. Legal names (and only they) parse.
#[test]
fn lookup_illegal_names_cannot_be_parsed() {
    for bad in ["../x", "a b", "-x", "", "$(x)", "a;b", "a/b", "a`b`", "a\nb", "\u{e9}x"] {
        assert!(ProgramName::parse(bad).is_none(), "{bad:?} must be refused");
    }
    for good in ["side-stand-in", "claude", "a.b_c+d", "x-", "7z"] {
        assert!(ProgramName::parse(good).is_some(), "{good:?} must be accepted");
    }
}

fn palette() -> Palette {
    let grey = Rgb(0x80, 0x80, 0x80);
    Palette { ansi: [grey; 16], foreground: grey, background: Rgb(0, 0, 0) }
}

// Breaks: the shared start function changes every terminal's start (a variable lost or reordered: TERM,
// COLORTERM, CLAUDE_CODE_FORCE_SYNC_OUTPUT, then the config's variables last), or the look-up's `ShellStart` holds other
// variables than a terminal's. A bug. A started `Session` (HOME and XDG homes temporary) shows these values; the
// `ShellStart` for the same inputs holds exactly those variables in that order, with the same shell.
#[test]
fn lookup_a_session_and_the_look_up_start_the_same_shell_with_the_same_variables() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().canonicalize().unwrap();
    let mut extra = temp_home_env(&folder.join("temp"));
    extra.push(("SIDE_EXTRA".into(), "yes".into()));

    let config = SessionConfig {
        shell: "/bin/sh".into(),
        folder: folder.clone(),
        size: Size { cols: 120, lines: 24, cell_width: 8, cell_height: 17 },
        palette: palette(),
        host: None,
        env: extra.clone(),
        deadline: None,
    };
    let session = Session::start(config, |_| {}).expect("sh starts");
    session.write(b"echo \"V:$TERM:$COLORTERM:$CLAUDE_CODE_FORCE_SYNC_OUTPUT:$SIDE_EXTRA\"; echo \"W:$(pwd)\"\n".to_vec());
    let began = Instant::now();
    let wanted = ["V:xterm-256color:truecolor:1:yes".to_string(), format!("W:{}", folder.display())];
    loop {
        let text: String = session.frame().text.iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join("\n");
        if wanted.iter().all(|w| text.contains(w.as_str())) {
            break;
        }
        assert!(began.elapsed() < LIMIT, "a session shows these values; the screen:\n{text}");
        std::thread::sleep(Duration::from_millis(10));
    }

    let start = shell_start("/bin/sh", &extra);
    let mut expected: Vec<(String, String)> = vec![
        ("TERM".into(), "xterm-256color".into()),
        ("COLORTERM".into(), "truecolor".into()),
        ("CLAUDE_CODE_FORCE_SYNC_OUTPUT".into(), "1".into()),
    ];
    expected.extend(extra);
    assert_eq!(start.shell, "/bin/sh");
    assert_eq!(start.env, expected);
}
