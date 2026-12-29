//! The file tree: a virtualised list over `file_tree::FileTree`.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use contract::{FileRequest, Opening, Ports, WindowParts};
use file_tree::{
    DiskChange, EMPTY_FOLDER, EntryKind, FileTree, FolderWatch, LoadRequest, Reading, Reveal, Row, below_linked_folder,
    list_directory_counting, only_hidden, reading_folder,
};
use gpui_kit::base::async_util::{Sender, unbounded};
use gpui_kit::base::{Scrollbar, ScrollbarMode};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

pub(crate) mod acts;
mod create;
mod hidden;
#[cfg(feature = "test-support")]
mod inspect;
mod kept;
mod marks;
mod menu;
mod open_marks;
mod pick;
mod row;
mod sniff;
mod status;
mod watch;

pub(crate) use hidden::SHOW;
use menu::OpenMenu;
use row::ROW_HEIGHT;
use theme::menu::Opening as MenuOpening;

use crate::agents::Agents;
use crate::hidden_files::HiddenFiles;

/// The scrollbar sits in the right content inset, leaving space at the edge of the panel.
const SCROLLBAR_INSET: f32 = theme::SIDEBAR_CONTENT_INSET - theme::SLIDER_WIDTH;
/// A folder that is still being read after this long shows the loading bar (fast folders never flash it).
const READING_DELAY: Duration = Duration::from_millis(200);
/// The count of the loading text changes at most this often.
const COUNT_EVERY: Duration = Duration::from_millis(250);
/// The rows one PageUp / PageDown moves when the view has not been measured yet.
const DEFAULT_PAGE: usize = 10;

pub struct TreeView {
    root: PathBuf,
    tree: FileTree,
    rows: Vec<Row>,
    /// The lists that say what is hidden, shared with the page of Settings.
    hidden: Entity<HiddenFiles>,
    _activation: Option<Subscription>,
    /// A folder that is shown holds a hidden entry.
    anything_hidden: bool,
    /// Empty when no part gives any.
    states: file_tree_points::FolderState,
    _state_refresh: Option<Task<()>>,
    /// None when the watch could not start: the tree then shows the disk as it was listed.
    watch: Option<FolderWatch>,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    /// The first listing of the open folder: the loading bar after `READING_DELAY`, then the entries counted.
    reading: Reading,
    parts: WindowParts,
    open_marks: open_marks::OpenMarks,
    /// `ports.folder_gone` tells the frame the open folder is gone; `ports.contributions` hold the folder menu.
    ports: Ports,
    menu: Option<OpenMenu>,
    agents: Entity<Agents>,
    /// The tree is a picker of what to hide, for the page of Settings.
    picking: Option<pick::Picking>,
    creating: Option<create::Creating>,
    conflicts: Option<create::Conflicts>,
    /// Rows chosen with Ctrl / Shift (paths relative to the open folder) and where a Shift range starts.
    marked: Vec<PathBuf>,
    anchor: Option<PathBuf>,
    /// The paths Delete took whose rows are not yet listed away; true once the move ended.
    trashing: HashMap<PathBuf, bool>,
    delete_key: acts::DeleteKey,
    /// The tree had the keyboard when it was last drawn.
    had_keyboard: bool,
    /// Where the press was that closed the menu: the click it ends on a row does nothing (a press outside only closes).
    closed_press: Option<Point<Pixels>>,
    swallow_click: bool,
    /// What had the focus before the menu: it gets it back at the next draw, when the menu went with no window at hand.
    restore: Option<FocusHandle>,
    /// The path (relative to the open folder) a reveal still waits for a listing of.
    revealing: Option<PathBuf>,
    settle_due: bool,
    /// None when the launch tells no state folder, or the kept file cannot be read.
    kept: Option<kept::Kept>,
    /// The listings started so far other than by the watch, for the tests that count them.
    #[cfg(feature = "test-support")]
    loads: usize,
    #[cfg(feature = "test-support")]
    repeats: usize,
    #[cfg(feature = "test-support")]
    row_builds: usize,
    #[cfg(feature = "test-support")]
    mark_lookups: std::cell::Cell<usize>,
    #[cfg(feature = "test-support")]
    marks_placed: usize,
}

impl TreeView {
    /// The handle that focuses the view (the side-view maker hands it to the frame).
    pub(crate) fn focus(&self) -> FocusHandle {
        self.focus.clone()
    }

