//! "Open with Agent" in the tree's menu.

use std::os::unix::fs::PermissionsExt as _;

use contract::Component;

use super::folder_menu::OWN;
use super::*;

const PARTS: &[Component] = &[file_tree_component::COMPONENT, terminal_component::COMPONENT];

// Breaks (bug): the row is there with no agent, offers one that is not installed, moves the acts of the rows under it, or the
// agent starts in another folder or not at all.
#[gpui_kit::test]
fn an_installed_agent_starts_in_a_terminal_of_the_folder(cx: &mut TestAppContext) {
    let ((_guard, folder), (_home, home)) = (dir(), dir());
    std::fs::create_dir(folder.join("src")).unwrap();
    let (variables, window) = ([("HOME", home.as_os_str())], size(px(1280.), px(800.)));
    let app =
        open_launched(cx, window, PARTS, &Choices::all_on(), &variables, "/bin/sh", ProjectsSetup::none(), Some(&folder));
    app.wait_for_files("listing", cx, |app, cx| app.tree(cx, TreeView::lines).iter().any(|line| line == "src"));
    app.right_click_row("src", cx);
    assert_eq!(app.menu_labels(0, cx), OWN, "none is installed");

    let bin = home.join(".local/bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("codex"), "#!/bin/sh\npwd > started\n").unwrap();
    std::fs::set_permissions(bin.join("codex"), std::fs::Permissions::from_mode(0o755)).unwrap();
    app.wait_until("the agent in the next menu", cx, |app, cx| {
        app.tap("escape", cx);
        app.right_click_row("src", cx);
        app.menu_labels(0, cx).len() > OWN.len()
    });
    assert_eq!(app.menu_labels(0, cx)[2..5], ["Open in Terminal", "Open with Agent", "Copy"]);
    for key in ["down", "down", "down", "down", "right"] {
        app.tap(key, cx);
    }
    assert_eq!(app.menu_labels(1, cx), ["Codex"]);
    app.tap("enter", cx);
    app.wait_until("the agent", cx, |_, _| folder.join("src/started").exists());

    // The new tab is kept in the project, which adds a row above.
    app.wait_until("the kept layout in the tree", cx, |app, cx| {
        app.frame(cx);
        app.tree(cx, TreeView::lines).iter().any(|line| line == ".side")
    });
    app.right_click_row("src", cx);
    for _ in 0..7 {
        app.tap("down", cx);
    }
    app.tap("enter", cx);
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("src"), "the rows below act as they say");
}
