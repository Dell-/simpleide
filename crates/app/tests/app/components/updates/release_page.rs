//! The update pill of a copy that cannot update itself (macOS, Windows): it leads to the page of the new release.
//! Linux only like the popover's helpers; the window behaves by its setup, not by the system.
#![cfg(target_os = "linux")]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use super::update_pill::{open_in, v};
use super::*;
use update::Release;

fn release(version: &str) -> Release {
    Release {
        version: v(version),
        commit: Some("0123456789abcdef".into()),
        published: Some("2026-12-11 14:05".into()),
        notes: vec!["A note.".into()],
    }
}

/// What the window is told when it asks, and how often it asked.
#[derive(Default)]
struct Site {
    latest: Mutex<Option<Release>>,
    asked: AtomicUsize,
}

impl Site {
    fn publish(&self, version: &str) {
        *self.latest.lock().unwrap() = Some(release(version));
    }
}

/// A window of 0.3.0 without an install, which asks `site`.
fn asking(cx: &mut TestAppContext, site: &Arc<Site>) -> (tempfile::TempDir, Fixture) {
    asking_as(false, cx, site)
}

fn asking_as(homebrew: bool, cx: &mut TestAppContext, site: &Arc<Site>) -> (tempfile::TempDir, Fixture) {
    let (guard, folder) = dir();
    let asked = site.clone();
    let latest: updates_component::LatestRelease = Arc::new(move || {
        let latest = asked.latest.lock().unwrap().clone();
        asked.asked.fetch_add(1, Ordering::SeqCst);
        latest
    });
    let updates = UpdateSetup { latest: Some(latest), homebrew, own_version: v("0.3.0"), ..no_updates() };
    let app = open_in(cx, size(px(1280.), px(800.)), &folder, updates);
    (guard, app)
}

fn asked(app: &Fixture, site: &Site, times: usize, cx: &mut TestAppContext) {
    app.wait_until("the window to ask", cx, |_, _| site.asked.load(Ordering::SeqCst) == times);
    app.quiet(Duration::from_millis(50), cx);
}

// Breaks (bug): a dead pill; Install Update where nothing can be installed; the page of another version.
#[gpui_kit::test]
fn a_newer_release_shows_the_pill_and_its_button_opens_the_page_of_that_release(cx: &mut TestAppContext) {
    let site = Arc::new(Site::default());
    site.publish("0.4.0");
    let (_f, app) = asking(cx, &site);
    app.wait_for_pill("Update to 0.4.0", cx);
    assert!(app.notices(cx).is_empty(), "nothing pops up");
    assert_eq!(cx.opened_url(), None, "and no page opens by itself");

    app.click("update-pill", cx);
    let lines = [
        "Update to 0.4.0?",
        "You have 0.3.0. Published 2026-12-11 14:05, commit 0123456.",
        "What changed",
        "A note.",
        "simple-ide cannot replace itself in the folder it runs from. Download 0.4.0 from its page, close simple-ide and put \
         the new program in the place of the old one.",
    ];
    assert_eq!(app.popover(cx).unwrap(), lines);
    assert_eq!(app.popover_buttons(cx), [("Open Release Page".to_string(), true), ("Cancel".to_string(), true)]);

    app.click("update-page", cx);
    assert_eq!(cx.opened_url().as_deref(), Some("https://github.com/Dell-/simpleide/releases/tag/v0.4.0"));
    assert_eq!(app.popover(cx), None);
    assert_eq!(app.pill(cx).as_deref(), Some("Update to 0.4.0"), "the pill stays until the new version runs");
}

// Breaks (bug): a pill for the version that runs; a window that asks only at its start.
#[gpui_kit::test]
fn the_window_asks_again_every_hour_and_offers_nothing_that_is_not_newer(cx: &mut TestAppContext) {
    let site = Arc::new(Site::default());
    let (_f, app) = asking(cx, &site);
    asked(&app, &site, 1, cx);
    assert_eq!(app.pill(cx), None, "no answer");
    site.publish("0.3.0");
    cx.executor().advance_clock(Duration::from_secs(60 * 60));
    asked(&app, &site, 2, cx);
    assert_eq!(app.pill(cx), None, "the version that runs");
    site.publish("0.3.1");
    cx.executor().advance_clock(Duration::from_secs(60 * 60));
    app.wait_for_pill("Update to 0.3.1", cx);
    *site.latest.lock().unwrap() = None;
    cx.executor().advance_clock(Duration::from_secs(60 * 60));
    asked(&app, &site, 4, cx);
    assert_eq!(app.pill(cx).as_deref(), Some("Update to 0.3.1"), "no answer takes nothing back");
}

// Breaks (bug): an open popover that offers the page of a release that is no longer the newest.
#[gpui_kit::test]
fn a_newer_release_closes_the_open_popover_and_the_pill_names_it(cx: &mut TestAppContext) {
    let site = Arc::new(Site::default());
    site.publish("0.4.0");
    let (_f, app) = asking(cx, &site);
    app.wait_for_pill("Update to 0.4.0", cx);
    app.click("update-pill", cx);
    assert!(app.popover(cx).is_some());
    site.publish("0.4.1");
    cx.executor().advance_clock(Duration::from_secs(60 * 60));
    app.wait_for_pill("Update to 0.4.1", cx);
    assert_eq!(app.popover(cx), None);
}

// Breaks (bug): a copy from Homebrew sends the user to a download that Homebrew then knows nothing of.
#[gpui_kit::test]
fn a_copy_that_homebrew_installed_names_its_command_and_opens_no_page(cx: &mut TestAppContext) {
    let site = Arc::new(Site::default());
    site.publish("0.4.0");
    let (_f, app) = asking_as(true, cx, &site);
    app.wait_for_pill("Update to 0.4.0", cx);
    app.click("update-pill", cx);
    let lines = app.popover(cx).unwrap();
    assert!(lines.last().unwrap().contains("Run brew upgrade dell-/tap/simple-ide in a terminal"), "{lines:?}");
    assert_eq!(app.popover_buttons(cx), [("Cancel".to_string(), true)]);
    assert_eq!(app.popover_focus(cx).as_deref(), Some("Cancel"));

    app.click("update-cancel", cx);
    assert_eq!(cx.opened_url(), None);
    assert_eq!(app.popover(cx), None);
}
