//! A picture opens in a read-only tab.

use std::sync::Weak;

use editor_component::test_support::{Drawn, ImageView, Step};
use gpui_kit::{
    Bounds, Modifiers, MouseButton, Pixels, RenderImage, ScrollDelta, ScrollEvent, VisualTestContext, point, px,
};

use super::*;

pub(super) fn ppm(folder: &Path, name: &str, w: usize, h: usize) -> PathBuf {
    let path = folder.join(name);
    let mut bytes = format!("P6\n{w} {h}\n255\n").into_bytes();
    bytes.resize(bytes.len() + w * h * 3, 0x80);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// A see-through picture: a 32-bit BMP whose header names an alpha mask.
fn clear_bmp(folder: &Path, name: &str, w: u32, h: u32) -> PathBuf {
    let path = folder.join(name);
    let (head, pixels) = (14 + 108, w * h * 4);
    let mut bytes = b"BM".to_vec();
    let bitfields = 3;
    for word in [head + pixels, 0, head, 108, w, h, 1 | (32 << 16), bitfields, pixels, 0, 0, 0, 0] {
        bytes.extend(word.to_le_bytes());
    }
    for mask in [0x00ff_0000_u32, 0x0000_ff00, 0x0000_00ff, 0xff00_0000] {
        bytes.extend(mask.to_le_bytes());
    }
    bytes.resize(head as usize, 0);
    bytes.resize((head + pixels) as usize, 0x40);
    std::fs::write(&path, bytes).unwrap();
    path
}

impl Fixture {
    fn image_view(&self, cx: &mut TestAppContext) -> Option<Entity<ImageView>> {
        cx.update(|cx| self.app.read(cx).active_view(cx)?.downcast::<ImageView>().ok())
    }

    fn picture(&self, cx: &mut TestAppContext) -> Option<(Drawn, Weak<RenderImage>)> {
        let view = self.image_view(cx)?;
        cx.update(|cx| Some((view.read(cx).drawn()?, view.read(cx).image())))
    }

    fn wait_for_picture(&self, facts: &str, cx: &mut TestAppContext) -> (Drawn, Weak<RenderImage>) {
        self.wait_until(&format!("the picture {facts:?}"), cx, |app, cx| {
            app.picture(cx).is_some_and(|(drawn, _)| drawn.facts == facts)
        });
        self.picture(cx).unwrap()
    }
}

fn within(inner: Bounds<Pixels>, outer: Bounds<Pixels>) -> bool {
    inner.left() >= outer.left()
        && inner.top() >= outer.top()
        && inner.right() <= outer.right() + px(0.01)
        && inner.bottom() <= outer.bottom() + px(0.01)
}

// Breaks (bug): a click on an image shows nothing; no lock; a small picture blown up or off centre; a large one cropped
// or stretched.
#[gpui_kit::test]
fn a_click_on_an_image_opens_a_locked_tab_with_the_picture_fitted(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    ppm(&folder, "logo.ppm", 64, 32);
    ppm(&folder, "photo.ppm", 4000, 3000);
    let app = opened(cx, &folder);
    app.tree_row(app.tree_names(cx).iter().position(|n| n == "logo.ppm").unwrap(), cx);
    let (small, _) = app.wait_for_picture("64 x 32 px, 6 KB", cx);
    assert_eq!(app.tabs(cx), ["logo.ppm"]);
    assert!(app.first_strip(cx).tabs[0].lock.is_some(), "a picture is read-only");
    assert_eq!(small.picture.size, size(px(64.), px(32.)), "never above its own size");
    let off = small.picture.center() - small.area.center();
    assert!(off.x.abs() <= px(1.) && off.y.abs() <= px(1.), "centred: {off:?}");

    app.open_file(folder.join("photo.ppm").to_str().unwrap(), Opening::Keep, cx);
    let (large, _) = app.wait_for_picture("4000 x 3000 px, 34 MB", cx);
    assert!(within(large.picture, large.area), "{:?} in {:?}", large.picture, large.area);
    let (left, _, width, _) = app.panel_rect(app.panels(cx)[0].id, cx);
    let off = large.picture.center().x - px(left + width / 2.);
    assert!(off.abs() <= px(1.), "{off:?} off the panel's centre");
    let (w, h) = (f32::from(large.picture.size.width), f32::from(large.picture.size.height));
    assert!((w * 3. / 4. - h).abs() <= 1., "4:3 kept: {w} x {h}");
}

// Breaks (bug): the wheel or a button does not zoom, a drag does not move the picture, a zoomed one cannot be fitted again, or
// a transparent one pays for squares outside the tab.
#[gpui_kit::test]
fn a_picture_is_zoomed_and_moved(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    clear_bmp(&folder, "clear.bmp", 640, 320);
    let app = opened(cx, &folder);
    app.open_file(folder.join("clear.bmp").to_str().unwrap(), Opening::Keep, cx);
    let (first, _) = app.wait_for_picture("640 x 320 px, 800 KB", cx);
    let now = |cx: &mut TestAppContext| {
        app.frame(cx);
        app.picture(cx).unwrap().0
    };
    let at = first.picture.origin + point(px(10.), px(10.));
    let delta = ScrollDelta::Lines(point(0., 3.));
    let mut window = VisualTestContext::from_window(app.window.into(), cx);
    window.simulate_event(ScrollEvent { position: at, delta, ..Default::default() });
    let wheel = now(cx).picture;
    assert_eq!(wheel.size.width, px(800.));

    app.click("image-own-size", cx);
    assert_eq!(now(cx).picture.size.width, px(640.));
    for _ in 0..6 {
        app.click("image-zoom-in", cx);
    }
    let large = now(cx);
    assert!(large.picture.size.width > px(7000.), "{:?}", large.picture);
    assert!(large.squares.iter().all(|(square, _)| within(*square, large.area)));
    let middle = large.area.center();
    window.simulate_mouse_down(middle, MouseButton::Left, Modifiers::default());
    window.simulate_mouse_move(middle + point(px(30.), px(-20.)), MouseButton::Left, Modifiers::default());
    window.simulate_mouse_up(middle + point(px(30.), px(-20.)), MouseButton::Left, Modifiers::default());
    window.simulate_mouse_move(middle, None, Modifiers::default());
    let by = now(cx).picture.origin - large.picture.origin;
    assert!((by.x - px(30.)).abs() < px(0.1) && (by.y + px(20.)).abs() < px(0.1), "{by:?}");

    app.click("image-zoom-out", cx);
    assert!(now(cx).picture.size.width < large.picture.size.width);
    app.click("image-fit", cx);
    assert_eq!(now(cx).picture, first.picture);
}

// Breaks (bug): a transparent picture without its checkerboard, or one over the whole area; a photo that pays for
// squares nobody sees (tens of thousands of quads a frame on a large screen).
#[gpui_kit::test]
fn the_checkerboard_lies_behind_a_transparent_picture_only(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    clear_bmp(&folder, "clear.bmp", 64, 32);
    ppm(&folder, "photo.ppm", 64, 32);
    let app = opened(cx, &folder);
    app.open_file(folder.join("clear.bmp").to_str().unwrap(), Opening::Keep, cx);
    let (clear, _) = app.wait_for_picture("64 x 32 px, 8 KB", cx);
    assert_eq!(clear.squares.len(), 1 + 8 * 4 / 2, "the dark ground and every other square, light");
    for (square, colour) in &clear.squares {
        assert!(within(*square, clear.picture), "{square:?} outside {:?}", clear.picture);
        assert!([theme::CHECKER_DARK, theme::CHECKER_LIGHT].contains(colour), "{colour:#x}");
    }

    app.open_file(folder.join("photo.ppm").to_str().unwrap(), Opening::Keep, cx);
    let (photo, _) = app.wait_for_picture("64 x 32 px, 6 KB", cx);
    assert!(photo.squares.is_empty(), "{}", photo.squares.len());
}

// Breaks (bug): the pixels or the window's texture kept after the close; a second open decoding again or making a second tab.
#[gpui_kit::test]
fn a_picture_is_decoded_once_per_tab_and_freed_when_the_tab_closes(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let path = ppm(&folder, "logo.ppm", 64, 32);
    let app = opened(cx, &folder);
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    let (_, first) = app.wait_for_picture("64 x 32 px, 6 KB", cx);
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    let (_, again) = app.wait_for_picture("64 x 32 px, 6 KB", cx);
    assert!(first.ptr_eq(&again));
    assert_eq!(app.tabs(cx), ["logo.ppm"]);

    let view = app.image_view(cx).unwrap();
    let texture_dropped = cx.update(|cx| view.read(cx).texture_dropped());
    drop(view);
    assert!(!texture_dropped.get());
    app.close_tab("logo.ppm", cx);
    app.wait_until("the pixels to be freed", cx, |_, _| first.upgrade().is_none());
    assert!(texture_dropped.get(), "the window is told to drop the texture");
}

// Breaks (bug): a damaged picture gives an empty tab or nothing at all, or leaves the path unable to open later.
#[gpui_kit::test]
fn a_damaged_picture_gives_a_toast_and_no_tab(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let broken = folder.join("broken.png");
    std::fs::write(&broken, b"\x89PNG\r\n\x1a\nnot a picture").unwrap();
    let app = opened(cx, &folder);
    app.open_file(broken.to_str().unwrap(), Opening::Keep, cx);
    app.wait_until("the toast", cx, |app, cx| !app.notices(cx).is_empty());
    assert_eq!(app.notices(cx), [format!("Cannot open {}: not a readable image.", below_folder(&broken))]);
    assert!(app.tabs(cx).is_empty());

    ppm(&folder, "broken.png", 2, 2);
    app.open_file(broken.to_str().unwrap(), Opening::Keep, cx);
    app.wait_until("the toast for the wrong content", cx, |app, cx| app.notices(cx).len() == 2);
}

// Breaks (bug): a picture saved over by another program stays on screen; a half-written one blanks the tab; the old
// pixels stay in memory.
#[gpui_kit::test]
fn an_open_picture_follows_its_file(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let path = ppm(&folder, "logo.ppm", 64, 32);
    let other = ppm(&folder, "other.ppm", 8, 8);
    let app = opened(cx, &folder);
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    let (_, first) = app.wait_for_picture("64 x 32 px, 6 KB", cx);
    ppm(&folder, "logo.ppm", 32, 16);
    let (_, second) = app.wait_for_picture("32 x 16 px, 2 KB", cx);
    app.wait_until("the old picture to be freed", cx, |_, _| first.upgrade().is_none());

    app.open_file(other.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_picture("8 x 8 px, 203 B", cx);
    std::fs::write(&path, "ten bytes!").unwrap();
    // Written after it: once this one shows, the damaged one has been looked at too.
    ppm(&folder, "other.ppm", 4, 4);
    app.wait_for_picture("4 x 4 px, 59 B", cx);
    app.select_tab("logo.ppm", cx);
    let (_, kept) = app.wait_for_picture("32 x 16 px, 2 KB", cx);
    assert!(kept.ptr_eq(&second), "the old picture stays");
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));

    ppm(&folder, "logo.ppm", 16, 16);
    app.wait_for_picture("16 x 16 px, 781 B", cx);
}

