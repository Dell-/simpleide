//! An image file as a work item: the picture, fitted or zoomed, over a checkerboard that shows where it is transparent.
//! Read-only.
//! `image` is named here only for the frame type `RenderImage` is made of.

use std::cell::Cell;
#[cfg(feature = "test-support")]
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use contract::{TabLook, TabMark, WorkItem};
use editor::disk::{self, Seen, Stamp};
use editor::picture::{self, PictureError, Zoom};
use editor::reload::{self, Place};
use editor::text;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::*;

use crate::documents::{self, Document, SharedPath};
use crate::follow;
use crate::notice_bar::to_the_edges;
use crate::showing::{Showing, Source};
use crate::watch::{Look, Watches};

const SQUARE: f32 = 8.;
/// One notch of the wheel, and one press of a button.
const NOTCH: f32 = 1.25;
const PRESS: f32 = 1.5;
/// A notch in the units of the wheel, and a line of it in those of a touchpad.
const NOTCH_LINES: f32 = 3.;
const LINE: f32 = 20.;

pub(crate) struct Loaded {
    shown: Shown,
    seen: Seen,
}

/// A decoded picture, ready to paint.
struct Shown {
    image: Arc<RenderImage>,
    /// The file's size in pixels, which a very large picture's pixels fall short of.
    size: (u32, u32),
    transparent: bool,
    facts: SharedString,
}

/// Reads and decodes the file. Blocking: the caller runs it on a background executor.
pub(crate) fn load(path: &Path) -> Result<Loaded, PictureError> {
    let (bytes, seen) = picture::read(path)?;
    Ok(Loaded { shown: decode(&bytes)?, seen })
}

fn decode(bytes: &[u8]) -> Result<Shown, PictureError> {
    let picture = picture::decode(bytes)?;
    let mut pixels = picture.rgba;
    let mut transparent = false;
    // The GPU takes BGRA.
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        transparent |= pixel[3] != u8::MAX;
    }
    let (width, height) = picture.pixels;
    let frame = image::RgbaImage::from_raw(width, height, pixels).ok_or(PictureError::Damaged)?;
    Ok(Shown {
        image: Arc::new(RenderImage::new(vec![image::Frame::new(frame)])),
        size: (picture.width, picture.height),
        transparent,
        facts: format!("{} x {} px, {}", picture.width, picture.height, text::size(bytes.len() as u64)).into(),
    })
}

enum Found {
    Gone,
    /// Something that cannot be read now, which says nothing about whether the picture is back.
    Unreadable,
    /// Still the version shown.
    Same,
    /// Other bytes: the picture they give, or why they give none.
    Other(Seen, Result<Shown, PictureError>),
    /// The same bytes under another stamp.
    Restamped(Seen),
}

/// Blocking.
fn look(path: &Path, held: &Seen) -> Found {
    let meta = match reload::place(path) {
        Place::File(meta) => meta,
        Place::Gone => return Found::Gone,
        Place::Unknown => return Found::Unreadable,
    };
    match Stamp::of(&meta).and_then(|now| disk::changed(path, held, &now)) {
        Ok(true) => match picture::read(path) {
            Ok((_, seen)) if seen.hash == held.hash => Found::Restamped(seen),
            Ok((bytes, seen)) => Found::Other(seen, decode(&bytes)),
            Err(_) => Found::Unreadable,
        },
        Ok(false) => Found::Same,
        Err(_) => Found::Unreadable,
    }
}

pub(crate) struct ImageItem {
    document: Document,
    view: Entity<ImageView>,
}

impl ImageItem {
    pub(crate) fn new(document: Document, loaded: Loaded, watches: Rc<Watches>, cx: &mut App) -> Self {
        let view = cx.new(|cx| ImageView::new(document.path.clone(), loaded, document.showing(), watches, cx));
        Self { document, view }
    }
}

impl WorkItem for ImageItem {
    fn title(&self) -> String {
        documents::file_name(&self.document.path.borrow())
    }

