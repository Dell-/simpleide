//! The frame: the window, the work area, the registry of the started components; the only crate with the app's GPUI
//! code besides the components' own views.
#![allow(clippy::result_large_err, reason = "a `Notice` is the error of a rare failure path")]

mod assets;
pub mod choices;
mod kind_strip;
mod kinds;
mod notices_view;
mod os;
mod project_list;
mod question_view;
mod recent;
pub mod registry;
mod saved_choices;
mod route;
mod settings;
mod shortcuts;
mod window;
mod work_area;

use contract::points::Shortcuts;
use contract::Component;
use gpui_kit::component::TitleBar;
use gpui_kit::*;

use registry::{ExecutableLaunchFacts, Launch};
use window::{AppWindow, WindowSetup};

/// What only the behaviour tests read: the window's queries, their row types and pure helpers. A normal build
/// has none of it.
#[cfg(feature = "test-support")]
pub mod test_support {
    pub use crate::assets::AppAssets;
    pub use crate::kind_strip::{IconClick, arrow_target, badge_label, icon_click, reacts};
    pub use crate::recent::{CheckFolder, ListRead, LocalTime, Origin, ProjectsSetup, civil_time};
    pub use crate::window::{
        AppWindow, DrawnLine, DrawnNotice, DrawnProject, SideSettled, OpenProjectButton, ShownNotice, ShownPopup,
        ShownProject, StartInstance, WindowSetup,
    };
    pub use crate::question_view::Answerer;
    pub use crate::route::route;
    pub use crate::settings::test_support::{
        bottom_line, component_lines, component_switches, fail, key_caps, key_words, open_row_disabled, open_row_focus, open_row_lines, open_settings, restart_button,
        reset_question, settings_controls, settings_focus, settings_lines, settings_side, switch_question,
    };
    pub use crate::shortcuts::test_support::{
        ShortcutsSeen, change_shortcuts, set_keyboard_layout, set_shortcut_levels, shortcut_faults, shortcut_keys,
        shortcut_sections, shortcut_undo, shortcuts_left_out, watch_shortcuts,
    };
    pub use crate::work_area::{
        ClosingCheckLimit, DrawnAction, DrawnRect, DrawnSlot, DrawnStrip, DrawnTab, DrawnText, ListRow, PanelSummary,
    };
    pub use theme::keyboard_input;

    pub fn hang_saved_choices(cx: &mut gpui_kit::App) {
        crate::saved_choices::SavedChoices::shared(cx).update(cx, |saved, cx| saved.hang(cx));
    }

    /// The theme and key bindings; `probe` is the file the timing stamps go to.
    pub fn init_with_probe(
        cx: &mut gpui_kit::App,
        probe: Option<std::path::PathBuf>,
        components: &[contract::Component],
        choices: &component_set::Choices,
        facts: crate::registry::ExecutableLaunchFacts,
    ) {
        contract::probe::install(probe, cx);
        let launch = crate::registry::Launch::prepare(components, choices, std::sync::Arc::new(facts));
        crate::init(cx, launch.ok(), workbench::shortcuts::System::HERE);
    }

    /// Run process setup from the same launch used by the windows.
    pub fn init_prepared(cx: &mut gpui_kit::App, probe: Option<std::path::PathBuf>, launch: &crate::registry::Launch) {
        contract::probe::install(probe, cx);
        crate::init(cx, Some(launch.clone()), workbench::shortcuts::System::HERE);
    }

    /// `init_prepared` as `system` binds its keys.
    pub fn init_on(cx: &mut gpui_kit::App, launch: &crate::registry::Launch, system: workbench::shortcuts::System) {
        contract::probe::install(None, cx);
        crate::init(cx, Some(launch.clone()), system);
    }

    /// Where the window opens for a restart request.
    pub fn start_bounds(request: Option<&update::RestartRequest>, cx: &gpui_kit::App) -> gpui_kit::WindowBounds {
        crate::start_bounds(request, cx)
    }
}

use std::rc::Rc;
use std::sync::Arc;

use workbench::places::Places;
use workbench::shortcuts::System;

/// The theme and the key bindings.
fn init(cx: &mut App, launch: Option<Launch>, system: System) {
    shortcuts::clear(cx);
    theme::init(cx);
    let registry = launch.map(|launch| {
        cx.set_global(launch);
        cx.global::<Launch>().start()
    });
    // After every other binding: the rows replace some of them.
    shortcuts::install(registry.as_ref().map_or(&[], |registry| registry.of::<Shortcuts>()), system, cx);
}

/// Where the window opens: the usual size, or the size and maximised state `Restart` gave this process.
fn start_bounds(request: Option<&update::RestartRequest>, cx: &App) -> WindowBounds {
    let usual = (1280., 800.);
    let (width, height) = request.and_then(|request| request.size).unwrap_or(usual);
    let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
    match request {
        Some(request) if request.maximized => WindowBounds::Maximized(bounds),
        _ => WindowBounds::Windowed(bounds),
    }
}

