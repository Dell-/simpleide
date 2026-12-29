//! A page opens in a browser of the system from the place of Markdown's Preview button. The system is a planted home: no
//! test looks at the machine's browsers or starts one.

use std::os::unix::fs::PermissionsExt;

use ::frame::registry::Launch;

use super::*;
use crate::frame::process_init::window_only;

struct Planted(PathBuf);

impl contract::LaunchFacts for Planted {
    fn helper(&self, _: &str) -> PathBuf {
        PathBuf::new()
    }

    fn var(&self, name: &str) -> Option<std::ffi::OsString> {
        match name {
            "HOME" => Some(self.0.clone().into()),
            "XDG_DATA_DIRS" | "XDG_CONFIG_DIRS" => Some(self.0.join("shared").into()),
            _ => None,
        }
    }
}

fn write(path: PathBuf, text: &str) -> PathBuf {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, text).unwrap();
    path
}

/// A browser that writes down what it is given.
fn plant(home: &Path, id: &str, name: &str) -> PathBuf {
    let given = home.join(format!("{id}.given"));
    let program = write(
        home.join(id),
        &format!("#!/bin/sh\nprintf %s \"$1\" > '{0}.new' && mv '{0}.new' '{0}'\n", given.display()),
    );
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let entry = format!(
        "[Desktop Entry]\nName={name}\nExec={} %U\nCategories=WebBrowser;\nMimeType=text/html;\n",
        program.display()
    );
    write(home.join(format!(".local/share/applications/{id}.desktop")), &entry);
    given
}

fn window_at(home: &Path, folder: &Path, cx: &mut TestAppContext) -> Fixture {
    cx.executor().allow_parking();
    let launch = Launch::prepare(TREE_AND_EDITOR, &Choices::all_on(), Arc::new(Planted(home.to_path_buf()))).unwrap();
    cx.update(|cx| ::frame::test_support::init_prepared(cx, None, &launch));
    window_only(cx, Some(folder))
}

// Breaks (bug): a page has no button for a browser, the default one is not the first, a click opens another file or
// another browser, or a text file has the buttons.
#[gpui_kit::test]
fn a_page_opens_in_the_browser_whose_button_is_clicked(cx: &mut TestAppContext) {
    let ((_homes, home), (_guard, folder)) = (dir(), dir());
    let alpha = plant(&home, "alpha", "Alpha");
    let beta = plant(&home, "beta", "Beta");
    write(home.join(".config/mimeapps.list"), "[Default Applications]\ntext/html=beta.desktop\n");
    let page = write(folder.join("a page.html"), "<p>hello</p>\n");
    let plain = write(folder.join("a.txt"), "plain\n");
    let app = window_at(&home, &folder, cx);
    app.keep_open(&page, "<p>hello</p>\n", cx);
    app.wait_until("the buttons", cx, |a, cx| a.shows(("open-in-browser", 1usize), cx));
    assert!(!app.shows(("open-in-browser", 2usize), cx));

    let url = format!("file://{}/a%20page.html", folder.display());
    app.click(("open-in-browser", 0usize), cx);
    app.wait_until("the default browser", cx, |_, _| beta.exists());
    assert_eq!(std::fs::read_to_string(&beta).unwrap(), url);
    assert!(!alpha.exists(), "one browser starts");
    app.click(("open-in-browser", 1usize), cx);
    app.wait_until("the other browser", cx, |_, _| alpha.exists());

    app.keep_open(&plain, "plain\n", cx);
    app.frame(cx);
    assert!(!app.shows(("open-in-browser", 0usize), cx), "a text file has no browser");
}

// Breaks (bug): a browser that cannot start says nothing.
#[gpui_kit::test]
fn a_browser_that_does_not_start_gives_a_message(cx: &mut TestAppContext) {
    let ((_homes, home), (_guard, folder)) = (dir(), dir());
    plant(&home, "alpha", "Alpha");
    let page = write(folder.join("a.html"), "<p>hello</p>\n");
    let app = window_at(&home, &folder, cx);
    app.keep_open(&page, "<p>hello</p>\n", cx);
    app.wait_until("the button", cx, |a, cx| a.shows(("open-in-browser", 0usize), cx));
    std::fs::remove_file(home.join("alpha")).unwrap();
    app.click(("open-in-browser", 0usize), cx);
    app.wait_until("the message", cx, |a, cx| a.toasts(cx).iter().any(|t| format!("{t:?}").contains("Alpha did not start")));
}