    fn view(&self) -> AnyView {
        self.view.clone().into()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.view.read(cx).focus.clone()
    }

    fn tab(&self, cx: &App) -> TabLook {
        let gone = self.view.read(cx).gone;
        let state = if gone { text::DELETED } else { "Image: read-only" };
        TabLook {
            label: self.title(),
            description: self.document.description(),
            mark: Some(if gone { TabMark::Deleted } else { TabMark::ReadOnly }),
            tooltip: (self.document.path.borrow().display().to_string(), Some(state.into())),
            lead: None,
            icon_only: None,
        }
    }
}

/// What the last paint was made from, for the behaviour tests.
#[cfg(feature = "test-support")]
#[derive(Clone)]
pub struct Drawn {
    pub area: Bounds<Pixels>,
    pub picture: Bounds<Pixels>,
    /// The checkerboard's quads with their colour.
    pub squares: Vec<(Bounds<Pixels>, u32)>,
    pub facts: String,
}

pub struct ImageView {
    path: SharedPath,
    shown: Shown,
    seen: Seen,
    /// The file was not at its path at the last look.
    gone: bool,
    /// A look at the disk is in flight; `look_again` asks for one more after it.
    looking: bool,
    look_again: bool,
    showing: Rc<Showing>,
    watches: Rc<Watches>,
    look: Look,
    focus: FocusHandle,
    zoom: Zoom,
    /// Where the picture was drawn last.
    area: Rc<Cell<Bounds<Pixels>>>,
    /// The pointer's last place while it drags the picture.
    drag: Option<Point<Pixels>>,
    _renames: Subscription,
    _release: Subscription,
    #[cfg(feature = "test-support")]
    drawn: Rc<RefCell<Option<Drawn>>>,
    #[cfg(feature = "test-support")]
    texture_dropped: Rc<Cell<bool>>,
}

impl ImageView {
    fn new(
        path: SharedPath,
        loaded: Loaded,
        showing: Rc<Showing>,
        watches: Rc<Watches>,
        cx: &mut Context<Self>,
    ) -> Self {
        let renames = cx.observe_global::<contract::renames::Renames>(|this, cx| {
            let new = documents::renamed(&this.path.borrow(), cx);
            if let Some(new) = new {
                *this.path.borrow_mut() = new;
                // Also moves the watch to the new folder.
                this.look_at_disk(cx);
                cx.notify();
                this.showing.moved(cx);
            }
        });
        let look = follow::start(&watches, &path.borrow(), Self::look_at_disk, cx);
        let item = cx.entity_id();
        // The window keeps a texture per image until told to drop it.
        let release = cx.on_release(move |this, cx| {
            this.watches.unwatch(item);
            this.showing.gone(item, cx);
            cx.drop_image(this.shown.image.clone(), None);
            #[cfg(feature = "test-support")]
            this.texture_dropped.set(true);
        });
        let mut this = Self {
            path,
            shown: loaded.shown,
            seen: loaded.seen,
            gone: false,
            looking: false,
            look_again: false,
            showing,
            watches,
            look,
            focus: cx.focus_handle(),
            zoom: Zoom::default(),
            area: Rc::default(),
            drag: None,
            _renames: renames,
            _release: release,
            #[cfg(feature = "test-support")]
            drawn: Rc::default(),
            #[cfg(feature = "test-support")]
            texture_dropped: Rc::default(),
        };
        // As for a text: the file may have changed since it was read.
        this.look_at_disk(cx);
        this
    }

    pub(crate) fn path(&self) -> PathBuf {
        self.path.borrow().clone()
    }

