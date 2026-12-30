//! The old window after a new one took its terminals late: it closes by itself when it was told that the new one
//! knows them.

use ::terminal::HostLink;
use contract::{Done, Handing, RestartFacts};

use super::pressed::{FIRST_TAKE, through, waiting};
use super::slow::Relay;
use super::words::{after_the_first_second, click};
use super::*;

/// The task's answer; the test's clock goes on by `step` milliseconds at each look.
fn finished<T: 'static>(app: &Fixture, task: Task<T>, step: u64, cx: &mut TestAppContext) -> T {
    let answer = Rc::new(RefCell::new(None));
    let put = answer.clone();
    cx.update(|cx| cx.spawn(async move |_| *put.borrow_mut() = Some(task.await)).detach());
    app.wait_until("the answer", cx, |_, cx| {
        advance(cx, step);
        answer.borrow().is_some()
    });
    answer.take().unwrap()
}

/// The old window hands over to a new one that deletes the record, as after its parts have the state, and takes
/// nothing in time.
pub(super) fn stay_knowing(old: &Fixture, cx: &mut TestAppContext) {
    let restart = old.window_restart(cx);
    let task = cx.update(|cx| restart.begin(&RestartFacts { keeps: keeps(), ..Default::default() }, cx));
    let handing: Handing = finished(old, task, 50, cx).expect("a hand-over starts");
    let state = old.ports(cx).launch.var("XDG_STATE_HOME").expect("a state folder");
    let record = Path::new(&state).join("simple-ide/windows").join(handing.record().expect("a record"));
    std::fs::remove_file(record).unwrap();
    let done = cx.update(|cx| handing.done(cx));
    // Long steps: on a busy PC a hundred short ones to the end of the wait take longer than a test may wait.
    assert_eq!(finished(old, done, 500, cx), Done::Stayed { knows: true });
}

/// Another window's link takes the host.
pub(super) fn take_host(user: &User, line: &StateLine) -> std::sync::Arc<HostLink> {
    let run = user.root.join("run");
    let runtime = crate::frame::test_facts(&[("XDG_RUNTIME_DIR", run.as_os_str())]).runtime().unwrap();
    let until = Instant::now() + Duration::from_secs(10);
    HostLink::adopt(&runtime, &line.socket, line.host_pid, until, &|| true).expect("another window").0
}

// Breaks (bug): an old window left open for ever beside the one that has its terminals.
#[gpui_kit::test]
fn shells_taken_after_a_window_stayed_knowing_close_it(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    stay_knowing(&old.app, cx);
    let _link = take_host(&user, &line);
    old.app.wait_closed(cx);
}

// Breaks (bug): the same with a real new window, whose Try Again is all the user does.
#[gpui_kit::test]
fn the_pressed_take_of_the_new_window_closes_the_old_one(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    stay_knowing(&old.app, cx);
    let relay = Relay::new(&user, &line);
    let mut given = through(&relay);
    given.until = Instant::now() + FIRST_TAKE;
    let (new, _added) = waiting(&old, given, cx, |_, _| {});
    assert!(old.app.alive(cx));

    new.select_tab("sh 1", cx);
    after_the_first_second(&new, cx);
    click(&new, "terminal-try-again", cx);
    old.app.wait_closed(cx);
    assert_eq!(relay.takes(), 1);
}

// Breaks (bug): a window that goes because another program took a host it started after the restart.
#[gpui_kit::test]
fn a_host_started_after_the_hand_over_can_be_taken_and_the_window_stays(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    stay_knowing(&old.app, cx);
    old.app.close_tab("sh 1", cx);
    old.app.close_tab("sh 2", cx);
    old.app.wait_until("the handed host to go with its link", cx, |_, cx| {
        advance(cx, 100);
        user.hosts().is_empty()
    });
    old.app.click("new-terminal-empty", cx);
    old.app.wait_for_shells(cx);
    // Not `line_of`: asking the window for its state names the new host as the handed one.
    let [host] = user.hosts()[..] else { panic!("one host: {:?}", user.hosts()) };
    assert_ne!(host, line.host_pid);
    let tab = old.app.tabs(cx)[0].clone();

    let entries = std::fs::read_dir(user.root.join("run/simple-ide")).unwrap();
    let prefix = format!("terminal-host-{host}-");
    let mut names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    let socket = names.find(|name| name.starts_with(&prefix)).expect("the host's socket");
    let _link = take_host(&user, &StateLine { host_pid: host, socket, ..line });
    old.app.wait_until("the tab to say so", cx, |app, cx| {
        advance(cx, 10);
        app.not_started(cx) == Some(super::super::host_gone::taken(&tab))
    });
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(10));
        advance(cx, 50);
    }
    assert!(old.app.alive(cx));
}
