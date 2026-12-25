//! The Updates component: the pill and popover at the title bar, the install steps, the install-folder watch
//! and the reader of the restart rows. Only `COMPONENT` is public, apart from the read-only queries the behaviour tests
//! use.

mod view;

use std::cell::RefCell;
use std::path::PathBuf;
#[cfg(not(feature = "test-support"))]
use std::sync::Once;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use contract::points::TitleBarElement;
use contract::{Component, Contributes, Notice, Point, Ports, Start, Tone, WindowParts, WindowRestart};
use gpui_kit::component::IconName;
use gpui_kit::{AnyView, App, AppContext as _, Entity};
use update::text::Message;
use update::{Install, Release, Version};

use view::UpdateView;

/// Asks for the newest release; it may take minutes.
pub type LatestRelease = Arc<dyn Fn() -> Option<Release> + Send + Sync>;

/// What Updates owns of the process: the install, its own version and program, the time a step gets (10 s).
/// Production builds it inside the component when the element is made; a test chooses it with `test_support::use_setup`.
#[derive(Clone)]
pub struct UpdateSetup {
    pub install: Option<Install>,
    /// Where this copy installs nothing: how a window learns of a new release. `None`: it does not ask.
    pub latest: Option<LatestRelease>,
    /// Homebrew installed this copy, so its command replaces it.
    pub homebrew: bool,
    pub own_version: Version,
    pub own_exe: PathBuf,
    pub step_limit: Duration,
}

impl UpdateSetup {
    /// The process's own: the install it is updated in, this build's version and the running program, taken once because
    /// after an update the system names the running file differently.
    fn of_process() -> Self {
        static OWN: OnceLock<(PathBuf, Option<Install>)> = OnceLock::new();
        // Without an install script to tell them apart, a debug build is a developer's: it neither installs nor asks.
        let developers = !update::has_installer() && cfg!(debug_assertions);
        let (own_exe, install) = OWN.get_or_init(|| {
            let own_exe = std::env::current_exe().unwrap_or_default();
            let install = if developers { None } else { Install::for_program(&own_exe) };
            (own_exe, install)
        });
        Self {
            install: install.clone(),
            latest: (!update::has_installer() && !developers && install.is_none())
                .then(|| Arc::new(|| update::latest_release(update::download_from_github)) as LatestRelease),
            homebrew: !update::has_installer() && update::is_homebrew(own_exe),
            own_version: Version::parse(env!("CARGO_PKG_VERSION")).expect("the workspace version is major.minor.patch"),
            own_exe: own_exe.clone(),
            step_limit: update::STEP_LIMIT,
        }
    }
}

/// The first window of the installed copy starts the process's one check of the GitHub releases: at once, then hourly.
#[cfg(not(feature = "test-support"))]
fn check_releases(setup: &UpdateSetup) {
    static STARTED: Once = Once::new();
    let Some(install) = setup.install.clone().filter(|install| install.is_running_copy(&setup.own_exe)) else { return };
    let own_version = setup.own_version;
    STARTED.call_once(|| {
        let check = move || {
            install.adopt(own_version, std::time::Instant::now() + update::STEP_LIMIT);
            loop {
                update::fetch_release(&install, own_version, update::download_from_github);
                std::thread::sleep(Duration::from_secs(60 * 60));
            }
        };
        let _ = std::thread::Builder::new().name("releases".into()).spawn(check);
    });
}

/// The update view of one window, made on first use (AR-7).
#[derive(Default)]
struct UpdatesWindow {
    view: RefCell<Option<Entity<UpdateView>>>,
}

/// The title-bar element: the pill and, under it, the popover.
fn make_element(parts: &WindowParts, ports: &Ports, restart: WindowRestart, cx: &mut App) -> AnyView {
    #[cfg(feature = "test-support")]
    let setup = test_support::chosen_setup(cx).unwrap_or_else(UpdateSetup::of_process);
    #[cfg(not(feature = "test-support"))]
    let setup = UpdateSetup::of_process();
    #[cfg(not(feature = "test-support"))]
    check_releases(&setup);
    let view = cx.new(|cx| UpdateView::new(setup, restart, ports.notices.clone(), cx));
    *parts.get::<UpdatesWindow>().view.borrow_mut() = Some(view.clone());
    view.into()
}

