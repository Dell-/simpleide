//! The Editor component: text and image files in work-area tabs. Only `COMPONENT` is public, apart from the read-only
//! queries the behaviour tests use.

mod change_item;
mod diff_view;
mod documents;
mod find_bar;
mod follow;
mod highlighter;
mod hold;
mod image_item;
mod large_item;
mod notice_bar;
mod shortcuts;
mod showing;
mod text_item;
mod text_menu;
mod watch;

use std::path::PathBuf;
use std::rc::Rc;

use contract::points::{FileOpener, FolderOpened, Home, ItemKind, NewItem, PanelSize, Shortcuts, WindowClose};
use contract::{
    AddMode, Component, Contributes, FileRequest, ItemKey, Notice, Opening, Placement, Point, Ports, Start, Tone,
    WindowParts,
};
use editor::browsers::Places;
use editor::disk;
use editor::file::{self, LargeReason, OpenError, Opened};
use editor::picture::PictureError;
use editor::text::{self, Toast};
use editor_points::Changes;
use gpui_kit::{App, AppContext as _, Entity};
use gpui_kit::assets::IconName as Icon;
use gpui_kit::component::IconName;

use documents::{Documents, Wanted, large_setup};
use image_item::{ImageItem, Loaded};
use text_item::keeping::{self, KeptEdits};
use text_item::{TextItem, TextView};

/// The read-only queries of the text view, for the behaviour tests.
#[cfg(feature = "test-support")]
pub mod test_support {
    pub use crate::change_item::ChangeView;
    pub use crate::text_item::DrawnCompare;
    pub use crate::documents::{LargeSetup, live_documents};
    pub use crate::find_bar::{Current, FindStatus, StatusWords, status_words};
    pub use crate::large_item::{DrawnMark, DrawnRow, LargeDrawn, LargeView};
    pub use editor::file::Limits;
    pub use editor::large::{Setup, Source};
    pub use editor::large::scroll::Thumb;
    pub use crate::highlighter::highlight_runs;
    pub use crate::hold::Step;
    pub use crate::hold::test::Hold;
    pub use crate::image_item::{Drawn, ImageView};
    pub use crate::text_item::{TextView, UndoLimit, differs};
    pub use crate::watch::Watches;
}

/// The descriptor the composition list names.
pub const COMPONENT: Component = Component {
    id: "editor",
    name: "Editor",
    icon: IconName::FolderOpen,
    written_for: 13,
    can_run: None,
    keeps: None,
    requires: &[],
    replaces: None,
    contributes: &[
        Contributes { point: ItemKind::ID, what: "Work area: Editor panels" },
        Contributes { point: FileOpener::ID, what: "Opens a file in an Editor tab" },
        Contributes { point: Shortcuts::ID, what: "Settings: the Editor section of the keyboard shortcuts" },
        Contributes { point: FolderOpened::ID, what: "Open folder: unsaved edits come back, an HTML page can open in a browser" },
        Contributes { point: WindowClose::ID, what: "Window close: keeps the unsaved edits" },
    ],
    start,
};

fn start(start: &mut Start) {
    start.contribute::<ItemKind>(ItemKind {
        single_panel: false,
        id: "editor",
        name: "Editor",
        icon: Icon::FileCode,
        least: PanelSize { w: 220., h: 140. },
        opens_with_folder: false,
        home: Home::Above,
        new_item: NewItem::Hint { with_side_view: text::HINT_WITH_SIDE_VIEW, without: text::HINT_WITHOUT_SIDE_VIEW },
        restore: None,
        panel_actions: &[],
    });
    start.contribute::<FileOpener>(FileOpener { kind: "editor", open });
    start.contribute::<Shortcuts>(shortcuts::SHORTCUTS);
    let home = start.facts().app_home().inspect_err(|why| log::warn!("unsaved edits are not kept: {why}")).ok();
    let browsers = Places::new(|name| start.facts().var(name));
    start.contribute::<FolderOpened>(Rc::new(move |_, parts, _, _| {
        let documents = parts.get::<Documents>();
        documents.home().set(home.clone());
        documents.browsers().replace(browsers.clone());
    }));
    start.contribute::<WindowClose>(|limit, parts, cx| parts.get::<Documents>().keep_all(limit, cx));
}