    /// Reads what is at the path off the UI thread and follows it. A file that gives no picture leaves the old one.
    fn look_at_disk(&mut self, cx: &mut Context<Self>) {
        if self.looking {
            self.look_again = true;
            return;
        }
        self.looking = true;
        self.look_again = false;
        let (path, held) = (self.path.borrow().clone(), self.seen.clone());
        cx.spawn(async move |this, cx| {
            let target = path.clone();
            let (found, folder) =
                cx.background_spawn(async move { (look(&target, &held), follow::nearest_folder(&target)) }).await;
            let _ = this.update(cx, |this, cx| {
                this.looking = false;
                // A rename meanwhile makes the answer old.
                if *this.path.borrow() != path {
                    this.look_again = true;
                } else {
                    if let Some(folder) = folder {
                        this.watches.watch(cx.entity_id(), &folder, this.look.clone(), cx);
                    }
                    this.take_over(found, cx);
                }
                if this.look_again {
                    this.look_at_disk(cx);
                }
            });
        })
        .detach();
    }

    fn take_over(&mut self, found: Found, cx: &mut Context<Self>) {
        let gone = matches!(found, Found::Gone);
        if self.gone != gone && !matches!(found, Found::Unreadable) {
            self.gone = gone;
            cx.notify();
        }
        match found {
            Found::Gone | Found::Unreadable | Found::Same => {}
            Found::Restamped(seen) => self.seen = seen,
            Found::Other(seen, shown) => {
                self.seen = seen;
                match shown {
                    Ok(shown) => {
                        cx.drop_image(std::mem::replace(&mut self.shown, shown).image, None);
                        cx.notify();
                    }
                    Err(error) => log::warn!("{} is not shown anew: {error:?}", self.path.borrow().display()),
                }
            }
        }
    }

    fn room(&self) -> (f32, f32) {
        let area = self.area.get().size;
        (area.width.into(), area.height.into())
    }

    fn scale(&self) -> f32 {
        self.zoom.scale(self.shown.size, self.room())
    }

    /// To `scale`, around the place in the window, else around the middle.
    fn zoom_to(&mut self, scale: f32, around: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let area = self.area.get();
        let at = around.unwrap_or(area.center()) - area.origin;
        self.zoom = self.zoom.to(scale, (at.x.into(), at.y.into()), self.shown.size, self.room());
        cx.notify();
    }

    fn fit(&mut self, cx: &mut Context<Self>) {
        self.zoom = Zoom::default();
        cx.notify();
    }

    fn on_scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let lines = match event.delta {
            ScrollDelta::Lines(delta) => delta.y,
            ScrollDelta::Pixels(delta) => f32::from(delta.y) / LINE,
        };
        self.zoom_to(self.scale() * NOTCH.powf(lines / NOTCH_LINES), Some(event.position), cx);
    }

    /// A double click changes between the fitted picture and its own size.
    fn on_press(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.drag = Some(event.position);
        if event.click_count != 2 {
            return;
        }
        if self.zoom == Zoom::default() {
            self.zoom_to(1., Some(event.position), cx);
        } else {
            self.fit(cx);
        }
    }

    fn on_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
        }
        let Some(from) = self.drag else { return };
        let by = event.position - from;
        self.drag = Some(event.position);
        self.zoom = self.zoom.moved((by.x.into(), by.y.into()), self.shown.size, self.room());
        cx.notify();
    }

    fn controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let button = |id, label, tooltip| Button::new(id).ghost().h(px(20.)).px(px(6.)).label(label).tooltip(tooltip);
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(
                button("image-zoom-out", "\u{2212}", "Zoom out")
                    .on_click(cx.listener(|this, _, _, cx| this.zoom_to(this.scale() / PRESS, None, cx))),
            )
            .child(div().w(px(44.)).text_center().child(format!("{:.0}%", self.scale() * 100.)))
            .child(
                button("image-zoom-in", "+", "Zoom in")
                    .on_click(cx.listener(|this, _, _, cx| this.zoom_to(this.scale() * PRESS, None, cx))),
            )
            .child(button("image-fit", "Fit", "Fit in the tab").on_click(cx.listener(|this, _, _, cx| this.fit(cx))))
            .child(
                button("image-own-size", "100%", "The image's own size")
                    .on_click(cx.listener(|this, _, _, cx| this.zoom_to(1., None, cx))),
            )
    }

    #[cfg(feature = "test-support")]
    pub fn drawn(&self) -> Option<Drawn> {
        self.drawn.borrow().clone()
    }

    #[cfg(feature = "test-support")]
    pub fn image(&self) -> std::sync::Weak<RenderImage> {
        Arc::downgrade(&self.shown.image)
    }

    /// Set when the window was told to drop the picture's texture; it outlives the view.
    #[cfg(feature = "test-support")]
    pub fn texture_dropped(&self) -> Rc<Cell<bool>> {
        self.texture_dropped.clone()
    }
}

