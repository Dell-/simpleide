//! The fixture the behaviour tests share: the window, its queries, the waits and the process helpers.

use contract::LaunchFacts;
use gpui_kit::{Rgba, ScaledPixels, point};

use std::ffi::OsStr;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::scratch_env::scratch;
use crate::temp_home::temp_home_env;
use workbench::places::Places;
use workbench::signed::{self, Answer};
use super::*;

pub(crate) fn shell_of(view: Option<gpui_kit::AnyView>, cx: &gpui_kit::App) -> Option<Entity<TerminalView>> {
    view?.downcast::<TerminalTab>().ok()?.read(cx).shell()
}

pub(crate) type Launched = Rc<RefCell<Vec<PathBuf>>>;

pub(crate) struct Fixture {
    /// The temporary HOME of the window's shells lives as long as the window.
    pub(crate) _home: tempfile::TempDir,
    pub(crate) window: WindowHandle<Root>,
    pub(crate) app: Entity<AppWindow>,
    pub(crate) launched: Launched,
}

pub(crate) fn open(cx: &mut TestAppContext, folder_arg: Option<&Path>) -> Fixture {
    open_with(cx, folder_arg, "/bin/sh", None)
}

/// `shell` is the terminal's program; `probe` the file the timing stamps go to.
pub(crate) fn open_with(
    cx: &mut TestAppContext,
    folder_arg: Option<&Path>,
    shell: &str,
    probe: Option<PathBuf>,
) -> Fixture {
    open_sized(cx, size(px(1280.), px(800.)), folder_arg, shell, probe)
}

pub(crate) fn open_sized(
    cx: &mut TestAppContext,
    window_size: gpui_kit::Size<gpui_kit::Pixels>,
    folder_arg: Option<&Path>,
    shell: &str,
    probe: Option<PathBuf>,
) -> Fixture {
    open_updating(cx, window_size, folder_arg, shell, probe, no_updates())
}

/// What a test says about the window's update setup in one place: the frame's `WindowSetup` and Updates' own
/// `UpdateSetup` are made from it, so a test never states its version twice.
pub(crate) struct UpdateSetup {
    pub(crate) install: Option<update::Install>,
    pub(crate) latest: Option<updates_component::LatestRelease>,
    pub(crate) homebrew: bool,
    pub(crate) own_version: update::Version,
    pub(crate) own_exe: PathBuf,
    pub(crate) restart_file: Option<PathBuf>,
    pub(crate) step_limit: Duration,
}

impl UpdateSetup {
    /// Chooses Updates' setup for this `App` and gives the frame's.
    pub(crate) fn apply(self, cx: &mut TestAppContext) -> WindowSetup {
        let own_version = self.own_version.to_string();
        let copy = update::RunningCopy::new(self.own_exe.clone(), self.install.clone());
        let (restart_file, step_limit) = (self.restart_file, self.step_limit);
        let window = WindowSetup { own_version, restart_file, record: None, input: None, copy, step_limit };
        let updates = updates_component::UpdateSetup {
            install: self.install,
            latest: self.latest,
            homebrew: self.homebrew,
            own_version: self.own_version,
            own_exe: self.own_exe,
            step_limit: self.step_limit,
        };
        cx.update(|cx| updates_component::test_support::use_setup(cx, updates));
        window
    }
}

/// A window that is no installed copy: it neither watches nor shows an update.
pub(crate) fn no_updates() -> UpdateSetup {
    UpdateSetup {
        install: None,
        latest: None,
        homebrew: false,
        own_version: update::Version::parse(env!("CARGO_PKG_VERSION")).unwrap(),
        own_exe: PathBuf::new(),
        restart_file: None,
        step_limit: Duration::from_secs(10),
    }
}

/// The product's components without the Editor: the frame and Terminal tests read a strip and an empty state without
/// an Editor kind. The Editor's own tests name their lists.
const WITHOUT_EDITOR: &[contract::Component] = &[
    file_tree_component::COMPONENT,
    terminal_component::COMPONENT,
    terminal_host_component::COMPONENT,
    updates_component::COMPONENT,
];

pub(crate) fn open_updating(
    cx: &mut TestAppContext,
    window_size: gpui_kit::Size<gpui_kit::Pixels>,
    folder_arg: Option<&Path>,
    shell: &str,
    probe: Option<PathBuf>,
    updates: UpdateSetup,
) -> Fixture {
    open_updating_of(cx, window_size, WITHOUT_EDITOR, &[], folder_arg, shell, probe, updates)
}

