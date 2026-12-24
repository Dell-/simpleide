use super::*;

const PAGES: &str = "Categories=Network;WebBrowser;\nMimeType=text/xml;text/html;\n";

struct System {
    _guard: tempfile::TempDir,
    root: PathBuf,
}

impl System {
    fn new() -> Self {
        let guard = tempfile::tempdir().unwrap();
        let root = guard.path().to_path_buf();
        Self { _guard: guard, root }
    }

    fn write(&self, path: &str, text: &str) -> PathBuf {
        let path = self.root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    fn browser(&self, file: &str, name: &str, more: &str) {
        let text = format!("# a comment\n[Desktop Entry]\nName={name}\nName[de]=Anders\nExec=run %u\n{PAGES}{more}");
        self.write(&format!("{file}.desktop"), &text);
    }

    fn places(&self) -> Places {
        let root = self.root.clone();
        Places::new(move |name| match name {
            "HOME" => Some(root.join("home").into()),
            "XDG_DATA_DIRS" => Some(format!("{0}/one:relative:{0}/two", root.display()).into()),
            "XDG_CONFIG_DIRS" => Some(root.join("etc").into()),
            "XDG_CURRENT_DESKTOP" => Some("ubuntu:GNOME".into()),
            _ => None,
        })
    }

    fn names(&self) -> Vec<String> {
        installed(&self.places()).into_iter().map(|browser| browser.name).collect()
    }
}

fn command(exec: &str, path: &str) -> Vec<OsString> {
    Browser { name: String::new(), icon: None, command: words(exec) }.command_for(Path::new(path))
}

// Breaks (bug): a program that only opens pages is taken for a browser, a hidden or removed entry gives a button, a
// browser with two entries has two, or an action's group is read as the entry.
#[test]
fn only_shown_entries_of_browsers_count_and_each_once() {
    let system = System::new();
    system.browser("one/applications/b", "Beta", "[Desktop Action new]\nName=New Window\nNoDisplay=true\n");
    system.browser("two/applications/a", "Alpha", "");
    system.browser("two/applications/b2", "Beta", "");
    system.browser("two/applications/h", "Hidden", "NoDisplay=true\n");
    system.browser("one/applications/gone", "Gone", "");
    system.browser("home/.local/share/applications/gone", "Gone", "Hidden=true\n");
    system.write("one/applications/wine.desktop", "[Desktop Entry]\nName=Wine\nExec=w %u\nMimeType=text/html;\n");
    system
        .write("one/applications/left.desktop", &format!("[Desktop Entry]\nName=Left\nExec=/no/such/program\n{PAGES}"));
    assert_eq!(system.names(), ["Alpha", "Beta"]);
}

// Breaks (bug): the system's default browser is not the first, for a setting of the user, of the
// desktop, or one that names a hidden twin of the shown entry.
#[test]
fn the_default_browser_is_the_first() {
    let system = System::new();
    system.browser("one/applications/a", "Alpha", "");
    system.browser("one/applications/b", "Beta", "");
    system.browser("one/applications/c", "Gamma", "");
    system.browser("one/applications/c-twin", "Gamma", "NoDisplay=true\n");
    assert_eq!(system.names(), ["Alpha", "Beta", "Gamma"]);
    let list = "one/applications/ubuntu-mimeapps.list";
    system.write(list, "[Default Applications]\nx-scheme-handler/https=b.desktop\n");
    assert_eq!(system.names(), ["Beta", "Alpha", "Gamma"]);
    let own = "[Added Associations]\ntext/html=a.desktop\n[Default Applications]\ntext/html=editor.desktop\n\
               x-scheme-handler/https=missing.desktop;c-twin.desktop;\n";
    system.write("home/.config/mimeapps.list", own);
    assert_eq!(system.names(), ["Gamma", "Alpha", "Beta"]);
}

// Breaks (bug): a browser has no icon though the system has one, or a file no picture can be made of is taken.
#[test]
fn the_icon_is_the_entrys_own_file_or_the_one_of_its_name() {
    let system = System::new();
    let own = system.write("snap/icon.png", "");
    let small = system.write("two/icons/hicolor/48x48/apps/beta.png", "");
    system.write("one/icons/hicolor/256x256/apps/beta.png", "");
    system.write("one/pixmaps/gamma.xpm", "");
    system.browser("one/applications/a", "Alpha", &format!("Icon={}\n", own.display()));
    system.browser("one/applications/b", "Beta", "Icon=beta\n");
    system.browser("one/applications/c", "Gamma", "Icon=gamma\n");
    let icons: Vec<_> = installed(&system.places()).into_iter().map(|browser| browser.icon).collect();
    assert_eq!(icons, [Some(own), Some(small), None]);
}

// Breaks (bug): the browser gets a field code as an address, a path with a blank or `#` opens another page, or a quoted
// argument falls apart.
#[test]
fn the_file_stands_where_the_entry_wants_it() {
    assert_eq!(command("chrome %U", "/a b/c#1.html"), ["chrome", "file:///a%20b/c%231.html"]);
    assert_eq!(command("env X=1 fox --name %c %f", "/a b.html"), ["env", "X=1", "fox", "--name", "/a b.html"]);
    assert_eq!(command("fox", "/a.html"), ["fox", "file:///a.html"]);
    assert_eq!(command("\"/opt/my \\\\\"fox\" 5%% %u", "/a"), ["/opt/my \"fox", "5%", "file:///a"]);
}

// Breaks (bug): with no home the machine's own browsers show up in a test's window.
#[test]
fn with_no_home_there_are_no_places() {
    assert_eq!(Places::new(|_| None), Places::default());
    assert!(installed(&Places::default()).is_empty());
}

#[test]
fn a_page_is_known_by_its_extension() {
    assert!(["a.html", "A.HTM", "b.xhtml"].iter().all(|name| is_page(Path::new(name))));
    assert!(["html", "a.html.txt", "a.md"].iter().all(|name| !is_page(Path::new(name))));
}