/// A message of `update::text` as the notice the component posts through the notices port: the same title, detail and
/// path range; the update messages have no path in the detail.
fn notice_of(message: &Message) -> Notice {
    Notice {
        title: message.title.clone(),
        detail: message.detail.clone(),
        path: message.path.clone(),
        detail_path: None,
        tone: Tone::Error,
        actions: Vec::new(),
    }
}

/// The queries and helpers of this component for the behaviour tests.
#[cfg(feature = "test-support")]
pub mod test_support {
    use contract::{Notice, WindowParts};
    use gpui_kit::{App, Global, Window};
    use update::text::Message;

    use crate::UpdateSetup;
    use crate::view::UpdateView;

    struct ChosenSetup(UpdateSetup);

    impl Global for ChosenSetup {}

    /// The setup the Updates component of this `App` starts with instead of the process's own.
    pub fn use_setup(cx: &mut App, setup: UpdateSetup) {
        cx.set_global(ChosenSetup(setup));
    }

    pub(crate) fn chosen_setup(cx: &App) -> Option<UpdateSetup> {
        cx.try_global::<ChosenSetup>().map(|chosen| chosen.0.clone())
    }

    /// A message of `update::text` as the notice the component posts through the notices port.
    pub fn notice_of(message: &Message) -> Notice {
        crate::notice_of(message)
    }

    fn read<T>(parts: &WindowParts, cx: &App, read: impl FnOnce(&UpdateView) -> T) -> Option<T> {
        let view = parts.get::<crate::UpdatesWindow>().view.borrow().clone()?;
        Some(read(view.read(cx)))
    }

    /// The pill's label; none when the window shows no pill.
    pub fn pill(parts: &WindowParts, cx: &App) -> Option<String> {
        read(parts, cx, UpdateView::pill_label).flatten()
    }

    /// Whether the window watches the install folder.
    pub fn watching(parts: &WindowParts, cx: &App) -> bool {
        read(parts, cx, UpdateView::is_watching).unwrap_or(false)
    }

    /// How often the update view was drawn: a quiet window keeps it still.
    pub fn renders(parts: &WindowParts, cx: &App) -> usize {
        read(parts, cx, UpdateView::renders).unwrap_or(0)
    }

    /// The popover's text lines; none while it is closed.
    pub fn popover(parts: &WindowParts, cx: &App) -> Option<Vec<String>> {
        read(parts, cx, UpdateView::popover_lines).flatten()
    }

    /// The popover's buttons, label and whether it is enabled.
    pub fn popover_buttons(parts: &WindowParts, cx: &App) -> Vec<(String, bool)> {
        read(parts, cx, UpdateView::popover_buttons).unwrap_or_default()
    }

    /// The label of the popover's focused button.
    pub fn popover_focus(parts: &WindowParts, window: &Window, cx: &App) -> Option<String> {
        read(parts, cx, |view| view.popover_focus(window)).flatten()
    }

    /// The popover shows the warning icon.
    pub fn popover_warning(parts: &WindowParts, cx: &App) -> bool {
        read(parts, cx, UpdateView::popover_warning).unwrap_or(false)
    }

    /// The pill's opacity: 0.5 while a step runs (disabled).
    pub fn pill_opacity(parts: &WindowParts, cx: &App) -> f32 {
        read(parts, cx, UpdateView::pill_opacity).unwrap_or(1.)
    }

    pub fn pill_focused(parts: &WindowParts, window: &Window, cx: &App) -> bool {
        read(parts, cx, |view| view.pill_focused(window)).unwrap_or(false)
    }

    /// How often the restart rows were read.
    pub fn probe_reads(parts: &WindowParts, cx: &App) -> usize {
        read(parts, cx, UpdateView::probe_reads).unwrap_or(0)
    }
}

/// The descriptor the composition list names.
pub const COMPONENT: Component = Component {
    id: "updates",
    name: "Updates",
    icon: IconName::FolderOpen,
    written_for: 6,
    can_run: None,
    keeps: None,
    requires: &[],
    replaces: None,
    contributes: &[Contributes { point: TitleBarElement::ID, what: "Title bar: the update pill and popover" }],
    start,
};

fn start(start: &mut Start) {
    start.contribute::<TitleBarElement>(make_element);
}