/// `open_updating` with a component list and launch variables of the test's own.
#[allow(clippy::too_many_arguments)]
pub(crate) fn open_updating_of(
    cx: &mut TestAppContext,
    window_size: gpui_kit::Size<gpui_kit::Pixels>,
    components: &'static [contract::Component],
    variables: &[(&str, &OsStr)],
    folder_arg: Option<&Path>,
    shell: &str,
    probe: Option<PathBuf>,
    updates: UpdateSetup,
) -> Fixture {
    // The PTY threads and the watch wake tasks from outside the deterministic scheduler.
    cx.executor().allow_parking();
    let home_root = tempfile::tempdir().unwrap();
    let setup = updates.apply(cx);
    cx.update(|cx| {
        ::frame::test_support::init_with_probe(
            cx, probe, components, &Choices::all_on(), crate::frame::test_facts(variables),
        );
        terminal_component::test_support::use_shell(cx, shell);
        terminal_component::test_support::use_env(cx, &temp_home_env(home_root.path()));
    });
    let launched = Launched::default();
    let recorder = launched.clone();
    let start: StartInstance = Rc::new(move |folder| {
        recorder.borrow_mut().push(folder.to_path_buf());
        Ok(())
    });
    let arg = folder_arg.map(|p| p.as_os_str().to_owned());
    let mut content = None;
    let window = cx.open_window(window_size, |window, cx| {
        let app = cx.new(|cx| AppWindow::from_prepared_launch(arg, start, setup, ProjectsSetup::none(), window, cx));
        content = Some(app.clone());
        Root::new(app, window, cx)
    });
    cx.run_until_parked();
    let fixture = Fixture { _home: home_root, window, app: content.unwrap(), launched };
    fixture.wait_for_shells(cx);
    fixture.frame(cx);
    fixture
}

/// A window whose components are the given list: the test chooses them by this list, never by Cargo features.
pub(crate) fn open_list(
    cx: &mut TestAppContext,
    components: &'static [contract::Component],
    folder_arg: Option<&Path>,
) -> Fixture {
    open_chosen(cx, components, &Choices::all_on(), folder_arg)
}

/// `open_list` with the user's choices: a part the choices turn off is in the list and is not started.
pub(crate) fn open_chosen(
    cx: &mut TestAppContext,
    components: &'static [contract::Component],
    choices: &Choices,
    folder_arg: Option<&Path>,
) -> Fixture {
    open_chosen_sized(cx, size(px(1280.), px(800.)), components, choices, folder_arg)
}

/// `open_chosen` in a window of this size.
pub(crate) fn open_chosen_sized(
    cx: &mut TestAppContext,
    window_size: gpui_kit::Size<gpui_kit::Pixels>,
    components: &'static [contract::Component],
    choices: &Choices,
    folder_arg: Option<&Path>,
) -> Fixture {
    open_set_up(cx, window_size, components, choices, ProjectsSetup::none(), folder_arg)
}

/// `open_list` whose window keeps the project's state in its `.side`; the other windows have no home and keep nothing.
pub(crate) fn open_keeping(
    cx: &mut TestAppContext,
    components: &'static [contract::Component],
    folder_arg: Option<&Path>,
) -> Fixture {
    open_keeping_sized(cx, size(px(1280.), px(800.)), components, folder_arg)
}

pub(crate) fn open_keeping_sized(
    cx: &mut TestAppContext,
    window_size: gpui_kit::Size<gpui_kit::Pixels>,
    components: &'static [contract::Component],
    folder_arg: Option<&Path>,
) -> Fixture {
    let home = tempfile::tempdir().unwrap();
    let variables = [("HOME", home.path().as_os_str())];
    if let Some(folder) = folder_arg {
        // A window that is still open writes what it has pending before the next one looks.
        cx.run_until_parked();
        accept(home.path(), folder);
    }
    let (choices, setup) = (&Choices::all_on(), ProjectsSetup::none());
    let app = open_launched(cx, window_size, components, choices, &variables, "/bin/sh", setup, folder_arg);
    // Each write of the window reads the key under this home.
    KEPT_HOMES.with_borrow_mut(|homes| homes.push(home));
    app
}