// Breaks (bug): a change made between the read that opens a picture and its tab, in a folder already watched, is seen
// only at the next event there.
#[gpui_kit::test]
fn a_change_between_the_read_and_the_picture_tab_is_shown(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let first = ppm(&folder, "first.ppm", 8, 8);
    let second = ppm(&folder, "second.ppm", 64, 32);
    let app = opened(cx, &folder);
    app.open_file(first.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_picture("8 x 8 px, 203 B", cx);
    let hold = app.hold(Step::Open, cx);
    app.open_file(second.to_str().unwrap(), Opening::Keep, cx);
    app.wait_held(&hold, 1, cx);

    // The batch that carries the write of the second has passed once the first shows the later write.
    ppm(&folder, "second.ppm", 32, 16);
    ppm(&folder, "first.ppm", 4, 4);
    app.wait_for_picture("4 x 4 px, 59 B", cx);
    drop(hold);
    app.wait_for_picture("32 x 16 px, 2 KB", cx);
}

// Breaks (bug): a deleted picture's tab shows no mark, loses the picture, or asks to save on closing; the mark stays
// after the file is back.
#[gpui_kit::test]
fn a_deleted_picture_is_marked_and_closes_without_a_question(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let path = ppm(&folder, "logo.ppm", 64, 32);
    let app = opened(cx, &folder);
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_picture("64 x 32 px, 6 KB", cx);

    std::fs::rename(&path, folder.join("away.bin")).unwrap();
    app.wait_until("the deleted mark", cx, |app, cx| app.first_strip(cx).tabs[0].strike);
    assert!(app.picture(cx).is_some(), "the picture stays");
    assert_eq!(app.first_strip(cx).tabs[0].tooltip.1.as_deref(), Some("Deleted on disk"));
    std::fs::rename(folder.join("away.bin"), &path).unwrap();
    app.wait_until("the mark to go", cx, |app, cx| !app.first_strip(cx).tabs[0].strike);

    std::fs::remove_file(&path).unwrap();
    app.wait_until("the deleted mark", cx, |app, cx| app.first_strip(cx).tabs[0].strike);
    app.close_tab("logo.ppm", cx);
    assert_eq!((app.tab_lines(cx), app.tabs(cx)), (None, Vec::<String>::new()));
}
