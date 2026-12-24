//! A terminal's tab the user named comes back under that name after a restart.

use super::layout_keep::ALL;
use super::layout_keep_labels::{kept_text, open_in};
use super::*;

impl Fixture {
    /// "Rename…" on the first tab called `from`; an empty `to` erases the name.
    fn name_tab(&self, from: &str, to: &str, cx: &mut TestAppContext) {
        let tab = self.numbered("tab", from, cx);
        let panel = self.panels(cx).into_iter().find(|p| p.tabs.iter().any(|name| name == from)).unwrap().id;
        self.right_click_in(panel, gpui_kit::SharedString::from(tab), cx);
        cx.update_window(self.window.into(), |_, window, cx| window.within("split-menu").click("rename", cx)).unwrap();
        self.frame(cx);
        if to.is_empty() {
            self.keys("backspace", cx);
        } else {
            cx.simulate_input(self.window.into(), to);
        }
        self.press_enter(cx);
    }
}

// Breaks (bug): a rename is not written until something else changes; or the name comes back as the terminal's own one,
// so that erasing it leaves the old text on the tab.
#[gpui_kit::test]
fn a_named_terminal_comes_back_with_its_name_and_an_empty_name_gives_it_an_own_one(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (tempfile::tempdir().unwrap(), dir());
    let first = open_in(cx, ALL, state.path(), &folder);
    first.name_tab("sh 1", "build", cx);
    cx.run_until_parked();
    let text = kept_text(state.path());
    assert!(text.ends_with("label 0 build\n"), "{text:?}");

    let second = open_in(cx, ALL, state.path(), &folder);
    assert_eq!(second.tabs_by_panel(cx), [["build"]]);
    second.name_tab("build", "", cx);
    cx.run_until_parked();
    assert_eq!(second.tabs_by_panel(cx), [["sh 1"]]);
    let text = kept_text(state.path());
    assert!(text.ends_with("label 0 sh 1\n"), "{text:?}");
}

// Breaks (bug): the second tab of one name is numbered anew, since only one terminal can hold a name of its own; this
// holds for a name the user took from the shell's own ones too.
#[gpui_kit::test]
fn two_tabs_named_alike_both_come_back_with_the_name(cx: &mut TestAppContext) {
    for name in ["logs", "sh 1"] {
        let (state, (_guard, folder)) = (tempfile::tempdir().unwrap(), dir());
        let first = open_in(cx, ALL, state.path(), &folder);
        let panel = first.panels(cx)[0].id;
        first.click_in(panel, "new-terminal", cx);
        if name != "sh 1" {
            first.name_tab("sh 1", name, cx);
        }
        first.name_tab("sh 2", name, cx);
        first.settle_layout(cx);

        let second = open_in(cx, ALL, state.path(), &folder);
        assert_eq!(second.tabs_by_panel(cx), [[name, name]]);
    }
}

// Breaks (bug): a named tab takes as its hidden own name one that a later tab had, so that erasing the name leaves two tabs
// called alike, which the permission question for agents tells apart by these names alone.
#[gpui_kit::test]
fn a_named_tab_takes_no_own_name_that_a_later_tab_still_has(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (tempfile::tempdir().unwrap(), dir());
    let first = open_in(cx, ALL, state.path(), &folder);
    let panel = first.panels(cx)[0].id;
    first.click_in(panel, "new-terminal", cx);
    first.click_in(panel, "new-terminal", cx);
    first.close_tab("sh 2", cx);
    first.wait_until("the tab to close", cx, |this, cx| this.tabs_by_panel(cx) == [["sh 1", "sh 3"]]);
    first.click_in(panel, "new-terminal", cx);
    first.name_tab("sh 3", "build", cx);
    first.settle_layout(cx);
    assert_eq!(first.tabs_by_panel(cx), [["sh 1", "build", "sh 2"]]);

    let second = open_in(cx, ALL, state.path(), &folder);
    assert_eq!(second.tabs_by_panel(cx), [["sh 1", "build", "sh 2"]]);
    second.name_tab("build", "", cx);
    assert_eq!(second.tabs_by_panel(cx), [["sh 1", "sh 3", "sh 2"]]);
}

// Breaks (bug): the list the agents and their permission question read holds a restored terminal under the bare given
// name, or under its own one.
#[gpui_kit::test]
fn a_restored_named_terminal_is_listed_with_both_names(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (tempfile::tempdir().unwrap(), dir());
    let first = open_in(cx, ALL, state.path(), &folder);
    first.name_tab("sh 1", "build", cx);
    first.settle_layout(cx);

    let second = open_in(cx, ALL, state.path(), &folder);
    let ports = second.ports(cx);
    let listed: Vec<String> = cx.update(|cx| ports.terminals.list(cx)).unwrap().into_iter().map(|t| t.label).collect();
    assert_eq!(listed, ["build (sh 1)"]);
}

// Breaks (bug): the tab does not follow the session in it, takes a shell's own title, loses the name the user gave, or
// a session's name comes back after a restart as one the user gave.
#[gpui_kit::test]
fn a_tab_shows_the_name_of_the_session_in_it_and_the_layout_does_not_keep_it(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (tempfile::tempdir().unwrap(), dir());
    std::fs::write(folder.join("t.sh"), "printf '\\033]0;%s\\007' \"$(cat $1)\"\necho told-$1\n").unwrap();
    for (file, title) in [("a", "◐ release work"), ("b", "✳ review"), ("c", "me@host: ~/p"), ("d", "✳ last")] {
        std::fs::write(folder.join(file), title).unwrap();
    }
    let first = open_in(cx, ALL, state.path(), &folder);
    let shows = |name: &str, cx: &mut TestAppContext| {
        first.wait_until(name, cx, |app, cx| app.tabs(cx) == [name]);
    };
    first.run("sh t.sh a", cx);
    shows("release work", cx);
    first.run("sh t.sh b", cx);
    shows("review", cx);
    first.name_tab("review", "build", cx);
    first.run("sh t.sh d", cx);
    first.wait_for_line("told-d", cx);
    assert_eq!(first.tabs(cx), ["build"], "the user's name stays");
    first.name_tab("build", "", cx);
    shows("last", cx);
    first.run("sh t.sh c", cx);
    shows("sh 1", cx);
    first.run("sh t.sh a", cx);
    shows("release work", cx);
    first.settle_layout(cx);
    let text = kept_text(state.path());
    assert!(text.ends_with("label 0 sh 1\n"), "{text:?}");

    let second = open_in(cx, ALL, state.path(), &folder);
    assert_eq!(second.tabs_by_panel(cx), [["sh 1"]]);
}
