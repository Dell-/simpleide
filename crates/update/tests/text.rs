//! The words of the Updates component, tested from plain values without a window.
//! A path arrives already shown.

use std::io::ErrorKind;

use update::text::{
    RestartReason, cannot_install_check, cannot_install_mixed, cannot_install_timeout, cannot_install_write,
    cannot_put_back, cannot_read_update, cannot_restart, cannot_start_new, install_facts, install_keeps_running,
    install_title, restart_facts, restart_title,
};

// Breaks: any of the popover's own sentences changes, or the commit is not cut to 7 characters.
// A bug.
#[test]
fn the_install_and_restart_sentences_are_worded_so() {
    assert_eq!(install_title("0.3.1"), "Update to 0.3.1?");
    assert_eq!(restart_title(), "Restart to update?");
    assert_eq!(
        install_facts("0.3.0", Some("2026-12-11 14:05"), Some("51b7a83c0de1234")),
        "You have 0.3.0. Published 2026-12-11 14:05, commit 51b7a83."
    );
    assert_eq!(
        install_facts("0.3.0", Some("2026-12-11 14:05"), None),
        "You have 0.3.0. Published 2026-12-11 14:05."
    );
    assert_eq!(install_facts("0.3.0", None, Some("51b7a83c0de")), "You have 0.3.0. Commit 51b7a83.");
    assert_eq!(install_facts("0.3.0", None, None), "You have 0.3.0.");
    assert_eq!(
        install_keeps_running("0.3.1"),
        "Your terminals keep running. 0.3.1 starts after Restart to Update or the next time you open simple-ide."
    );
    assert_eq!(restart_facts("0.3.1", "0.3.0"), "0.3.1 is installed; this window still runs 0.3.0.");
}

// Breaks: the message loses the path range (the toast stops marking the shown path), or shows the raw reason's
// full stop twice. A bug.
#[test]
fn an_unreadable_update_names_the_shown_path_and_what_the_window_keeps_doing() {
    let shown = "~/.local/share/simple-ide/updates/simple-ide-0.3.1.manifest";
    let message = cannot_read_update(shown, "line 3 is not key = value.", "0.3.0");
    assert_eq!(message.title, format!("Cannot read the update {shown}: line 3 is not key = value."));
    assert_eq!(
        message.detail,
        "This window keeps running 0.3.0. The update is ignored until it is published again."
    );
    assert_eq!(&message.title[message.path.unwrap()], shown);
}

// Breaks: a failed write names the wrong reason or fix per error kind, or the shown folder is lost. A bug.
#[test]
fn a_failed_write_names_the_reason_and_the_fix_for_permission_denied_and_a_full_disk() {
    let dir = "~/.local/share/simple-ide";
    let denied = cannot_install_write("0.3.1", ErrorKind::PermissionDenied, dir, "0.3.0");
    assert_eq!(denied.title, "Cannot install 0.3.1: permission denied.");
    assert_eq!(
        denied.detail,
        "Nothing was changed; this window keeps running 0.3.0. Check that you can write to ~/.local/share/simple-ide, then use Update to 0.3.1 again."
    );
    let full = cannot_install_write("0.3.1", ErrorKind::StorageFull, dir, "0.3.0");
    assert_eq!(full.title, "Cannot install 0.3.1: no space left on device.");
    assert_eq!(
        full.detail,
        "Nothing was changed; this window keeps running 0.3.0. Free some disk space, then use Update to 0.3.1 again."
    );
    assert_eq!(full.path, None);
}

// Breaks: an install that left files of two builds says that nothing was changed, or hides the way out. A bug.
#[test]
fn an_install_that_left_files_of_two_builds_says_so_and_names_the_installer() {
    let mixed = cannot_install_mixed("0.3.1", "0.3.0");
    assert_eq!(mixed.title, "Cannot install 0.3.1: the old files could not be put back.");
    assert_eq!(
        mixed.detail,
        "The installed simple-ide may now hold files of two builds; this window keeps running 0.3.0. Before you close it, run tools/install/linux.sh from the simple-ide repository."
    );
    assert_eq!(mixed.path, None);
}

