//! A variable's value, what is typed or pasted and what a shell prints are written down nowhere.

use std::io::Read as _;
use std::process::{Command, Stdio};

use super::host_failures::{Broken, host_toast};
use super::*;
use crate::frame::process_init::window_only;
use crate::warnings::every_line;

const VARIABLE: &str = "SECRET";
const NO_SHELL: &str = "/nonexistent/fish";

/// A word nothing else on the machine writes.
fn random_word() -> String {
    let mut bytes = [0; 8];
    std::fs::File::open("/dev/urandom").unwrap().read_exact(&mut bytes).unwrap();
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What the screen and the system showed while the test ran; the log lines and the files are read at the search.
#[derive(Default)]
struct Seen {
    notices: Vec<String>,
    command_lines: Vec<String>,
}

impl Seen {
    fn screen(&mut self, app: &Fixture, cx: &mut TestAppContext) {
        for (title, detail, actions) in app.toasts(cx) {
            self.notices.extend([title, detail].into_iter().chain(actions));
        }
        self.notices.extend(app.not_started(cx).into_iter().flatten());
    }

    fn command_line(&mut self, pid: u32) {
        let started = Instant::now();
        loop {
            // Empty for a moment in a process whose program has only just been started.
            let line = process_command_line(pid);
            if !line.is_empty() {
                self.command_lines.push(line);
                return;
            }
            assert!(started.elapsed() < Duration::from_secs(5), "no command line of {pid}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn places_holding(&self, word: &str, log: &[String], roots: &[&Path]) -> Vec<&'static str> {
        let holds = |lines: &[String]| lines.iter().any(|line| line.contains(word));
        let places = [
            ("log", holds(log)),
            ("notice", holds(&self.notices)),
            ("file", roots.iter().any(|root| a_file_holds(root, word))),
            ("command line", holds(&self.command_lines)),
        ];
        places.into_iter().filter_map(|(place, found)| found.then_some(place)).collect()
    }
}

/// Links are not followed and sockets not read.
fn a_file_holds(folder: &Path, word: &str) -> bool {
    std::fs::read_dir(folder).unwrap().any(|entry| {
        let entry = entry.unwrap();
        let kind = entry.file_type().unwrap();
        if entry.file_name().to_string_lossy().contains(word) {
            return true;
        }
        if kind.is_dir() {
            return a_file_holds(&entry.path(), word);
        }
        kind.is_file() && std::fs::read(entry.path()).unwrap().windows(word.len()).any(|part| part == word.as_bytes())
    })
}

/// The command lines of the window's host and of the active tab's shell.
fn look_at_the_processes(broken: &Broken, app: &Fixture, folder: &Path, seen: &mut Seen, cx: &mut TestAppContext) {
    let file = folder.join("shell");
    let _ = std::fs::remove_file(&file);
    app.run("echo $$ > shell", cx);
    app.wait_until("the shell's pid", cx, |_, _| std::fs::read_to_string(&file).is_ok_and(|pid| pid.ends_with('\n')));
    seen.command_line(std::fs::read_to_string(file).unwrap().trim().parse().unwrap());
    let hosts = broken.user.hosts();
    let [host] = hosts[..] else { panic!("one host: {hosts:?}") };
    seen.command_line(host);
}

fn remove_window(app: Fixture, cx: &mut TestAppContext) {
    app.frame(cx);
    cx.run_until_parked();
    cx.update_window(app.window.into(), |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();
    drop(app);
    cx.update(|_| {});
}

// Breaks (bug): typed text or a variable written where another program reads it.
#[gpui_kit::test]
fn what_a_shell_is_given_and_prints_is_written_down_nowhere(cx: &mut TestAppContext) {
    let log = every_line();
    let [variable, typed, pasted, printed] = std::array::from_fn(|_| random_word());
    let broken = Broken::new();
    broken.init(cx);
    let mut env = broken.user.env();
    env.push((VARIABLE.into(), variable.clone()));
    // A shell that keeps a history would write the typed words itself.
    env.push(("HISTFILE".into(), "/dev/null".into()));
    cx.update(|cx| terminal_component::test_support::use_env(cx, &env));
    let (_guard, folder) = dir();
    std::fs::write(folder.join("printed"), format!("{printed}\n")).unwrap();
    let mut seen = Seen::default();

    let app = window_only(cx, Some(&folder));
    app.wait_for_shells(cx);
    app.run(&format!("printenv {VARIABLE} > got"), cx);
    let got = folder.join("got");
    app.wait_until("the variable", cx, |_, _| {
        std::fs::read_to_string(&got).is_ok_and(|got| got == format!("{variable}\n"))
    });
    app.run(&format!("true {typed}"), cx);
    app.wait_for_text(&typed, cx);
    cx.write_to_clipboard(ClipboardItem::new_string(format!("true {pasted}")));
    app.keys("ctrl-shift-v", cx);
    app.wait_for_text(&pasted, cx);
    app.keys("enter", cx);
    app.run("cat printed", cx);
    app.wait_for_line(&printed, cx);
    look_at_the_processes(&broken, &app, &folder, &mut seen, cx);

    app.change_shell(NO_SHELL, cx);
    app.click("new-terminal", cx);
    app.wait_for_shells(cx);
    assert!(app.not_started(cx).is_some(), "the start did not fail");
    seen.screen(&app, cx);
    app.change_shell("/bin/sh", cx);
    app.click("restart-terminal", cx);
    app.wait_for_shell_view(cx);
    look_at_the_processes(&broken, &app, &folder, &mut seen, cx);
    seen.screen(&app, cx);
    let second = app.tabs(cx)[1].clone();
    app.close_tab(&second, cx);
    app.wait_until("the close", cx, |app, cx| app.tabs(cx).len() == 1);
    seen.screen(&app, cx);

    remove_window(app, cx);
    broken.nothing_is_left(cx);
    broken.script_helper("exit 3");
    let app = window_only(cx, Some(&folder));
    app.wait_for_shells(cx);
    let failed = host_toast("Cannot start the terminal host: it ended at once (exit status: 3).");
    assert_eq!(app.toasts(cx), std::slice::from_ref(&failed));
    seen.screen(&app, cx);
    broken.real_helper();
    app.try_again(&failed.0, cx);
    app.wait_for_shell_view(cx);
    look_at_the_processes(&broken, &app, &folder, &mut seen, cx);
    seen.screen(&app, cx);

    let lines = log.lock().unwrap().clone();
    // The folder's kept layout; the rest of the folder holds what the test itself put there.
    let kept = folder.join(".side");
    let roots = [broken.user.root.as_path(), kept.as_path()];
    let words = [("variable", &variable), ("typed", &typed), ("pasted", &pasted), ("printed", &printed)];
    let written: Vec<_> = words
        .map(|(what, word)| (what, seen.places_holding(word, &lines, &roots)))
        .into_iter()
        .filter(|(_, places)| !places.is_empty())
        .collect();
    assert_eq!(written, []);

    // The search itself: a word put into each place is found there.
    let planted = random_word();
    log::trace!("{planted}");
    std::fs::write(kept.join("planted"), &planted).unwrap();
    app.change_shell(&format!("/nonexistent/{planted}"), cx);
    app.click("new-terminal", cx);
    app.wait_for_shells(cx);
    seen.screen(&app, cx);
    let mut other = Command::new("/bin/sh").args(["-c", "read line", &planted]).stdin(Stdio::piped()).spawn().unwrap();
    seen.command_line(other.id());
    drop(other.stdin.take());
    other.wait().unwrap();
    let lines = log.lock().unwrap().clone();
    let found = seen.places_holding(&planted, &lines, &roots);
    assert_eq!(found, ["log", "notice", "file", "command line"]);

    remove_window(app, cx);
    broken.nothing_is_left(cx);
}