thread_local! {
    static KEPT_HOMES: RefCell<Vec<tempfile::TempDir>> = const { RefCell::new(Vec::new()) };
}

/// The user's yes to what a test put into the `.side` of `folder`, under the home `home`.
pub(crate) fn accept(home: &Path, folder: &Path) {
    answer_side(&home.join(".simple-ide"), folder, Answer::Accept);
}

/// `app_home` is the program's own folder, `.simple-ide` of a home.
pub(crate) fn answer_side(app_home: &Path, folder: &Path, answer: Answer) {
    if !folder.join(".side").is_dir() {
        return;
    }
    let places = Places::at(app_home);
    let arrived = signed::check(&places, folder).unwrap().arrived;
    signed::answer(&places, folder, &arrived, answer).unwrap();
}

/// `open_chosen_sized` with the window's clock and time zone of `projects`.
pub(crate) fn open_set_up(
    cx: &mut TestAppContext,
    window_size: gpui_kit::Size<gpui_kit::Pixels>,
    components: &'static [contract::Component],
    choices: &Choices,
    projects: ProjectsSetup,
    folder_arg: Option<&Path>,
) -> Fixture {
    scratch();
    open_launched(cx, window_size, components, choices, &[], "/bin/sh", projects, folder_arg)
}

/// The terminals' host as this build made it.
const HOST: &str = env!("CARGO_BIN_EXE_simple-ide-terminal-host");

/// Launch facts ready for hosted terminals: the folder of the built host and `variables`. The runtime folder is the
/// test's own, never the tester's, and short enough for a socket's path.
pub(crate) fn test_facts(variables: &[(&str, &OsStr)]) -> ::frame::registry::ExecutableLaunchFacts {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = ROOT.get_or_init(|| tempfile::Builder::new().tempdir_in("/tmp").expect("a temporary folder").keep());
    let own = root.join(NEXT.fetch_add(1, Ordering::Relaxed).to_string());
    let (runtime, state) = (own.join("run"), own.join("state"));
    let mut all = vec![("XDG_RUNTIME_DIR", runtime.as_os_str())];
    // A test that names a HOME keeps its state under it.
    if !variables.iter().any(|(name, _)| *name == "HOME") {
        all.push(("XDG_STATE_HOME", state.as_os_str()));
    }
    all.extend_from_slice(variables);
    // The File tree asks the shell of `SHELL` for its `PATH`: a test that names none gets one that cannot be started.
    if !variables.iter().any(|(name, _)| *name == "SHELL") {
        all.push(("SHELL", OsStr::new("/nonexistent/no-shell")));
    }
    let facts =
        ::frame::registry::ExecutableLaunchFacts::injected(Path::new(HOST).parent().expect("the host's folder"), &all);
    match variables.iter().find(|(name, _)| *name == "HOME").map(|(_, home)| Path::new(home)) {
        Some(home) if home.is_dir() => facts.at_home(home),
        _ => facts,
    }
}

