//! A restart in a window whose disk is at fault: the folder gone, or a disk that hangs.

#[cfg(unix)]
use super::hand_over::{answer, pass, watch};
use super::hand_over::{handed, overs, part_saves};
use super::restart_port::report_gone;
use super::*;

// Breaks (bug): a folder that goes after the popover's last look ends the shells: the window closes with no record.
#[gpui_kit::test]
fn a_folder_that_is_gone_fails_begin_when_a_part_saved(cx: &mut TestAppContext) {
    let window = handed(cx);
    part_saves("one", Vec::new());
    report_gone(&window.app, cx);

    let reason = window.begin(cx).err().expect("begin fails");

    assert_eq!(reason, "the project folder is gone");
    assert_eq!(overs(), ["ended"]);
    assert!(window.app.alive(cx));
}

// Breaks (bug): a layout write on a disk that hangs keeps the restart, and every close behind it, for good.
#[cfg(unix)]
#[gpui_kit::test]
fn a_layout_write_that_never_ends_holds_begin_only_for_a_bound(cx: &mut TestAppContext) {
    let window = handed(cx);
    part_saves("one", Vec::new());
    cx.update(|cx| window.app.app.update(cx, |app, _| app.hang_layout_writes()));
    let restart = window.app.window_restart(cx);
    let task = cx.update(|cx| restart.begin(&Default::default(), cx));
    let slot = watch(task, cx);

    pass(cx, Duration::from_millis(1900));
    assert!(answer(&slot, cx).is_none(), "the write gets its time");
    pass(cx, Duration::from_millis(200));

    let handing = answer(&slot, cx).expect("begin answers").expect("a hand-over starts");
    assert!(handing.record().is_some());
}
