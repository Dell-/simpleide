//! The port of a window's link goes over a restart to the window that replaces it.

use std::fs::File;
use std::net::{Ipv4Addr, TcpListener};
use std::os::fd::AsFd as _;
use std::process::{Command, Stdio};

use contract::RestartInput;
use ide_link::{Link, Reserved};

use super::*;

/// Set in the process that stands for the program a restart starts.
const NEW_PROGRAM: &str = "APP_TEST_READS_THE_HANDED_PORT";

/// The link of the window before, with the lock file it wrote.
struct Before {
    link: Link,
    port: u16,
    token: String,
}

fn before(home: &Path, folder: &Path) -> Before {
    let link = Link::start(Reserved::new().unwrap(), &home.join(".claude"), folder, |_| {}).unwrap();
    let lock = locks(home).pop().unwrap_or_else(|| home.join("none"));
    let port = lock.file_stem().unwrap().to_str().unwrap().parse().unwrap_or(0);
    let token = token_of(&lock);
    Before { link, port, token }
}

fn token_of(lock: &Path) -> String {
    let content = std::fs::read(lock).ok().and_then(|content| serde_json::from_slice::<Value>(&content).ok());
    content.and_then(|content| content["authToken"].as_str().map(str::to_string)).unwrap_or_default()
}

/// A window without a folder, launched by a restart with what `link` hands over.
fn replacing(link: &Link, home: &Path, cx: &mut TestAppContext) -> Fixture {
    let input = link.hand().unwrap().expect("something to give");
    let app = window_at(WITH_TERMINALS, home, None, None, cx);
    cx.update(|cx| app.app.read(cx).parts().get::<RestartInput>().came(File::from(input)));
    app
}

fn open(app: &Fixture, folder: &Path, cx: &mut TestAppContext) {
    app.click("open-folder-primary", cx);
    app.choose(folder, cx);
    app.wait_for_shells(cx);
}

fn taken(port: u16) -> bool {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_err()
}

/// The port that a program started now by a restart of the window would read; none when it gets no standard input.
fn given_on(app: &Fixture, cx: &mut TestAppContext) -> Option<u16> {
    let input: Stdio = cx.update(|cx| app.app.read(cx).parts().get::<RestartInput>().make()).unwrap()?;
    let new_program = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "components::claude_ide::restart::the_new_program_reads_the_port", "--nocapture"])
        .env(NEW_PROGRAM, "1")
        .stdin(input)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&new_program.stdout).into_owned();
    let port = said.split("handed port ").nth(1).and_then(|rest| rest.split_whitespace().next());
    Some(port.and_then(|port| port.parse().ok()).unwrap_or_else(|| panic!("nothing read: {said}")))
}

#[test]
fn the_new_program_reads_the_port() {
    if std::env::var_os(NEW_PROGRAM).is_some() {
        let input = std::io::stdin().as_fd().try_clone_to_owned().unwrap();
        let (_held, reserved) = Reserved::handed(input);
        println!("handed port {}", reserved.expect("what was handed reads").port());
    }
}

// Breaks (bug): after a restart the old port is free, so a stranger's listener gets the chats of the kept shells.
#[gpui_kit::test]
fn the_window_after_a_restart_has_the_old_port_and_gives_it_on(cx: &mut TestAppContext) {
    let (_home, home) = dir();
    std::fs::create_dir(home.join(".claude")).unwrap();
    let (_guard, folder) = dir();
    let old = before(&home, &folder);
    let app = replacing(&old.link, &home, cx);
    open(&app, &folder, cx);
    let shell = environment(&app, &folder, "started", cx);
    assert_eq!(told_port(&shell), old.port.to_string());

    drop(old.link);
    let lock = home.join(".claude/ide").join(format!("{}.lock", old.port));
    app.wait_until("the new link's lock file", cx, |_, _| token_of(&lock) == old.token);
    assert_eq!(given_on(&app, cx), Some(old.port));
}

// Breaks (bug): a window whose link did not start lets the port go at its own restart.
#[gpui_kit::test]
fn a_window_whose_link_did_not_start_still_gives_the_port_on(cx: &mut TestAppContext) {
    let (_home, home) = dir();
    std::fs::create_dir(home.join(".claude")).unwrap();
    let (_guard, folder) = dir();
    let old = before(&home, &folder);
    let input = old.link.hand().unwrap().expect("something to give");
    drop(old.link);
    // No folder of Claude Code: no link starts.
    std::fs::remove_dir_all(home.join(".claude")).unwrap();
    let app = window_at(WITH_TERMINALS, &home, None, None, cx);
    cx.update(|cx| app.app.read(cx).parts().get::<RestartInput>().came(File::from(input)));
    open(&app, &folder, cx);
    std::thread::sleep(Duration::from_millis(100));
    cx.run_until_parked();

    assert_eq!(given_on(&app, cx), Some(old.port));
    assert!(taken(old.port));
}

// Breaks (bug): the shells of another folder are told the port the old window still serves, and their `claude` is
// linked with that window.
#[gpui_kit::test]
fn another_folder_than_the_recorded_one_gets_a_port_of_its_own(cx: &mut TestAppContext) {
    let (_home, home) = dir();
    std::fs::create_dir(home.join(".claude")).unwrap();
    let ((_first, recorded), (_second, other)) = (dir(), dir());
    let old = before(&home, &recorded);
    let app = replacing(&old.link, &home, cx);
    open(&app, &other, cx);
    let shell = environment(&app, &other, "started", cx);
    assert_ne!(told_port(&shell), old.port.to_string());

    drop(old.link);
    assert!(taken(old.port), "the port of the recorded folder is let go");
}

// Breaks (bug): a part switched off in the file that writes its lock file, or tells the shells a port.
#[gpui_kit::test]
fn with_claude_code_off_in_the_file_there_is_no_port(cx: &mut TestAppContext) {
    let (_home, home) = dir();
    std::fs::create_dir(home.join(".claude")).unwrap();
    let ((_own, app_home), (_guard, folder)) = (dir(), dir());
    let app = window_from_file(&home, &app_home, "claude-ide = off\n", cx);
    open(&app, &folder, cx);
    let shell = environment(&app, &folder, "started", cx);
    assert!(!shell.iter().any(|line| line.starts_with("CLAUDE_CODE_SSE_PORT=")), "{shell:?}");
    assert_eq!(locks(&home), Vec::<PathBuf>::new());
}

// Breaks (bug): the handed port let go by a window whose Claude Code is off, so a stranger listens where the kept
// chats connect.
#[gpui_kit::test]
fn with_claude_code_off_in_the_file_the_handed_port_is_held_and_given_on(cx: &mut TestAppContext) {
    let (_home, home) = dir();
    std::fs::create_dir(home.join(".claude")).unwrap();
    let ((_own, app_home), (_guard, folder)) = (dir(), dir());
    let old = before(&home, &folder);
    let input = old.link.hand().unwrap().expect("something to give");
    let app = window_from_file(&home, &app_home, "claude-ide = off\n", cx);
    cx.update(|cx| app.app.read(cx).parts().get::<RestartInput>().came(File::from(input)));
    open(&app, &folder, cx);

    drop(old.link);
    assert!(taken(old.port), "the port is let go");
    // Last: the program that is given what came reads it away.
    assert_eq!(given_on(&app, cx), Some(old.port));
}