/// A preview request shows the file in the preview tab and leaves the focus in the tree; every
/// other request gives an ordinary tab with the focus.
fn open(request: FileRequest, parts: &WindowParts, ports: Ports, placement: Placement, cx: &mut App) {
    let documents = parts.get::<Documents>();
    documents.showing().listen(parts, &ports);
    let changes = parts.get::<Changes>();
    if let Some(change) = changes.take() {
        return changes.show(change_item::open(change, documents, ports, placement, cx));
    }
    let keep = request.opening != Opening::Preview;
    let at = request.at;
    let number = documents.next_request();
    let known = documents.open_paths();
    let paths: Vec<PathBuf> = known.iter().map(|path| path.borrow().clone()).collect();
    let held = hold::gate(hold::Step::Identity, cx);
    let limits = large_setup(cx).limits;
    cx.spawn(async move |cx| {
        let target = request.path.clone();
        let (identity, current, loads) = cx
            .background_spawn(async move {
                let current: Vec<PathBuf> = paths.iter().map(|path| disk::identity(path)).collect();
                let identity = disk::identity(&target);
                let loads = file::loads_in_its_tab_with(&target, &limits);
                held.await;
                (identity, current, loads)
            })
            .await;
        cx.update(|cx| {
            if !keep && !documents.is_latest(number) {
                return;
            }
            let current: Vec<_> = known.into_iter().zip(current).collect();
            if let Some(key) = documents.find(&identity, &current, |key| placement.exists(key, cx)) {
                placement.show(key, keep, cx);
                if keep {
                    placement.keep(key, cx);
                }
                if let (Some(at), Some(view)) = (at, documents.text_view(key)) {
                    let _ = view.update(cx, |view, cx| view.reveal(at, keep, cx));
                }
                return;
            }
            // With no room there is no tab to wait in; the message comes when the file is read.
            let tab = loads
                .then(|| add_text_tab(request.path.clone(), identity.clone(), &documents, &placement, keep, &ports, cx))
                .flatten();
            if let (Some((_, view)), Some(at)) = (&tab, at) {
                view.update(cx, |view, cx| view.reveal(at, keep, cx));
            }
            let tab = tab.map(|(key, view)| (key, view.downgrade()));
            if documents.want(identity.clone(), Wanted { keep, at, request: number, placement, tab }) {
                read(request.path, identity, documents, ports, cx);
            }
        });
    })
    .detach();
}

fn read(path: PathBuf, identity: PathBuf, documents: Rc<Documents>, ports: Ports, cx: &mut App) {
    let held = hold::gate(hold::Step::Open, cx);
    let limits = large_setup(cx).limits;
    let (home, of) = (documents.home().dir(), identity.clone());
    cx.spawn(async move |cx| {
        let target = path.clone();
        let read = cx
            .background_spawn(async move {
                let opened = match file::open_with(&target, &limits) {
                    // Large by its size alone, so nothing was read that tells a binary.
                    Ok(Opened::Large(LargeReason::Size)) => match file::head_class(&target) {
                        Some(Err(reason)) => Err(OpenError { path: target.clone(), reason }),
                        _ => Ok(Opened::Large(LargeReason::Size)),
                    },
                    opened => opened,
                };
                let picture = matches!(opened, Ok(Opened::Image)).then(|| image_item::load(&target));
                let wrap = matches!(&opened, Ok(Opened::Text { text, .. }) if file::wraps(text));
                let home = home.filter(|_| matches!(opened, Ok(Opened::Text { .. })));
                let kept = home.map(|home| keeping::find(&home, &of));
                let bytes = std::fs::metadata(&target).map_or(0, |meta| meta.len());
                let writable = disk::writable(&target);
                held.await;
                Read { opened, picture, wrap, writable, bytes, kept }
            })
            .await;
        cx.update(|cx| {
            let Some(wanted) = documents.read_ended(&identity) else { return };
            match wanted.tab.clone() {
                Some((key, view)) if wanted.placement.exists(key, cx) => match read {
                    Read { opened: Ok(Opened::Text { text, format, seen }), wrap, writable, kept, .. } => {
                        let loaded = text_item::Loaded { text, format, writable, seen, wrap, kept };
                        let _ = view.update(cx, |view, cx| view.load(loaded, cx));
                    }
                    Read { opened: Ok(Opened::Large(reason)), bytes, .. } => {
                        let _ = view.update(cx, |view, cx| view.load_large(reason, bytes, cx));
                    }
                    // No text: the tab goes, and the read does what it does with no tab.
                    read => {
                        wanted.placement.close(key, cx);
                        place(read, &documents, path, identity, wanted, &ports, cx);
                    }
                },
                // Closed, replaced or its project left meanwhile: nothing is made of the read.
                Some(_) => {}
                None if wanted.keep || documents.is_latest(wanted.request) => {
                    place(read, &documents, path, identity, wanted, &ports, cx);
                }
                None => {}
            }
        });
    })
    .detach();
}

