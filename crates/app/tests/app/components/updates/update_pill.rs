//! The version in the title and the update pill: each test has its own temporary install
//! folder `D`; a window runs the program `D/simple-ide` (an installed copy) unless a test says it does not.

use super::*;
use gpui_kit::Pixels;
use update::{Install, Manifest, Version};

const OWN: &str = "0.3.0";
/// The limit is 60 characters, measured in the real font. The headless font is wider per character (about 7.2 px
/// against about 5.7 px at 12 px, the pill 136 px against 103 px), so at 640 px a 60-character name still fits the
/// space left of the pill (exactly, at the 12 px gap) and is not cut; 80 characters is the smallest round number that
/// cuts there.
const LONG_NAME: usize = 80;
/// A title of about 1070 px in the headless font at 1280 px: past the centred limit, within the moved-left one.
const MOVING_NAME: usize = 130;

pub(crate) fn v(text: &str) -> Version {
    Version::parse(text).unwrap()
}

/// A temporary `D` with a program in it.
pub(crate) fn installed() -> (tempfile::TempDir, Install) {
    let (guard, dir) = dir();
    std::fs::write(dir.join("simple-ide"), b"the running program").unwrap();
    (guard, Install::at(dir))
}

/// An installed program that reports its version: an install keeps the replaced program as `.previous` only when it
/// answers `--version` with the line of the installed manifest, at its size.
pub(crate) const RUNNING_PROGRAM: &[u8] = b"#!/bin/sh\necho simple-ide 0.3.0\n";

/// Puts that program of `OWN` and its manifest into `D`.
#[cfg(unix)]
pub(crate) fn install_running_program(install: &Install) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(install.binary(), RUNNING_PROGRAM).unwrap();
    std::fs::set_permissions(install.binary(), std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(install.manifest(), manifest(OWN, "simple-ide", RUNNING_PROGRAM.len() as u64)).unwrap();
}

pub(crate) fn manifest(version: &str, binary: &str, size: u64) -> String {
    Manifest {
        version: v(version),
        commit: Some("0123456789abcdef".into()),
        published: Some("2026-12-11 14:05".into()),
        binary: binary.into(),
        size,
        keeps: Vec::new(),
        helpers: Vec::new(),
        notes: vec!["A note.".into()],
    }
    .write()
}

/// A complete build in `D/updates`; the manifest comes last, as `--publish` writes it.
pub(crate) fn publish(install: &Install, version: &str) {
    let name = format!("simple-ide-{version}");
    std::fs::create_dir_all(install.updates()).unwrap();
    let binary = format!("build {version}");
    std::fs::write(install.updates().join(&name), &binary).unwrap();
    std::fs::write(install.updates().join(format!("{name}.manifest")), manifest(version, &name, binary.len() as u64))
        .unwrap();
}

/// The installed manifest, as the installer or another window leaves it.
pub(crate) fn install_version(install: &Install, version: &str) {
    std::fs::write(install.manifest(), manifest(version, "simple-ide", 1)).unwrap();
}

pub(crate) fn setup(install: &Install, own_exe: PathBuf) -> UpdateSetup {
    UpdateSetup {
        install: Some(install.clone()),
        latest: None,
        homebrew: false,
        own_version: v(OWN),
        own_exe,
        restart_file: None,
        step_limit: Duration::from_secs(10),
    }
}

pub(crate) fn open_in(
    cx: &mut TestAppContext,
    window_size: gpui_kit::Size<Pixels>,
    folder: &Path,
    updates: UpdateSetup,
) -> Fixture {
    open_updating(cx, window_size, Some(folder), "/bin/sh", None, updates)
}

/// A window of version 0.3.0 that runs the installed program, in a folder named `proj`.
pub(crate) fn running(cx: &mut TestAppContext, install: &Install) -> (tempfile::TempDir, Fixture) {
    running_with_limit(cx, install, Duration::from_secs(10))
}

/// The same with the time a step gets (the product's is 10 s; a test of the timeout shortens it, the texts stay).
pub(crate) fn running_with_limit(
    cx: &mut TestAppContext,
    install: &Install,
    step_limit: Duration,
) -> (tempfile::TempDir, Fixture) {
    let (guard, parent) = dir();
    let folder = parent.join("proj");
    std::fs::create_dir(&folder).unwrap();
    let updates = UpdateSetup { step_limit, ..setup(install, install.binary()) };
    let app = open_in(cx, size(px(1280.), px(800.)), &folder, updates);
    (guard, app)
}

impl Fixture {
    pub(crate) fn pill(&self, cx: &mut TestAppContext) -> Option<String> {
        cx.update(|cx| updates_component::test_support::pill(self.app.read(cx).parts(), cx))
    }

    pub(crate) fn pill_opacity(&self, cx: &mut TestAppContext) -> f32 {
        cx.update(|cx| updates_component::test_support::pill_opacity(self.app.read(cx).parts(), cx))
    }

