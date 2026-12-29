//! A shell in the window's terminal host sees what a shell of the app's own would, and the window knows it as before.
//! What runs in such a shell is in `busy_answer`, the question of Restart Terminal in `restart_confirm`, a click on a
//! file's name in `file_links`, and Add to Chat in `claude_ide`.

use contract::WINDOW_VARIABLE;

use super::hosted::{User, written};
use super::*;
use crate::frame::process_init::window_only;

/// The variables of the process `pid`, as `NAME=value`.
fn environ_of(pid: &str) -> Vec<String> {
    let environ = std::fs::read(format!("/proc/{pid}/environ")).unwrap();
    environ.split(|byte| *byte == 0).map(|entry| String::from_utf8_lossy(entry).into_owned()).collect()
}

fn use_more_env(user: &User, more: &[(&str, &str)], cx: &mut TestAppContext) {
    let mut env = user.env();
    env.extend(more.iter().map(|(name, value)| (name.to_string(), value.to_string())));
    cx.update(|cx| terminal_component::test_support::use_env(cx, &env));
}

// Breaks (bug): every terminal listed as busy at each close of the window.
#[gpui_kit::test]
fn a_window_with_idle_hosted_shells_closes_with_no_question(cx: &mut TestAppContext) {
    let user = User::new();
    user.launch(Arc::new(crate::frame::test_facts(&[])), &Choices::all_on(), cx);
    let (_guard, folder) = dir();
    let app = window_only(cx, Some(&folder));
    written(&app, &folder, "echo $PPID", "a", cx);
    app.click("new-terminal", cx);
    written(&app, &folder, "echo $PPID", "b", cx);
    app.system_close(cx);
    app.wait_closed(cx);
}

// Breaks (bug): shells with an empty environment, or in another folder; what was set for one shell kept by the host for
// the next ones.
#[gpui_kit::test]
fn a_hosted_shell_has_the_apps_variables_its_own_ones_and_the_open_folder(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    use_more_env(&user, &[("CHOSEN", "of-all")], cx);
    let (_guard, folder) = dir();
    let app = window_only(cx, Some(&folder));
    // Cargo sets it for the test process, which stands for the app here.
    let of_app = format!("CARGO_PKG_NAME={}", std::env::var("CARGO_PKG_NAME").unwrap());
    let sees = |name: &str, cx: &mut TestAppContext| {
        assert_eq!(written(&app, &folder, "pwd", &format!("pwd{name}"), cx).trim(), folder.to_str().unwrap());
        let env = written(&app, &folder, "env", name, cx);
        let has = |entry: &str| env.lines().any(|line| line == entry);
        assert!(has(&of_app), "{of_app}: {env}");
        assert!(has("CHOSEN=of-all"), "{env}");
        has("ONE=of-one")
    };
    assert!(!sees("first", cx));
    use_more_env(&user, &[("CHOSEN", "of-all"), ("ONE", "of-one")], cx);
    app.click("new-terminal", cx);
    assert!(sees("second", cx), "the session's own variable");
    use_more_env(&user, &[("CHOSEN", "of-all")], cx);
    app.click("new-terminal", cx);
    assert!(!sees("third", cx), "another session's variable");
    assert_eq!(user.hosts().len(), 1);
}

// Breaks (bug): a descriptor of the host leaked into every program; the socket's name given to whatever runs there.
#[gpui_kit::test]
fn a_hosted_shell_has_no_descriptor_and_no_name_of_the_hosts(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (_guard, folder) = dir();
    let app = window_only(cx, Some(&folder));
    // The fourth is the one `ls` reads the folder with.
    let open = written(&app, &folder, "ls /proc/self/fd", "fds", cx);
    assert_eq!(open.lines().collect::<Vec<_>>(), ["0", "1", "2", "3"]);

    let sockets = std::fs::read_dir(user.root.join("run").join("simple-ide")).unwrap();
    let names = sockets.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    let sockets: Vec<String> = names.filter(|name| name.starts_with("terminal-host-")).collect();
    assert_eq!(sockets.len(), 1, "{sockets:?}");
    let env = written(&app, &folder, "env", "env", cx);
    assert!(!env.contains(&sockets[0]), "{env}");
}

// Breaks (bug): an agent sent to the wrong window: the shell told the host's process, or the window's variable taken
// from the terminal that this window was started from.
#[gpui_kit::test]
fn a_hosted_shell_is_told_the_apps_window_also_when_the_host_has_another(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    // As a window started in another window's terminal: its host inherits that window's variable.
    use_more_env(&user, &[(WINDOW_VARIABLE, "1")], cx);
    let (_guard, folder) = dir();
    let app = window_only(cx, Some(&folder));
    let host = written(&app, &folder, "echo $PPID", "host", cx).trim().to_string();
    assert!(environ_of(&host).contains(&format!("{WINDOW_VARIABLE}=1")), "the host has no other window");
    use_more_env(&user, &[], cx);
    app.click("new-terminal", cx);
    let told = written(&app, &folder, &format!("echo ${WINDOW_VARIABLE}"), "window", cx);
    assert_eq!(told.trim(), std::process::id().to_string());
}

// Breaks (bug): the terminals' tools naming no process for a terminal, or another one.
#[gpui_kit::test]
fn the_entry_of_a_hosted_terminal_has_the_shells_pid(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (_guard, folder) = dir();
    let app = window_only(cx, Some(&folder));
    let pid: u32 = written(&app, &folder, "echo $$", "pid", cx).trim().parse().unwrap();
    let ports = app.ports(cx);
    let listed = cx.update(|cx| ports.terminals.list(cx)).unwrap();
    assert_eq!(listed.iter().map(|one| one.shell_pid).collect::<Vec<_>>(), [Some(pid)]);
}
