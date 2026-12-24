//! The Terminal component's busy answer. `busy_probe` gives what runs (`Running`); a kind that says nothing answers
//! `None`. Also the item's defaults (tab, unsaved, save, action_state). The shells are real, in a
//! temporary HOME: a script is the terminal's program and sets the job-control mode (`set -m`), so a program
//! it starts gets its own process group as in an interactive shell, and the script waits on the terminal.

use std::os::unix::fs::PermissionsExt;

use contract::points::{ItemKind, NewItem, Running};
use contract::{Contributions, ItemEnded, Start, WindowParts, WorkItem};
use gpui_kit::{
    AnyView, App, Context, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _,
    TestSupportExt as _, Window, div,
};
use component_set::Choices;

use crate::temp_home::temp_home_env;
use super::*;

const WAIT: Duration = Duration::from_secs(5);

/// A Terminal item in a temporary folder whose program is `#!/bin/sh` + `body`; the guards keep the folders.
fn terminal_running(body: &str, cx: &mut TestAppContext) -> (Vec<tempfile::TempDir>, Box<dyn WorkItem>) {
    cx.executor().allow_parking();
    let (folder_guard, folder) = dir();
    let (home_guard, home) = dir();
    let script = folder.join("shell.sh");
    std::fs::write(&script, format!("#!/bin/sh\nset -m\n{body}\n")).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut start = Start::new();
    (terminal_component::COMPONENT.start)(&mut start);
    let contributed = Contributions::new(start.into_contributions());
    let item = cx.update(|cx| {
        ::frame::test_support::init_with_probe(
            cx, None, &[terminal_component::COMPONENT], &Choices::all_on(), crate::frame::test_facts(&[]),
        );
        terminal_component::test_support::use_shell(cx, script.to_str().unwrap());
        terminal_component::test_support::use_env(cx, &temp_home_env(&home));
        let kind: &ItemKind = &contributed.of::<ItemKind>()[0];
        let NewItem::Open(open) = kind.new_item else { panic!("Terminal opens items") };
        open(&folder, &WindowParts::new(), bare_ports(cx), ItemEnded::new(|_| {}), cx).expect("the terminal starts")
    });
    // The probe is there with the shell.
    let started = Instant::now();
    while cx.update(|cx| item.busy_probe(cx)).is_none() {
        assert!(started.elapsed() < WAIT, "the shell is not there");
        std::thread::sleep(Duration::from_millis(10));
        cx.run_until_parked();
    }
    (vec![folder_guard, home_guard], item)
}

/// What the item's probe answers, asked off the UI thread's state as the frame will (the closure runs here).
fn running_of(item: &dyn WorkItem, cx: &mut TestAppContext) -> Running {
    let probe = cx.update(|cx| item.busy_probe(cx)).expect("a terminal gives a probe");
    probe()
}

/// Waits until the item's probe gives the expected answer.
fn wait_for_answer(item: &dyn WorkItem, running: Running, cx: &mut TestAppContext) {
    let started = Instant::now();
    loop {
        let seen = running_of(item, cx);
        if seen == running {
            return;
        }
        assert!(started.elapsed() < WAIT, "busy_probe stays {seen:?}, wanted {running:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

// Break (bug): a terminal with only a background job is read as idle in the Restart popover, or `busy_probe` does not
// count background jobs.
#[gpui_kit::test]
fn a_terminal_with_a_background_job_gives_background_and_is_a_busy_program(cx: &mut TestAppContext) {
    let (_guards, mut item) = terminal_running("sleep 30 &\nread line", cx);
    wait_for_answer(&*item, Running::Background(Some("sleep".into())), cx);
    cx.update(|cx| item.close(cx));
}

// Break: `Front` maps to something else than a program (idle or unknown), or the name is lost on the way. A bug.
#[gpui_kit::test]
fn a_terminal_with_a_program_in_front_gives_front_and_is_a_busy_program(cx: &mut TestAppContext) {
    let (_guards, mut item) = terminal_running("sleep 31", cx);
    wait_for_answer(&*item, Running::Front(Some("sleep".into())), cx);
    cx.update(|cx| item.close(cx));
}

// Break: a terminal with nothing running answers a program (the question asked at every close). A bug.
#[gpui_kit::test]
fn a_terminal_with_nothing_running_gives_idle(cx: &mut TestAppContext) {
    let (_guards, mut item) = terminal_running("read line", cx);
    wait_for_answer(&*item, Running::Idle, cx);
    cx.update(|cx| item.close(cx));
}

struct Body {
    focus: FocusHandle,
}

impl Render for Body {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().id("plain-body").track_focus(&self.focus).size_full().child("a plain item").test_support()
    }
}

/// A kind of item that overrides none of the optional methods.
struct PlainItem {
    body: AnyView,
    focus: FocusHandle,
}

impl WorkItem for PlainItem {
    fn title(&self) -> String {
        "plain".into()
    }

    fn view(&self) -> AnyView {
        self.body.clone()
    }

    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

// Break: the default makes a probe for every kind (a row for an item that holds no program). A bug (an item nobody
// asked is not read as busy).
#[gpui_kit::test]
fn a_kind_that_does_not_override_busy_probe_answers_none(cx: &mut TestAppContext) {
    let has_probe = cx.update(|cx| {
        let focus = cx.focus_handle();
        let body = cx.new(|_| Body { focus: focus.clone() }).into();
        PlainItem { body, focus }.busy_probe(cx).is_some()
    });
    assert!(!has_probe);
}

// Breaks (bug): a default that changes what Terminal shows or blocks: a tab label other than `title()`, a
// mark, an unsaved state, a save that is not `Done` at once, or a disabled panel action (the Restart Terminal button).
#[gpui_kit::test]
fn an_item_that_overrides_nothing_has_the_defaults(cx: &mut TestAppContext) {
    let (look, unsaved, saved, state) = cx.update(|cx| {
        let focus = cx.focus_handle();
        let body = cx.new(|_| Body { focus: focus.clone() }).into();
        let mut item = PlainItem { body, focus };
        let saved = item.save(cx);
        (item.tab(cx), item.unsaved(cx), saved, item.action_state("restart", cx))
    });
    assert_eq!(look.label, "plain", "the tab's label is the title");
    assert_eq!(look.mark, None);
    assert_eq!(look.description, None);
    assert_eq!(unsaved, None);
    assert!(state.enabled, "an action is enabled unless the item says otherwise");
    assert_eq!(state.reason, None);
    let saved = cx.foreground_executor().block_test(saved);
    assert_eq!(saved, contract::Saved::Done, "nothing to save is done at once");
}