/// The only reader of the real environment for the per-user places. The list is read here, before the window
/// opens, only when the window starts without a folder; a restart file means the app opens the folder.
fn projects_setup(restarted: bool, read_list: bool) -> recent::ProjectsSetup {
    let env = |name: &str| std::env::var_os(name);
    let places = Places::prepare_app_home(&env).inspect_err(|error| log::warn!("{error}")).ok().map(|home| Places::at(&home));
    if let (Some(places), Some(old)) = (&places, Places::from_env(&env))
        && let Err(error) = workbench::recent::adopt(places, &old)
    {
        log::warn!("cannot take over the older list of projects: {error}");
    }
    let list_read_in_run = places
        .as_ref()
        .filter(|_| read_list)
        .map(|places| workbench::recent::load(&workbench::recent::list_file(places)));
    let origin = if restarted { recent::Origin::ByApp } else { recent::Origin::ByUser };
    recent::ProjectsSetup { places, origin, list_read_in_run, ..recent::ProjectsSetup::none() }
}

/// Opens the window with the `components` that the user's components file leaves on; `folder_arg` is the command-line
/// path.
pub fn run(
    components: &'static [Component],
    folder_arg: Option<std::ffi::OsString>, restart_file: Option<std::path::PathBuf>,
) {
    let launch_start = std::time::Instant::now();
    // A file goes to the window that has its project open; a second window of the project would not help the user.
    if let Some(arg) = &folder_arg
        && std::path::Path::new(arg).is_file()
        && let Ok(home) = Places::prepare_app_home(&|name| std::env::var_os(name))
        && window::hand_over(&home, arg)
    {
        return;
    }
    // Read before GPUI starts; the file stays until the first frame is drawn. An unreadable file is no reason
    // not to open a window.
    let request = restart_file.as_deref().and_then(|file| {
        update::RestartRequest::read(file).inspect_err(|error| log::warn!("{}: {error}", file.display())).ok()
    });
    // Before anything is started: a program that got it would hold what it carries for as long as it lives.
    let input = request.as_ref().filter(|request| request.record.is_some()).and_then(|_| {
        let taken = local_link::os::take_standard_input();
        taken.inspect_err(|error| log::warn!("the standard input stays as it came: {error}")).ok().flatten()
    });
    let record = request
        .as_ref()
        .and_then(|request| request.record.as_deref())
        .zip(folder_arg.as_deref())
        .and_then(|(name, folder)| {
            let records = workbench::private_file::kind_folder(&|variable| std::env::var_os(variable), "windows");
            window::read_record(records, name, folder)
        });
    let projects = projects_setup(restart_file.is_some(), folder_arg.is_none());
    let copy = update::RunningCopy::of_process().clone();
    let own_exe = Some(copy.program().to_path_buf()).filter(|program| !program.as_os_str().is_empty());
    let prepare_start = std::time::Instant::now();
    let launch = Launch::from_file(components, Arc::new(ExecutableLaunchFacts::capture(own_exe.as_deref())))
        .expect("the composition list passes its check");
    let prepare_time = prepare_start.elapsed();
    let own_exe = own_exe.unwrap_or_default();
    let setup = WindowSetup { own_version: env!("CARGO_PKG_VERSION").to_string(), restart_file, record, input, copy, step_limit: update::STEP_LIMIT };
    gpui_kit::application().with_assets(assets::AppAssets).run(move |cx| {
        let probe = std::env::var_os("SIMPLE_IDE_PROBE").map(Into::into);
        let gpui_start = contract::probe::install(probe, cx);
        contract::probe::record("before_gpui_probe", gpui_start.duration_since(launch_start), cx);
        contract::probe::record("launch_prepare", prepare_time, cx);
        init(cx, Some(launch), workbench::shortcuts::System::HERE);
        let options = WindowOptions {
            window_bounds: Some(start_bounds(request.as_ref(), cx)),
            // Matches StartupWMClass in the desktop entry (tools/install/linux.sh), so the dock groups the window.
            app_id: Some("simple-ide".into()),
            icon: os::window_icon(),
            ..TitleBar::window_options()
        };
        gpui_kit::open_window(options, cx, move |window, cx| {
            let own_exe = own_exe.clone();
            let start_instance = Rc::new(move |folder: &std::path::Path| os::start_instance(&own_exe, folder));
            cx.new(|cx| AppWindow::from_prepared_launch(folder_arg, start_instance, setup, projects, window, cx))
        })
        .detach();
        cx.on_window_closed(|cx, _| cx.quit()).detach();
    });
}