    pub(crate) fn watching(&self, cx: &mut TestAppContext) -> bool {
        cx.update(|cx| updates_component::test_support::watching(self.app.read(cx).parts(), cx))
    }

    pub(crate) fn update_renders(&self, cx: &mut TestAppContext) -> usize {
        cx.update(|cx| updates_component::test_support::renders(self.app.read(cx).parts(), cx))
    }

    pub(crate) fn wait_for_pill(&self, label: &str, cx: &mut TestAppContext) {
        self.wait_for_files(&format!("the pill {label:?}"), cx, |this, cx| this.pill(cx).as_deref() == Some(label));
    }

    /// The watch is on: a build written now reaches the window by the watch, not by the first scan.
    pub(crate) fn wait_for_watch(&self, cx: &mut TestAppContext) {
        self.wait_for_files("the watch to start", cx, |this, cx| this.watching(cx));
    }

    /// Time for a change that must show nothing to show something.
    pub(crate) fn quiet(&self, span: Duration, cx: &mut TestAppContext) {
        let started = Instant::now();
        while started.elapsed() < span {
            cx.run_until_parked();
            self.frame(cx);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    pub(crate) fn bounds_in_window(&self, id: &'static str, cx: &mut TestAppContext) -> gpui_kit::Bounds<Pixels> {
        cx.update_window(self.window.into(), |_, window, _| window.find(id).bounds()).unwrap()
    }

    /// Where the window controls begin: the right end of the bar's own area.
    pub(crate) fn controls_left(&self, cx: &mut TestAppContext) -> f32 {
        cx.update_window(self.window.into(), |_, window, _| {
            window.try_find("window-controls").map(|controls| f32::from(controls.bounds().left()))
        })
        .unwrap()
        .expect("the title bar's window controls")
    }
}

pub(crate) fn px_of(pixels: Pixels) -> f32 {
    f32::from(pixels)
}

#[gpui_kit::test]
fn no_build_an_equal_build_or_a_lower_build_shows_no_pill_and_the_title_keeps_the_version(cx: &mut TestAppContext) {
    let (_d, install) = installed();
    let (_f, app) = running(cx, &install);
    app.wait_for_watch(cx);
    assert_eq!(app.pill(cx), None);
    publish(&install, "0.3.0");
    publish(&install, "0.2.9");
    app.quiet(Duration::from_millis(600), cx);
    assert_eq!(app.pill(cx), None);
    assert_eq!(app.title_bar(cx), "proj - simple-ide 0.3.0");
}

#[gpui_kit::test]
fn a_complete_newer_build_written_while_the_window_runs_shows_the_pill_within_two_seconds_and_asks_for_nothing(
    cx: &mut TestAppContext,
) {
    let (_d, install) = installed();
    let (_f, app) = running(cx, &install);
    app.wait_for_watch(cx);
    let focused = app.terminal_focused(cx);
    publish(&install, "0.3.1");
    app.wait_for_pill("Update to 0.3.1", cx);
    assert_eq!(app.terminal_focused(cx), focused, "the focus does not move");
    assert!(app.notices(cx).is_empty(), "nothing pops up");
    assert_eq!(app.title_bar(cx), "proj - simple-ide 0.3.0", "the title keeps this window's version");
}

#[gpui_kit::test]
fn a_build_found_at_start_shows_the_pill_and_the_newest_of_several_wins(cx: &mut TestAppContext) {
    let (_d, install) = installed();
    publish(&install, "0.3.1");
    publish(&install, "0.4.0");
    publish(&install, "0.3.5");
    let (_f, app) = running(cx, &install);
    app.wait_for_pill("Update to 0.4.0", cx);
}

#[gpui_kit::test]
fn a_manifest_without_its_binary_shows_no_pill(cx: &mut TestAppContext) {
    let (_d, install) = installed();
    let (_f, app) = running(cx, &install);
    app.wait_for_watch(cx);
    std::fs::create_dir_all(install.updates()).unwrap();
    std::fs::write(install.updates().join("simple-ide-0.3.1.manifest"), manifest("0.3.1", "simple-ide-0.3.1", 9))
        .unwrap();
    app.quiet(Duration::from_millis(600), cx);
    assert_eq!(app.pill(cx), None);
    assert!(app.notices(cx).is_empty(), "an incomplete build is no unreadable manifest");
}

#[gpui_kit::test]
fn an_installed_manifest_newer_than_the_window_shows_restart_to_update_at_start_and_while_running(
    cx: &mut TestAppContext,
) {
    let (_d, install) = installed();
    install_version(&install, "0.3.2");
    let (_f, app) = running(cx, &install);
    app.wait_for_pill("Restart to Update", cx);
    assert_eq!(app.title_bar(cx), "proj - simple-ide 0.3.0");

    let (_d, install) = installed();
    let (_f, app) = running(cx, &install);
    app.wait_for_watch(cx);
    install_version(&install, "0.3.2");
    app.wait_for_pill("Restart to Update", cx);
}

#[gpui_kit::test]
fn a_newer_build_published_while_restart_waits_moves_the_pill_back_to_update(cx: &mut TestAppContext) {
    let (_d, install) = installed();
    install_version(&install, "0.3.2");
    let (_f, app) = running(cx, &install);
    app.wait_for_pill("Restart to Update", cx);
    publish(&install, "0.3.3");
    app.wait_for_pill("Update to 0.3.3", cx);
}

#[gpui_kit::test]
fn a_dev_copy_never_shows_a_pill_and_starts_no_watch(cx: &mut TestAppContext) {
    let (_d, install) = installed();
    publish(&install, "0.3.1");
    install_version(&install, "0.3.2");
    let (_g, parent) = dir();
    let elsewhere = parent.join("simple-ide");
    std::fs::write(&elsewhere, b"a build from the repository").unwrap();
    let folder = parent.join("proj");
    std::fs::create_dir(&folder).unwrap();
    let app = open_in(cx, size(px(1280.), px(800.)), &folder, setup(&install, elsewhere));
    app.quiet(Duration::from_millis(600), cx);
    assert_eq!(app.pill(cx), None);
    assert!(!app.watching(cx));
    assert_eq!(app.title_bar(cx), "proj - simple-ide 0.3.0", "the version is shown in every state");
}

#[gpui_kit::test]
fn a_window_with_no_install_folder_never_shows_a_pill(cx: &mut TestAppContext) {
    let (_f, app) = opened(cx);
    app.quiet(Duration::from_millis(300), cx);
    assert_eq!(app.pill(cx), None);
    assert!(!app.watching(cx));
}

#[gpui_kit::test]
fn the_pill_sits_at_the_right_end_of_the_bar_and_its_target_is_larger(cx: &mut TestAppContext) {
    let (_d, install) = installed();
    publish(&install, "0.3.1");
    let (_f, app) = running(cx, &install);
    app.wait_for_pill("Update to 0.3.1", cx);
    let pill = app.bounds_in_window("update-pill", cx);
    let target = app.bounds_in_window("update-pill-target", cx);
    assert_eq!(px_of(pill.right()), app.controls_left(cx) - 12.);
    assert_eq!((px_of(pill.top()), px_of(pill.size.height)), (4., 22.));
    assert_eq!(px_of(target.left()), px_of(pill.left()) - 4.);
    assert_eq!(px_of(target.right()), px_of(pill.right()) + 4.);
    assert!(px_of(target.size.height) >= 29., "the target is the bar's full height");
    assert_eq!(px_of(target.top()), 0.);
}

#[gpui_kit::test]
fn a_press_on_the_pill_or_its_target_neither_moves_nor_maximises_the_window(cx: &mut TestAppContext) {
    let (_d, install) = installed();
    publish(&install, "0.3.1");
    let (_f, app) = running(cx, &install);
    app.wait_for_pill("Update to 0.3.1", cx);
    // The test window panics on `zoom_window` and `start_window_move`: reaching either fails the test.
    cx.update_window(app.window.into(), |_, window, cx| {
        window.double_click("update-pill", cx);
        window.double_click("update-pill-target", cx);
        let at = window.find("update-pill").bounds().center();
        window.drag(at, at + point(px(40.), px(10.)), cx);
    })
    .unwrap();
}

#[gpui_kit::test]
fn a_narrow_window_with_a_long_folder_name_keeps_twelve_pixels_cuts_the_folder_and_keeps_the_version_whole(
    cx: &mut TestAppContext,
) {
    let (_d, install) = installed();
    publish(&install, "0.3.1");
    let (_g, parent) = dir();
    let folder = parent.join("f".repeat(LONG_NAME));
    std::fs::create_dir(&folder).unwrap();

    let wide = open_in(cx, size(px(1280.), px(800.)), &folder, setup(&install, install.binary()));
    wide.wait_for_pill("Update to 0.3.1", cx);
    let whole_folder = px_of(wide.bounds_in_window("title-folder", cx).size.width);
    let whole_app = px_of(wide.bounds_in_window("title-app", cx).size.width);

    let narrow = open_in(cx, size(px(640.), px(400.)), &folder, setup(&install, install.binary()));
    narrow.wait_for_pill("Update to 0.3.1", cx);
    let target = narrow.bounds_in_window("update-pill-target", cx);
    let name = narrow.bounds_in_window("title-folder", cx);
    let app_part = narrow.bounds_in_window("title-app", cx);
    assert!(px_of(app_part.right()) <= px_of(target.left()) - 12., "gap of at least 12 px");
    assert!(px_of(name.size.width) < whole_folder, "cut: {name:?} {whole_folder} {app_part:?} {target:?}");
    assert_eq!(px_of(app_part.size.width), whole_app, "the app name and version stay whole");
}

#[gpui_kit::test]
fn a_title_that_fits_stays_centred_and_a_longer_one_moves_left_to_keep_the_gap_without_a_cut(cx: &mut TestAppContext) {
    let (_d, install) = installed();
    publish(&install, "0.3.1");
    let (_f, app) = running(cx, &install);
    app.wait_for_pill("Update to 0.3.1", cx);
    let name = app.bounds_in_window("title-folder", cx);
    let app_part = app.bounds_in_window("title-app", cx);
    let centre = (px_of(name.left()) + px_of(app_part.right())) / 2.;
    let bar = (12. + app.controls_left(cx)) / 2.;
    assert!((centre - bar).abs() <= 1., "centred over the bar's area: {centre} against {bar}");

    // At 1280 px the longest centred title ends 12 px before the target at about 940 px; this one is 1070 px: too
    // long to stay centred, short enough to fit when moved left.
    let (_g, parent) = dir();
    let folder = parent.join("f".repeat(MOVING_NAME));
    std::fs::create_dir(&folder).unwrap();
    let moved = open_in(cx, size(px(1280.), px(800.)), &folder, setup(&install, install.binary()));
    moved.wait_for_pill("Update to 0.3.1", cx);
    let reference = open_in(cx, size(px(2400.), px(800.)), &folder, setup(&install, install.binary()));
    reference.wait_for_pill("Update to 0.3.1", cx);
    let whole = px_of(reference.bounds_in_window("title-folder", cx).size.width);
    let target = moved.bounds_in_window("update-pill-target", cx);
    let name = moved.bounds_in_window("title-folder", cx);
    let app_part = moved.bounds_in_window("title-app", cx);
    assert_eq!(px_of(name.size.width), whole, "the folder name is not cut while moving left is enough");
    assert!(px_of(app_part.right()) <= px_of(target.left()) - 12., "gap of at least 12 px");
    let centre = (px_of(name.left()) + px_of(app_part.right())) / 2.;
    assert!(centre < (12. + moved.controls_left(cx)) / 2. - 1., "the title moved left of the centre");
}

#[gpui_kit::test]
fn a_scan_that_changes_nothing_draws_nothing(cx: &mut TestAppContext) {
    let (_d, install) = installed();
    publish(&install, "0.3.1");
    let (_f, app) = running(cx, &install);
    app.wait_for_pill("Update to 0.3.1", cx);
    app.wait_for_watch(cx);
    app.quiet(Duration::from_millis(400), cx);
    let before = app.update_renders(cx);
    publish(&install, "0.3.0");
    publish(&install, "0.2.0");
    // No frames here: every rendered frame draws the view again.
    for _ in 0..80 {
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(app.pill(cx).as_deref(), Some("Update to 0.3.1"));
    assert_eq!(app.update_renders(cx), before, "equal and lower builds change no state, so no draw");
}

#[gpui_kit::test]
fn an_unreadable_manifest_gives_one_notice_that_an_unrelated_change_does_not_repeat(cx: &mut TestAppContext) {
    let (_d, install) = installed();
    let (_f, app) = running(cx, &install);
    app.wait_for_watch(cx);
    std::fs::create_dir_all(install.updates()).unwrap();
    std::fs::write(install.updates().join("simple-ide-0.3.1.manifest"), "this is not a manifest\n").unwrap();
    app.wait_for_files("the notice", cx, |this, cx| !this.notices(cx).is_empty());
    let titles = app.notices(cx);
    assert_eq!(titles.len(), 1);
    assert!(titles[0].starts_with("Cannot read the update "), "{titles:?}");
    assert_eq!(app.pill(cx), None, "no pill for it");

    cx.update(|cx| app.app.update(cx, |app, cx| app.dismiss_notice(0, cx)));
    publish(&install, "0.3.4");
    app.wait_for_pill("Update to 0.3.4", cx);
    app.quiet(Duration::from_millis(300), cx);
    assert!(app.notices(cx).is_empty(), "the same manifest is reported once");
}

#[gpui_kit::test]
fn a_quiet_second_with_the_watch_on_draws_nothing(cx: &mut TestAppContext) {
    let (_d, install) = installed();
    publish(&install, "0.3.1");
    let (_f, app) = running(cx, &install);
    app.wait_for_pill("Update to 0.3.1", cx);
    app.wait_for_watch(cx);
    app.quiet(Duration::from_millis(400), cx);
    let before = app.update_renders(cx);
    assert!(before > 0, "the pill was drawn");
    std::thread::sleep(Duration::from_millis(1000));
    cx.run_until_parked();
    assert_eq!(app.update_renders(cx), before);
}