impl Render for ImageView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.showing.drawn(Source::Image(cx.weak_entity()), &self.focus, window, cx);
        let (image, size_px, transparent) = (self.shown.image.clone(), self.shown.size, self.shown.transparent);
        let (zoom, last_area, view) = (self.zoom, self.area.clone(), cx.weak_entity());
        #[cfg(feature = "test-support")]
        let (record, facts) = (self.drawn.clone(), self.shown.facts.to_string());
        let paint = move |area: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            if last_area.replace(area).size != area.size {
                // The scale of a fitted picture is known only now.
                window.on_next_frame(move |_, cx| drop(view.update(cx, |_, cx| cx.notify())));
            }
            let (x, y, width, height) = zoom.place(size_px, (area.size.width.into(), area.size.height.into()));
            let rect = Bounds::new(area.origin + point(px(x), px(y)), size(px(width), px(height)));
            // An opaque picture hides the checkerboard: a large one would cost thousands of unseen quads a frame.
            let squares = if transparent { checkerboard(rect, area) } else { Vec::new() };
            window.with_content_mask(Some(ContentMask { bounds: area }), |window| {
                for (square, colour) in &squares {
                    window.paint_quad(fill(*square, rgb(*colour)));
                }
                if let Err(error) = window.paint_image(rect, rect, Corners::default(), image, 0, false) {
                    log::warn!("the picture cannot be drawn: {error:#}");
                }
            });
            #[cfg(feature = "test-support")]
            record.replace(Some(Drawn { area, picture: rect, squares, facts }));
        };
        let column = to_the_edges(div().flex().flex_col().flex_1().min_h_0())
            .child(
                div()
                    .id("image-area")
                    .flex_1()
                    .min_h_0()
                    .on_scroll(cx.listener(Self::on_scroll))
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::on_press))
                    .on_mouse_move(cx.listener(Self::on_move))
                    .child(canvas(|_, _, _| (), paint).size_full()),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_between()
                    .items_center()
                    .px(px(12.))
                    .py(px(4.))
                    .text_size(px(12.))
                    .text_color(rgb(theme::FG_MUTED))
                    .child(self.controls(cx))
                    .child(self.shown.facts.clone()),
            );
        div().id("image-item").track_focus(&self.focus).size_full().flex().flex_col().child(column)
    }
}

/// The checkerboard over what `area` shows of `rect`: a dark ground, then the light squares, cut at its edges.
fn checkerboard(rect: Bounds<Pixels>, area: Bounds<Pixels>) -> Vec<(Bounds<Pixels>, u32)> {
    let seen = rect.intersect(&area);
    let squares = |from: Pixels, to: Pixels, start: Pixels| {
        (f32::from(from - start) / SQUARE).floor() as u32..(f32::from(to - start) / SQUARE).ceil() as u32
    };
    let columns = squares(seen.left(), seen.right(), rect.left());
    let light = squares(seen.top(), seen.bottom(), rect.top())
        .flat_map(|row| columns.clone().filter(move |column| (row + column) % 2 == 1).map(move |column| (column, row)))
        .map(|(column, row)| {
            let corner = point(px(column as f32 * SQUARE), px(row as f32 * SQUARE));
            (Bounds::new(rect.origin + corner, size(px(SQUARE), px(SQUARE))).intersect(&seen), theme::CHECKER_LIGHT)
        });
    std::iter::once((seen, theme::CHECKER_DARK)).chain(light).collect()
}
