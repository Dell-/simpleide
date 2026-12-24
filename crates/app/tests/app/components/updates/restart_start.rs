//! A process started by Restart: it opens at the restart file's size and removes the file after its
//! first frame.

use super::*;
use gpui_kit::WindowBounds;
use ::frame::test_support::start_bounds;
use update::RestartRequest;

fn bounds_for(request: Option<RestartRequest>, cx: &mut TestAppContext) -> WindowBounds {
    cx.update(|cx| start_bounds(request.as_ref(), cx))
}

#[gpui_kit::test]
fn a_restart_request_gives_the_window_its_size_and_its_maximised_state(cx: &mut TestAppContext) {
    let size_of = |bounds: &WindowBounds| match bounds {
        WindowBounds::Windowed(b) | WindowBounds::Maximized(b) => (f32::from(b.size.width), f32::from(b.size.height)),
        WindowBounds::Fullscreen(b) => (f32::from(b.size.width), f32::from(b.size.height)),
    };
    let normal = bounds_for(Some(RestartRequest { size: Some((1000., 700.)), maximized: false }), cx);
    assert!(matches!(normal, WindowBounds::Windowed(_)), "{normal:?}");
    assert_eq!(size_of(&normal), (1000., 700.));
    let maximised = bounds_for(Some(RestartRequest { size: Some((900., 600.)), maximized: true }), cx);
    assert!(matches!(maximised, WindowBounds::Maximized(_)), "{maximised:?}");
    assert_eq!(size_of(&maximised), (900., 600.), "the size it returns to");
}

#[gpui_kit::test]
fn without_a_restart_request_or_a_size_the_window_opens_at_the_usual_size(cx: &mut TestAppContext) {
    for request in [None, Some(RestartRequest { size: None, maximized: false })] {
        let bounds = bounds_for(request, cx);
        let WindowBounds::Windowed(b) = bounds else { panic!("{bounds:?}") };
        assert_eq!((f32::from(b.size.width), f32::from(b.size.height)), (1280., 800.));
    }
}

#[gpui_kit::test]
fn the_restart_file_is_removed_after_the_first_frame(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let file = folder.join("restart-file");
    RestartRequest { size: Some((800., 600.)), maximized: false }.write(&file).unwrap();
    let mut updates = no_updates();
    updates.restart_file = Some(file.clone());
    let app = open_updating(cx, size(px(800.), px(600.)), Some(&folder), "/bin/sh", None, updates);
    app.wait_until("the restart file to be removed", cx, |_, _| !file.exists());
}