    pub(crate) fn new(
        root: PathBuf,
        hidden: Entity<HiddenFiles>,
        agents: Entity<Agents>,
        parts: WindowParts,
        ports: Ports,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut tree = FileTree::new();
        let request = tree.root_request();
        let (changes, incoming) = unbounded();
        let watch = FolderWatch::start(&root, move |batch| {
            let _ = changes.try_send(batch);
        })
        .inspect_err(|e| log::warn!("{e}"))
        .ok();
        let state_refresh = Self::watch_states(&root, &ports, cx);
        let mut this = Self {
            root,
            tree,
            rows: Vec::new(),
            hidden,
            _activation: None,
            anything_hidden: false,
            states: Default::default(),
            _state_refresh: state_refresh,
            watch,
            focus: cx.focus_handle().tab_stop(true),
            scroll: UniformListScrollHandle::new(),
            reading: Reading::start(),
            parts,
            open_marks: Default::default(),
            ports,
            menu: None,
            agents,
            picking: None,
            creating: None,
            conflicts: None,
            marked: Vec::new(),
            anchor: None,
            trashing: HashMap::new(),
            delete_key: Default::default(),
            had_keyboard: false,
            closed_press: None,
            swallow_click: false,
            restore: None,
            revealing: None,
            settle_due: false,
            kept: None,
            #[cfg(feature = "test-support")]
            loads: 0,
            #[cfg(feature = "test-support")]
            repeats: 0,
            #[cfg(feature = "test-support")]
            row_builds: 0,
            #[cfg(feature = "test-support")]
            mark_lookups: Default::default(),
            #[cfg(feature = "test-support")]
            marks_placed: 0,
        };
        cx.observe(&this.ports.open_files, |this, _, cx| this.follow_open_files(cx)).detach();
        this.follow_open_files(cx);
        cx.observe(&this.hidden.clone(), |this, _, cx| this.follow_hidden(cx)).detach();
        this.follow_hidden(cx);
        this.sync_watch();
        this.find_agents(cx);
        let (counted, counts) = unbounded();
        this.load(request, Some(counted), cx);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(READING_DELAY).await;
            let _ = this.update(cx, |this, cx| {
                this.reading.delay_passed();
                if this.reading.bar() {
                    cx.notify();
                }
            });
            while let Ok(count) = counts.recv().await {
                let shown = this.update(cx, |this, cx| {
                    this.reading.counted(count);
                    if this.reading.bar() {
                        cx.notify();
                    }
                });
                if shown.is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            while let Ok(batch) = incoming.recv().await {
                if this.update(cx, |this, cx| this.refresh_from_watch(&batch, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        this
    }

    /// Lists the directory off the UI thread and hands the result to the model.
    /// `counted` hears how many entries were read so far (the first listing of the open folder).
    fn load(&mut self, request: LoadRequest, counted: Option<Sender<usize>>, cx: &mut Context<Self>) {
        let dir = self.root.join(&request.path);
        #[cfg(feature = "test-support")]
        {
            self.loads += 1;
        }
        cx.spawn(async move |this, cx| {
            let listing = cx
                .background_spawn(async move {
                    list_directory_counting(&dir, COUNT_EVERY, |count| {
                        if let Some(counted) = &counted {
                            let _ = counted.try_send(count);
                        }
                    })
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let first = request.path.as_os_str().is_empty() && this.reading.running();
                if first {
                    this.reading.finish();
                }
                // A selected row that Delete takes hands the selection on; one gone for another reason may have been
                // renamed, so no other row gets it.
                let heir = (!this.trashing.is_empty())
                    .then(|| this.tree.heir(|path| this.is_trashing(&this.root.join(path))))
                    .flatten();
                this.trash_listed(&this.root.join(&request.path));
                let outcome = this.tree.finish_load(&request, listing);
                if let Some(heir) = heir
                    && !this.tree.visible_rows().iter().any(|row| row.selected)
                {
                    this.tree.select(&heir);
                }
                let expanding = this.tree.continue_bringing_back(&request.path);
                if outcome.root_gone {
                    this.ports.folder_gone.report(cx);
                    this.drop_stale_menu(true, cx);
                }
                if let Some(request) = outcome.again {
                    this.load_again(request, cx);
                }
                for request in expanding {
                    this.load(request, None, cx);
                }
                // A listing equal to the shown one changes neither the rows nor the watched folders.
                if first {
                    this.settle(cx);
                } else if outcome.changed || this.revealing.is_some() {
                    this.settle_later(cx);
                }
            });
        })
        .detach();
    }

    /// Settles behind the listings already waiting for the UI thread, once for all of them: per listing, bringing many
    /// folders back would block the window (the work grows with the square of their number).
    fn settle_later(&mut self, cx: &mut Context<Self>) {
        if self.settle_due {
            return;
        }
        self.settle_due = true;
        cx.spawn(async move |this, cx| {
            let _ = this.update(cx, |this, cx| {
                this.settle_due = false;
                this.settle(cx);
            });
        })
        .detach();
    }

    fn settle(&mut self, cx: &mut Context<Self>) {
        self.sync_watch();
        self.build_rows(cx);
        self.drop_stale_menu(false, cx);
        self.keep_folders(cx);
        self.continue_reveal(cx);
        cx.notify();
    }

    fn build_rows(&mut self, cx: &App) {
        #[cfg(feature = "test-support")]
        {
            self.row_builds += 1;
        }
        // Nothing for the moment until the lists are read, or what they hide would flash.
        self.rows = if self.hidden.read(cx).is_ready() { self.tree.visible_rows() } else { Vec::new() };
        self.anything_hidden = self.tree.anything_hidden();
        self.unmark_unlisted();
    }

    /// The watch follows the listed directories: a folder gone from the model is unwatched.
    fn sync_watch(&mut self) {
        if let Some(watch) = &mut self.watch {
            watch.watch_only(&self.tree.loaded_dirs());
        }
    }

    /// Shows `request`'s folder after the model changed: the watch, the listing, the rows.
    fn changed(&mut self, request: Option<LoadRequest>, cx: &mut Context<Self>) {
        if let Some(request) = request {
            self.sync_watch();
            self.load(request, None, cx);
        }
        self.build_rows(cx);
        if let Some(at) = self.rows.iter().position(|row| row.selected) {
            self.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
        }
        self.keep_folders(cx);
        cx.notify();
    }

    /// A click previews a file, a double click (its second click) keeps it; a folder toggles.
    fn click(&mut self, index: usize, clicks: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(index) else { return };
        let path = row.path.clone();
        window.focus(&self.focus, cx);
        self.tree.select(&path);
        let request = self.tree.toggle(&path);
        self.changed(request, cx);
        self.ask_to_open(if clicks >= 2 { Opening::Keep } else { Opening::Preview }, cx);
    }

    /// Asks the frame to show the selected row's file, when it is one. Deferred: the answer may reveal the row in this
    /// very view, which must not be updated while it handles the gesture.
    fn ask_to_open(&self, opening: Opening, cx: &mut Context<Self>) {
        let Some(row) = self.rows.iter().find(|row| row.selected) else { return };
        let is_file = matches!(row.kind, EntryKind::File | EntryKind::LinkToFile) && row.message.is_none();
        if !is_file {
            return;
        }
        let request = FileRequest { path: self.root.join(&row.path), at: None, opening };
        let open_file = self.ports.open_file.clone();
        cx.defer(move |cx| {
            open_file(request, cx);
        });
    }

    /// Shows `path` in the tree (the `RevealFile` contribution): its folders open, the row is selected and scrolled in.
    /// A path outside the open folder, or one that leaves it by `..`, does nothing.
    pub(crate) fn reveal(&mut self, path: &Path, cx: &mut Context<Self>) {
        let Some(relative) = self.relative(path) else { return };
        self.revealing = Some(relative);
        self.continue_reveal(cx);
    }

    /// The path below the open folder, lexically (no disk access, a link is not followed), none outside it.
    fn relative(&self, path: &Path) -> Option<PathBuf> {
        let mut inside = PathBuf::new();
        let mut parts = path.components().peekable();
        for root in self.root.components() {
            if parts.next()? != root {
                return None;
            }
        }
        for part in parts {
            match part {
                Component::Normal(name) => inside.push(name),
                Component::CurDir => {}
                Component::ParentDir if inside.pop() => {}
                _ => return None,
            }
        }
        Some(inside)
    }

    /// Takes the next step of the reveal this view waits for; each arriving listing calls it again.
    fn continue_reveal(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.revealing.clone() else { return };
        match self.tree.reveal(&target) {
            Reveal::Done => {
                self.revealing = None;
                self.changed(None, cx);
            }
            Reveal::Waiting(request) => self.changed(request, cx),
        }
    }

    /// The rows one page holds: the keys of a list, not app shortcuts.
    fn page(&self) -> usize {
        let item = self.scroll.0.borrow().last_item_size.map(|size| size.item.height);
        item.map_or(DEFAULT_PAGE, |height| ((height / px(ROW_HEIGHT)) as usize).max(1))
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.delete_key.pressed(&event.keystroke.key);
        // The user has moved on from what a reveal still waits for.
        self.revealing = None;
        // The New File / New Folder bar owns the keys while it is open.
        if self.creating.is_some() {
            if event.keystroke.key == "escape" {
                cx.stop_propagation();
                self.cancel_create(window, cx);
            }
            return;
        }
        let modifiers = event.keystroke.modifiers;
        if modifiers.shift
            && !modifiers.control
            && !modifiers.alt
            && !modifiers.platform
            && event.keystroke.key == "f10"
        {
            cx.stop_propagation();
            self.open_menu_from_keyboard(false, window, cx);
            return;
        }
        // The open menu owns the keys; its box sits inside this view, so they reach here too.
        if self.menu.is_some() {
            return;
        }
        if modifiers.control || modifiers.alt || modifiers.platform || modifiers.shift {
            return;
        }
        if self.picking.is_some() && self.pick_key(&event.keystroke.key, window, cx) {
            return;
        }
        let page = self.page() as isize;
        let mut request = None;
        let key = event.keystroke.key.as_str();
        match key {
            "up" => self.tree.step(-1),
            "down" => self.tree.step(1),
            "pageup" => self.tree.step(-page),
            "pagedown" => self.tree.step(page),
            "home" => self.tree.select_first(),
            "end" => self.tree.select_last(),
            "left" => self.tree.left(),
            "right" => request = self.tree.right(),
            "enter" | "space" => {
                request = self.tree.toggle_selected();
                self.ask_to_open(if key == "enter" { Opening::Keep } else { Opening::Preview }, cx);
            }
            _ => return,
        }
        cx.stop_propagation();
        self.changed(request, cx);
    }

    /// The bar and the count under it.
    fn reading_view(count: Option<usize>) -> impl IntoElement {
        v_flex()
            .child(theme::loading_bar())
            .children(count.map(|count| muted_line(reading_folder(count)).pt(px(10.))))
    }
}

/// A 13 px muted line at the side bar's text edge.
fn muted_line(text: impl Into<SharedString>) -> Div {
    div().px(px(theme::SIDEBAR_CONTENT_INSET)).text_size(px(13.)).text_color(rgb(theme::FG_MUTED)).child(text.into())
}

impl Render for TreeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.read_lists_when_active(window, cx);
        if let Some(handle) = self.restore.take() {
            theme::focus_while_drawing(&handle, window, cx);
        }
        // A release that went elsewhere while the tree was away is not waited for.
        let has_keyboard = self.focus.is_focused(window) && window.is_window_active();
        if has_keyboard && !self.had_keyboard {
            self.delete_key.arm();
        }
        self.had_keyboard = has_keyboard;
        // The selected row carries the outline; a focused tree with no visible selection outlines its first row.
        let outlined =
            self.focus.is_focused(window).then(|| self.rows.iter().position(|row| row.selected).unwrap_or_default());
        let body = if self.reading.bar() {
            Self::reading_view(self.reading.count()).into_any_element()
        } else if self.tree.root_is_empty() {
            v_flex()
                .id("tree-empty")
                .test_support()
                .pt(px(12.))
                .gap(px(4.))
                .children(EMPTY_FOLDER.map(muted_line))
                .into_any_element()
        } else if let Some(count) = self.tree.root_only_hidden().filter(|_| self.hidden.read(cx).is_ready()) {
            Self::only_hidden_view(count, cx).into_any_element()
        } else {
            let list = uniform_list(
                "tree",
                self.rows.len(),
                cx.processor(move |this, range: std::ops::Range<usize>, window, cx| {
                    range.map(|i| this.render_row(i, outlined, window, cx)).collect::<Vec<_>>()
                }),
            )
            .track_scroll(&self.scroll)
            .size_full();
            // Laid out in its lane: by default the kit paints the thumb at the list's right edge, over the rows.
            let slider = Scrollbar::vertical(&self.scroll)
                .mode(ScrollbarMode::Always)
                .viewport_from_layout()
                .styles(theme::slider_styles);
            div()
                .relative()
                .size_full()
                .child(list)
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .right(px(SCROLLBAR_INSET))
                        .w(px(theme::SLIDER_WIDTH))
                        .child(slider),
                )
                .into_any_element()
        };
        // With no row to carry the outline (an empty or a loading folder) the tree's area does.
        let area_outlined = outlined.is_some() && self.rows.is_empty();
        let root = div()
            .id("tree")
            .test_support()
            .relative()
            .size_full()
            .key_context("Tree")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.key(event, window, cx)))
            .on_key_up(cx.listener(|this, event: &KeyUpEvent, _, cx| {
                this.delete_key.released(&event.keystroke.key, cx.background_executor().now());
            }))
            .on_modifiers_changed(cx.listener(|this, event: &ModifiersChangedEvent, _, _| {
                this.delete_key.modifiers_changed(event.modifiers.platform);
            }))
            .flex()
            .flex_col()
            .pt(px(5.))
            // A press below the rows opens the open folder's own menu (New File / New Folder at the root).
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    this.open_menu(None, event.position, MenuOpening::Pointer, window, cx);
                }),
            )
            .children(self.create_bar())
            .children(self.conflict_bar(cx))
            .child(div().flex_1().min_h_0().w_full().child(body))
            .child(div().id("tree-tail").h(px(ROW_HEIGHT)).w_full().flex_none())
            .children(self.hidden_line(cx))
            .children(self.menu.as_ref().map(|open| open.menu.clone()))
            .when(area_outlined, |tree| tree.child(theme::focus_outline("focus-tree")));
        Self::with_acts(root, cx)
    }
}
