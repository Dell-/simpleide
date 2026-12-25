//! While the window's host is being started its terminals wait, and their 2 s count from when it is there.

use super::host_failures::{Broken, HOST, KEPT, no_tab_has_a_shell, not_started_toast, settle, starting};
use super::starting::{advance, close_takes};
use super::*;

// Breaks: the tabs behind the first counted from their press.
#[gpui_kit::test]
fn a_helper_that_comes_up_after_5_s_gives_every_waiting_tab_its_shell(cx: &mut TestAppContext) {
    let broken = Broken::new();
    let (_guard, folder) = dir();
    let helper = format!("sleep 5; exec '{HOST}' \"$@\"");
    let (gate, app) = broken.kept_tabs(&folder, || broken.script_helper(&helper), cx);
    gate.release(usize::MAX);
    settle(&app, cx, |_| {});
    for tab in KEPT {
        app.select_tab(tab, cx);
        assert!(app.not_started(cx).is_none() && cx.update(|cx| app.shell(cx).is_some()), "{tab}");
    }
    assert_eq!(app.toasts(cx), []);
    assert_eq!(broken.pids().len(), 1);
    close_takes(&app, cx);
    drop(app);
    cx.update(|_| {});
    broken.nothing_is_left(cx);
}

// Breaks: no limit at all once a host was waited for; 2 s for each tab.
#[gpui_kit::test]
fn a_silent_host_that_came_late_is_given_its_2_s(cx: &mut TestAppContext) {
    let broken = Broken::new();
    let (_guard, folder) = dir();
    let (gate, app) = broken.kept_tabs(&folder, || broken.stand_in_after("sleep 3; ", "ignore"), cx);
    gate.release(usize::MAX);
    let took = settle(&app, cx, |_| {});
    assert!(took > Duration::from_millis(4800) && took < Duration::from_secs(7), "{took:?}");
    no_tab_has_a_shell(&app, &KEPT, cx);
    assert_eq!(app.toasts(cx), [not_started_toast()]);
    assert_eq!(broken.pids().len(), 1);
    broken.nothing_is_left(cx);
}

// Breaks: a tab or a window that cannot be closed over a start without an end; a start nobody told that it is over.
#[gpui_kit::test]
fn closing_a_tab_or_the_window_ends_the_wait_for_a_helper_that_never_listens(cx: &mut TestAppContext) {
    let broken = Broken::new();
    let (_guard, folder) = dir();
    let (gate, app) = broken.kept_tabs(&folder, || broken.script_helper("exec sleep 60"), cx);
    gate.release(usize::MAX);
    let mut next = KEPT.iter().cycle();
    let (started, mut last, mut slowest) = (Instant::now(), Instant::now(), Duration::ZERO);
    while started.elapsed() < Duration::from_secs(3) {
        let clicked = Instant::now();
        app.select_tab(next.next().unwrap(), cx);
        slowest = slowest.max(clicked.elapsed());
        std::thread::sleep(Duration::from_millis(5));
        let now = Instant::now();
        advance(cx, (now - last).as_millis() as u64);
        last = now;
    }
    assert!(slowest < Duration::from_secs(1), "a click {slowest:?}");
    assert_eq!((starting(&app, cx), app.toasts(cx)), (3, vec![]));
    assert_eq!(broken.pids().len(), 1);

    let closed = Instant::now();
    app.close_tab("sh 2", cx);
    assert!(closed.elapsed() < Duration::from_secs(1), "{:?}", closed.elapsed());
    assert_eq!((starting(&app, cx), app.tab_lines(cx)), (2, None));

    let took = close_takes(&app, cx);
    assert!(took < Duration::from_secs(1), "{took:?}");
    drop(app);
    broken.nothing_is_left(cx);
}