pub(crate) fn init_launched(
    cx: &mut gpui_kit::App,
    components: &[contract::Component],
    choices: &Choices,
    variables: &[(&str, &OsStr)],
) {
    let facts = test_facts(variables);
    let launch = ::frame::registry::Launch::prepare(components, choices, Arc::new(facts)).unwrap();
    ::frame::test_support::init_prepared(cx, None, &launch);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn open_launched(
    cx: &mut TestAppContext,
    window_size: gpui_kit::Size<gpui_kit::Pixels>,
    components: &'static [contract::Component],
    choices: &Choices,
    variables: &[(&str, &OsStr)],
    shell: &str,
    projects: ProjectsSetup,
    folder_arg: Option<&Path>,
) -> Fixture {
    let setup = no_updates().apply(cx);
    open_launched_as(cx, setup, window_size, components, choices, variables, shell, projects, folder_arg)
}

/// `open_launched` in a window that started as `setup` says.
#[allow(clippy::too_many_arguments)]
pub(crate) fn open_launched_as(
    cx: &mut TestAppContext,
    setup: WindowSetup,
    window_size: gpui_kit::Size<gpui_kit::Pixels>,
    components: &'static [contract::Component],
    choices: &Choices,
    variables: &[(&str, &OsStr)],
    shell: &str,
    projects: ProjectsSetup,
    folder_arg: Option<&Path>,
) -> Fixture {
    cx.executor().allow_parking();
    let home_root = tempfile::tempdir().unwrap();
    cx.update(|cx| {
        init_launched(cx, components, choices, variables);
        terminal_component::test_support::use_shell(cx, shell);
        terminal_component::test_support::use_env(cx, &temp_home_env(home_root.path()));
    });
    let launched = Launched::default();
    let recorder = launched.clone();
    let start: StartInstance = Rc::new(move |folder| {
        recorder.borrow_mut().push(folder.to_path_buf());
        Ok(())
    });
    let arg = folder_arg.map(|p| p.as_os_str().to_owned());
    let mut content = None;
    let window = cx.open_window(window_size, |window, cx| {
        let app = cx.new(|cx| {
            AppWindow::from_prepared_launch(arg, start, setup, projects, window, cx)
        });
        content = Some(app.clone());
        Root::new(app, window, cx)
    });
    cx.run_until_parked();
    let fixture = Fixture { _home: home_root, window, app: content.unwrap(), launched };
    fixture.wait_for_shells(cx);
    fixture.frame(cx);
    fixture
}

impl Fixture {
    /// Two frames: the field is measured while painting and the panels follow in the next one.
    pub(crate) fn frame(&self, cx: &mut TestAppContext) {
        for _ in 0..2 {
            cx.update_window(self.window.into(), |_, window, cx| window.render_frame(cx)).unwrap();
        }
    }

    pub(crate) fn click(&self, id: impl Into<ElementId>, cx: &mut TestAppContext) {
        cx.update_window(self.window.into(), |_, window, cx| window.click(id, cx)).unwrap();
        self.wait_for_shells(cx);
    }

    pub(crate) fn folder(&self, cx: &mut TestAppContext) -> Option<PathBuf> {
        cx.update(|cx| self.app.read(cx).folder_path().map(Path::to_path_buf))
    }

    pub(crate) fn has_tree(&self, cx: &mut TestAppContext) -> bool {
        cx.update(|cx| self.app.read(cx).side_view().is_some())
    }

    /// The File tree's view, which the component made behind the side-view point.
    pub(crate) fn tree_view(&self, cx: &gpui_kit::App) -> Option<Entity<TreeView>> {
        self.app.read(cx).side_view().and_then(|view| view.downcast::<TreeView>().ok())
    }

    pub(crate) fn tree_names(&self, cx: &mut TestAppContext) -> Vec<String> {
        cx.update(|cx| self.tree_view(cx).map(|tree| tree.read(cx).names()).unwrap_or_default())
    }

    pub(crate) fn is_gone(&self, cx: &mut TestAppContext) -> bool {
        cx.update(|cx| self.app.read(cx).is_gone())
    }

    pub(crate) fn title(&self, cx: &mut TestAppContext) -> String {
        cx.update(|cx| self.app.read(cx).window_title())
    }

    pub(crate) fn title_bar(&self, cx: &mut TestAppContext) -> String {
        cx.update(|cx| self.app.read(cx).title_bar_text())
    }

    pub(crate) fn notices(&self, cx: &mut TestAppContext) -> Vec<String> {
        cx.update(|cx| self.app.read(cx).notice_titles())
    }

    pub(crate) fn terminal_text(&self, cx: &mut TestAppContext) -> String {
        cx.update(|cx| {
            self.shell(cx).map(|view| view.read(cx).text()).unwrap_or_default()
        })
    }

    /// The active tab's terminal; none while it waits for its shell or has none.
    pub(crate) fn shell(&self, cx: &gpui_kit::App) -> Option<Entity<TerminalView>> {
        shell_of(self.app.read(cx).active_view(cx), cx)
    }

    /// The two lines of the active tab when it has no shell.
    pub(crate) fn not_started(&self, cx: &mut TestAppContext) -> Option<[String; 2]> {
        cx.update(|cx| self.app.read(cx).active_view(cx)?.downcast::<TerminalTab>().ok()?.read(cx).lines_shown())
    }

    /// The lines of the active tab while it waits for another window's shell.
    pub(crate) fn bringing_back(&self, cx: &mut TestAppContext) -> Option<[String; 2]> {
        cx.update(|cx| self.app.read(cx).active_view(cx)?.downcast::<TerminalTab>().ok()?.read(cx).bringing_back())
    }

    /// The program of the terminals asked for from now on; their HOME stays the window's temporary one.
    pub(crate) fn change_shell(&self, shell: &str, cx: &mut TestAppContext) {
        cx.update(|cx| terminal_component::test_support::use_shell(cx, shell));
    }

    /// Waits until no terminal waits for its shell; not while the test holds the starts.
    pub(crate) fn wait_for_shells(&self, cx: &mut TestAppContext) {
        let waiting = |this: &Self, cx: &mut TestAppContext| {
            cx.update(|cx| {
                !terminal_component::test_support::holds_starts(cx)
                    && terminal_component::test_support::starting(this.app.read(cx).parts(), cx) > 0
            })
        };
        cx.run_until_parked();
        if waiting(self, cx) {
            self.wait_until("the shells", cx, |this, cx| !waiting(this, cx));
        }
    }

    pub(crate) fn tabs(&self, cx: &mut TestAppContext) -> Vec<String> {
        cx.update(|cx| self.app.read(cx).tab_names(cx))
    }

    pub(crate) fn active_tab(&self, cx: &mut TestAppContext) -> Option<String> {
        cx.update(|cx| self.app.read(cx).active_tab(cx))
    }

    pub(crate) fn shows_empty_state(&self, cx: &mut TestAppContext) -> bool {
        cx.update(|cx| self.app.read(cx).shows_empty_state(cx))
    }

    pub(crate) fn icon(&self, cx: &mut TestAppContext) -> KindState {
        cx.update_window(self.window.into(), |_, window, cx| self.app.read(cx).kind_icon("terminal", window, cx)).unwrap()
    }

    pub(crate) fn badge(&self, cx: &mut TestAppContext) -> usize {
        cx.update(|cx| self.app.read(cx).kind_badge("terminal", cx))
    }

    pub(crate) fn badge_label(&self, cx: &mut TestAppContext) -> Option<String> {
        cx.update(|cx| self.app.read(cx).kind_badge_label("terminal", cx))
    }

    pub(crate) fn tooltip(&self, cx: &mut TestAppContext) -> String {
        cx.update_window(self.window.into(), |_, window, cx| self.app.read(cx).kind_tooltip("terminal", window, cx)).unwrap()
    }

    pub(crate) fn terminal_shown(&self, cx: &mut TestAppContext) -> bool {
        cx.update(|cx| self.app.read(cx).terminal_shown(cx))
    }

    pub(crate) fn terminal_focused(&self, cx: &mut TestAppContext) -> bool {
        cx.update_window(self.window.into(), |_, window, cx| self.app.read(cx).terminal_focused(window, cx)).unwrap()
    }

    pub(crate) fn empty_lines(&self, cx: &mut TestAppContext) -> Vec<String> {
        cx.update(|cx| self.app.read(cx).empty_state_lines(cx))
    }

    /// The focus leaves the terminal (the user clicked elsewhere, e.g. in the tree).
    pub(crate) fn blur(&self, cx: &mut TestAppContext) {
        cx.update_window(self.window.into(), |_, window, cx| window.blur(cx)).unwrap();
        self.frame(cx);
    }

    pub(crate) fn hover(&self, id: impl Into<ElementId>, cx: &mut TestAppContext) {
        cx.update_window(self.window.into(), |_, window, cx| window.hover(id, cx)).unwrap();
        cx.run_until_parked();
    }

    pub(crate) fn middle_click(&self, id: impl Into<ElementId>, cx: &mut TestAppContext) {
        let middle = ClickOptions::new().with_button(MouseButton::Middle);
        cx.update_window(self.window.into(), |_, window, cx| window.click_with_options(id, middle, cx)).unwrap();
        cx.run_until_parked();
    }

    /// The bounds of the last frame's paths filled with `color`: the kit paints its marks and selections with paths,
    /// which `painted_quads` does not hold.
    pub(crate) fn paths(&self, color: Rgba, cx: &mut TestAppContext) -> Vec<gpui_kit::Bounds<gpui_kit::Pixels>> {
        cx.update_window(self.window.into(), |_, window, _| {
            let (mut paints, mut curves, mut tiles) = (Vec::new(), Vec::new(), Vec::new());
            for path in &window.rendered_scene().paths {
                path.append_to(&mut paints, &mut curves, &mut tiles);
            }
            let scale = window.scale_factor();
            let at = |scaled: ScaledPixels| px(f64::from(scaled) as f32 / scale);
            paints
                .iter()
                .filter(|paint| paint.color.as_solid() == Some(color.into()))
                .map(|paint| {
                    let (origin, extent) = (paint.bounds.origin, paint.bounds.size);
                    gpui_kit::Bounds::new(point(at(origin.x), at(origin.y)), size(at(extent.width), at(extent.height)))
                })
                .collect()
        })
        .unwrap()
    }

    /// Whether an element with this id is in the last frame.
    pub(crate) fn shows(&self, id: impl Into<ElementId>, cx: &mut TestAppContext) -> bool {
        cx.update_window(self.window.into(), |_, window, _| window.try_find(id).is_some()).unwrap()
    }

    /// The element id of the tab drawn with this label: `prefix` is `tab`, `focus-tab` or `close`, and the id ends in the
    /// item's number. No drawn tab has the label: an id no element has (so `shows` says no).
    pub(crate) fn numbered(&self, prefix: &str, label: &str, cx: &mut TestAppContext) -> String {
        let found = self.panel_numbers(cx).into_iter().find_map(|panel| {
            let strip = cx.update(|cx| self.app.read(cx).drawn_strip(panel, cx))?;
            strip.tabs.into_iter().find(|tab| tab.label.text == label).map(|tab| tab.item)
        });
        match found {
            Some(item) => format!("{prefix}-{item}"),
            None => format!("{prefix}-no-tab-labelled {label}"),
        }
    }

    /// Closes the tab under the pointer or the active one by its x.
    pub(crate) fn close_tab(&self, name: &str, cx: &mut TestAppContext) {
        let tab = self.numbered("tab", name, cx);
        self.hover(tab, cx);
        self.frame(cx);
        let close = self.numbered("close", name, cx);
        self.click(close, cx);
    }

    pub(crate) fn select_tab(&self, name: &str, cx: &mut TestAppContext) {
        let tab = self.numbered("tab", name, cx);
        self.click(tab, cx);
    }

    pub(crate) fn keys(&self, keystrokes: &str, cx: &mut TestAppContext) {
        cx.simulate_keystrokes(self.window.into(), keystrokes);
    }

    /// Enter pressed and released: a focused button acts on the release, which `keys` does not send.
    pub(crate) fn press_enter(&self, cx: &mut TestAppContext) {
        self.press_key("enter", cx);
    }

    pub(crate) fn press_key(&self, key: &'static str, cx: &mut TestAppContext) {
        let keystroke = Keystroke::parse(key).unwrap();
        let mut window = VisualTestContext::from_window(self.window.into(), cx);
        window.simulate_event(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        window.simulate_event(KeyUpEvent { keystroke });
        window.run_until_parked();
    }

    /// Types a line made of letters, digits and spaces, then Enter.
    pub(crate) fn run(&self, line: &str, cx: &mut TestAppContext) {
        let keys: Vec<String> = line.chars().map(|c| if c == ' ' { "space".into() } else { c.to_string() }).collect();
        self.keys(&format!("{} enter", keys.join(" ")), cx);
    }

    /// Waits (bounded) for the shell's output; the PTY thread is not under the test scheduler.
    pub(crate) fn wait_for_text(&self, needle: &str, cx: &mut TestAppContext) {
        self.wait_until(&format!("{needle:?} on the terminal"), cx, |this, cx| this.terminal_text(cx).contains(needle));
    }

    /// Waits for a line that is exactly `line`, after a prompt if the output followed one: the output of a program,
    /// not the typed command.
    pub(crate) fn wait_for_line(&self, line: &str, cx: &mut TestAppContext) {
        self.wait_until(&format!("the line {line:?} on the terminal"), cx, |this, cx| {
            this.terminal_text(cx).lines().any(|l| l.trim().trim_start_matches("$ ") == line)
        });
    }

    /// Waits for the shell's output; the PTY thread is not under the test scheduler.
    pub(crate) fn wait_until(
        &self,
        what: &str,
        cx: &mut TestAppContext,
        done: impl FnMut(&Self, &mut TestAppContext) -> bool,
    ) {
        self.wait_within(Duration::from_secs(5), what, cx, done);
    }

    /// Real file events come from another thread: the bound is 2 s.
    pub(crate) fn wait_for_files(
        &self,
        what: &str,
        cx: &mut TestAppContext,
        done: impl FnMut(&Self, &mut TestAppContext) -> bool,
    ) {
        self.wait_within(Duration::from_secs(2), what, cx, done);
    }

    pub(crate) fn drawn_with_focus(&self, cx: &mut TestAppContext) -> bool {
        cx.update_window(self.window.into(), |_, window, cx| self.app.read(cx).drawn_with_focus(window, cx)).unwrap()
    }

    /// `wait_until` with only the draws the window itself asks for, so that a missing one shows.
    pub(crate) fn wait_undrawn(
        &self,
        what: &str,
        cx: &mut TestAppContext,
        mut done: impl FnMut(&Self, &mut TestAppContext) -> bool,
    ) {
        let started = Instant::now();
        loop {
            cx.run_until_parked();
            if done(self, cx) {
                return;
            }
            assert!(started.elapsed() < Duration::from_secs(5), "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    pub(crate) fn wait_within(
        &self,
        bound: Duration,
        what: &str,
        cx: &mut TestAppContext,
        mut done: impl FnMut(&Self, &mut TestAppContext) -> bool,
    ) {
        let started = Instant::now();
        loop {
            cx.run_until_parked();
            self.frame(cx);
            if done(self, cx) {
                return;
            }
            assert!(started.elapsed() < bound, "timed out waiting for {what}: {:?}", self.terminal_text(cx));
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    pub(crate) fn choose(&self, path: &Path, cx: &mut TestAppContext) {
        assert!(cx.did_prompt_for_paths(), "the folder dialog should be open");
        let path = path.to_path_buf();
        cx.simulate_path_prompt_response(move |_| Some(vec![path]));
        cx.run_until_parked();
    }
}

pub(crate) fn dir() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let canonical = dir.path().canonicalize().unwrap();
    (dir, canonical)
}

/// The program of the script `go` started in the active tab writes its pid to `pid<tag>`.
#[cfg(unix)]
pub(crate) fn start_program(app: &Fixture, folder: &Path, tag: &str, cx: &mut TestAppContext) -> u32 {
    app.run(&format!("sh go {tag}"), cx);
    let pid_file = folder.join(format!("pid{tag}"));
    app.wait_until("the program to start", cx, |_, _| {
        std::fs::read_to_string(&pid_file).is_ok_and(|s| s.ends_with('\n'))
    });
    std::fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap()
}

#[cfg(unix)]
pub(crate) fn wait_until_gone(pid: u32, within: Duration) {
    let started = Instant::now();
    while !process_gone(pid) {
        assert!(started.elapsed() < within, "the program {pid} is still there after {:?}", started.elapsed());
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub(crate) const FOREVER: &str = "echo $$ > pid$1\nexec sleep 1000\n";

pub(crate) fn opened(cx: &mut TestAppContext) -> (tempfile::TempDir, Fixture) {
    let (guard, folder) = dir();
    let app = open(cx, Some(&folder));
    (guard, app)
}

/// Absolute helper directory supplied to test descriptor checks; the terminals' host is the built one.
pub(crate) struct Helpers(pub(crate) std::path::PathBuf);

impl LaunchFacts for Helpers {
    fn helper(&self, name: &str) -> PathBuf {
        if Path::new(HOST).file_name() == Some(OsStr::new(name)) {
            return HOST.into();
        }
        ::frame::registry::ExecutableLaunchFacts::injected(&self.0, &[]).helper(name)
    }

    fn runtime(&self) -> Result<PathBuf, contract::RuntimeProblem> {
        test_facts(&[("XDG_RUNTIME_DIR", self.0.join("run").as_os_str())]).runtime()
    }
}

/// A test-only component prerequisite. It needs a regular file with this helper name.
pub(crate) fn need_helper(facts: &dyn contract::LaunchFacts, name: &str) -> Result<(), contract::CannotRun> {
    let path = facts.helper(name);
    if !path.as_os_str().is_empty() && std::fs::metadata(&path).is_ok_and(|metadata| metadata.is_file()) {
        return Ok(());
    }
    Err(contract::CannotRun {
        reason: "its helper is missing".into(),
        fix: "Install the helper, then restart.".into(),
        not_on_this_system: false,
        said_at_start: true,
    })
}