/// What the background read of a file gave.
struct Read {
    opened: Result<Opened, OpenError>,
    /// Set for `Opened::Image` only.
    picture: Option<Result<Loaded, PictureError>>,
    /// Set for a text only.
    wrap: bool,
    writable: bool,
    bytes: u64,
    kept: Option<KeptEdits>,
}

/// Adds a text tab with no text yet; `None` when there is no room.
fn add_text_tab(
    path: PathBuf,
    identity: PathBuf,
    documents: &Rc<Documents>,
    placement: &Placement,
    keep: bool,
    ports: &Ports,
    cx: &mut App,
) -> Option<(ItemKey, Entity<TextView>)> {
    let document = documents.register(path, identity);
    let tab = document.path.clone();
    let item = TextItem::new(document, documents.watches(), ports.clone(), cx);
    let view = item.view.clone();
    let key = placement.add(Box::new(item), AddMode { pinned: false, preview: !keep, focus: keep }, cx).ok()?;
    documents.opened(&tab, key, Some(view.downgrade()));
    let placement = placement.clone();
    // The first edit makes a preview tab an ordinary one.
    // A restored preview is asked for as an ordinary tab and marked afterwards: only the edit settles it.
    let mut kept = false;
    cx.observe(&view, move |view, cx| {
        if !kept && view.read(cx).is_unsaved() {
            kept = true;
            placement.keep(key, cx);
        }
    })
    .detach();
    Some((key, view))
}

/// Makes the file's tab, or posts or logs why there is none.
fn place(
    read: Read,
    documents: &Rc<Documents>,
    path: PathBuf,
    identity: PathBuf,
    Wanted { keep, at, placement, .. }: Wanted,
    ports: &Ports,
    cx: &mut App,
) {
    let shown = path.display().to_string();
    let Read { opened, picture, wrap, writable, bytes, kept } = read;
    match (opened, picture) {
        (Ok(Opened::Text { text, format, seen }), _) => {
            let Some((_, view)) = add_text_tab(path, identity, documents, &placement, keep, ports, cx) else {
                return post(ports, text::no_room(&shown), cx);
            };
            let loaded = text_item::Loaded { text, format, writable, seen, wrap, kept };
            view.update(cx, |view, cx| {
                view.load(loaded, cx);
                if let Some(at) = at {
                    view.reveal(at, keep, cx);
                }
            });
        }
        (Ok(Opened::Image), Some(Ok(picture))) => {
            let document = documents.register(path, identity);
            let tab = document.path.clone();
            let item = ImageItem::new(document, picture, documents.watches(), cx);
            let mode = AddMode { pinned: false, preview: !keep, focus: keep };
            let Ok(key) = placement.add(Box::new(item), mode, cx) else {
                return post(ports, text::no_room(&shown), cx);
            };
            documents.opened(&tab, key, None);
        }
        (Ok(Opened::Image), picture) => {
            log::warn!("{shown} is not shown: {:?}", picture.and_then(Result::err));
            post(ports, text::unreadable_picture(&shown), cx);
        }
        (Ok(Opened::Large(reason)), _) => {
            let Some((_, view)) = add_text_tab(path, identity, documents, &placement, keep, ports, cx) else {
                return post(ports, text::no_room(&shown), cx);
            };
            view.update(cx, |view, cx| {
                view.load_large(reason, bytes, cx);
                if let Some(at) = at {
                    view.reveal(at, keep, cx);
                }
            });
        }
        (Err(error), _) => post(ports, text::cannot_open(&shown, error.reason), cx),
    }
}

pub(crate) fn post(ports: &Ports, toast: Toast, cx: &mut App) {
    ports.notices.post(error_notice(toast), cx);
}

fn error_notice(toast: Toast) -> Notice {
    let Toast { title, path, detail, detail_path } = toast;
    Notice { title, detail, path: Some(path), detail_path, tone: Tone::Error, actions: Vec::new() }
}