// Breaks: a failed check or a timeout forgets to say that nothing changed or what to do; a timeout blames the new
// build when it was the installed program that gave no answer. A bug.
#[test]
fn failed_installs_change_nothing_and_say_what_to_do() {
    let check = cannot_install_check("0.3.1", "--version ended with exit status: 1", "0.3.0");
    assert_eq!(
        check.title,
        "Cannot install 0.3.1: the new build does not start (--version ended with exit status: 1)."
    );
    assert_eq!(check.detail, "Nothing was changed; this window keeps running 0.3.0. Publish the build again.");
    let timeout = cannot_install_timeout("0.3.1", "0.3.0");
    assert_eq!(timeout.title, "Cannot install 0.3.1: no answer after 10 s.");
    assert_eq!(timeout.detail, "Nothing was changed; this window keeps running 0.3.0. Use Update to 0.3.1 again.");
}

// Breaks: the restart messages swap what is kept or put back, or lose the hint to run the installer. A bug.
#[test]
fn failed_restarts_say_what_the_window_keeps_and_how_to_fix_a_build_that_was_not_put_back() {
    let not_started = cannot_start_new("0.3.1", RestartReason::Timeout, "0.3.0");
    assert_eq!(not_started.title, "Cannot start simple-ide 0.3.1: no answer after 10 s.");
    assert_eq!(not_started.detail, "0.3.0 was put back; this window keeps running with its terminals.");
    let not_restarted = cannot_restart(RestartReason::Timeout, "0.3.0");
    assert_eq!(not_restarted.title, "Cannot restart simple-ide: no answer after 10 s.");
    assert_eq!(not_restarted.detail, "This window keeps running 0.3.0 with its terminals.");
    let not_put_back = cannot_put_back("0.3.0", "0.3.1", "permission denied");
    assert_eq!(not_put_back.title, "Cannot put simple-ide 0.3.0 back after 0.3.1 did not start: permission denied.");
    assert_eq!(
        not_put_back.detail,
        "This window keeps running 0.3.0 with its terminals, but a new window may not start. Before you close it, run tools/install/linux.sh from the simple-ide repository."
    );
}

// Breaks: a spawn reason keeps its capital, an exit loses its status, the timeout loses its 10 s. A bug.
#[test]
fn the_reason_words_are_made_here_a_spawn_reason_in_lower_case_an_exit_with_its_status_a_timeout_in_ten_seconds() {
    let spawn = cannot_restart(RestartReason::Spawn("Permission denied (os error 13)"), "0.3.0");
    assert_eq!(spawn.title, "Cannot restart simple-ide: permission denied (os error 13).");
    let exited = cannot_start_new("0.3.1", RestartReason::Exited("exit status: 1"), "0.3.0");
    assert_eq!(exited.title, "Cannot start simple-ide 0.3.1: the new window ended (exit status: 1).");
    let timeout = cannot_start_new("0.3.1", RestartReason::Timeout, "0.3.0");
    assert_eq!(timeout.title, "Cannot start simple-ide 0.3.1: no answer after 10 s.");
    let put_back = cannot_put_back("0.3.0", "0.3.1", "Permission denied (os error 13)");
    assert_eq!(
        put_back.title,
        "Cannot put simple-ide 0.3.0 back after 0.3.1 did not start: permission denied (os error 13)."
    );
}

// Breaks: a reason that ends with a full stop gets a second one. A bug.
#[test]
fn a_reason_with_its_own_full_stop_does_not_get_a_second_one() {
    let n = cannot_restart(RestartReason::Spawn("It ended."), "0.3.0");
    assert_eq!(n.title, "Cannot restart simple-ide: it ended.");
}
