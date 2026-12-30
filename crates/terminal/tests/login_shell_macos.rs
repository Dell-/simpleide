//! A terminal of an app that Finder started, with the short environment of such a start. macOS: the release workflow runs
//! this there.
#![cfg(target_os = "macos")]

mod temp_home;

use std::time::{Duration, Instant};

use temp_home::temp_home_env;
use terminal::lookup::{AskedPath, BOUND, path_of_shell};
use terminal::{Palette, Rgb, Session, SessionConfig, Size};

/// Bug: programs that the user's `.zprofile` puts on the `PATH` (Homebrew's) are not found, and text is not UTF-8.
#[test]
fn a_shell_reads_the_login_files_and_knows_utf_8() {
    for name in ["LC_ALL", "LC_CTYPE", "LANG"] {
        // SAFETY: the only test of this process, and no other thread runs yet.
        unsafe { std::env::remove_var(name) };
    }
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(".zprofile"), "export PATH=/from/zprofile:$PATH\n").unwrap();
    let mut env: Vec<_> = temp_home_env(dir.path()).into_iter().collect();
    env.push(("ZDOTDIR".into(), dir.path().display().to_string()));
    // The question for the `PATH` starts its shell in the home, so the home has to exist.
    std::fs::create_dir(dir.path().join("home")).unwrap();
    let asked: Vec<_> = env.iter().map(|(name, value): &(String, String)| (name.into(), value.into())).collect();
    let grey = Rgb(0x80, 0x80, 0x80);
    let config = SessionConfig {
        shell: "/bin/zsh".into(),
        folder: dir.path().into(),
        size: Size { cols: 200, lines: 24, cell_width: 8, cell_height: 17 },
        palette: Palette { ansi: [grey; 16], foreground: grey, background: Rgb(0, 0, 0) },
        host: None,
        env,
        deadline: None,
    };
    let session = Session::start(config, |_| {}).expect("zsh starts");
    session.write(b"echo \"got:${PATH%%:*}:$(locale charmap)\"\n".to_vec());
    let started = Instant::now();
    loop {
        let text = session.frame().text.iter().map(|run| run.text.to_string()).collect::<Vec<_>>().join("\n");
        if text.contains("got:/from/zprofile:UTF-8") {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(20), "{text}");
        std::thread::sleep(Duration::from_millis(50));
    }
    // Here and not in a test of its own: the variables removed above allow this process no other test.
    let answer = path_of_shell("/bin/zsh", &asked, BOUND);
    let AskedPath::Answered(path) = answer else { panic!("{answer:?}") };
    assert!(std::env::split_paths(&path).any(|folder| folder == std::path::Path::new("/from/zprofile")), "{path:?}");
}
