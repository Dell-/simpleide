//! A text file as a work item: the kit's editor over the text read, and the save.

mod blame;
mod changes;
mod compare;
mod disk;
mod find;
pub(crate) mod keeping;
mod large;
mod menu;
mod place;
mod preview;
#[cfg(feature = "test-support")]
mod queries;
mod reveal;
mod saving;
mod selection;
pub(crate) mod surface;
mod unsaved;
pub(crate) mod view_bar;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use contract::{NoticeKey, Ports, Saved, TabLook, TabMark, Unsaved, WorkItem};
use editor::disk::Seen;
use editor::file::{self, Encoding, Endings, TextFormat};
use editor::reload;
use editor::save::SaveMode;
use editor::text::{self, Locked};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{EditorState, InputEvent, MoveToStart, RopeExt as _, TabSize};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use workbench::label_of;

use crate::documents::{self, Document};
use crate::follow;
use crate::notice_bar::{loading_at_the_top, notice_bar, to_the_edges};
use crate::showing::{Showing, Source};
use crate::watch::{Look, Watches};
use compare::Compare;
#[cfg(feature = "test-support")]
pub use compare::DrawnCompare;
use keeping::{Home, KeptEdits, Keeping};
use large::Large;
#[cfg(feature = "test-support")]
pub use queries::UndoLimit;
use reveal::Reveal;
use saving::Saving;
#[cfg(feature = "test-support")]
use surface::line_numbers;
#[cfg(feature = "test-support")]
pub use unsaved::differs;
use view_bar::Browsers;

actions!(editor_text, [Save, NextMatch, PreviousMatch, TogglePreview]);

const WARNING: (IconName, u32) = (IconName::TriangleAlert, theme::WARNING);

/// The key context of the text view; `Save` is bound in it.
pub(crate) const CONTEXT: &str = "TextItem";
/// The columns of a tab, in the large view too, and the spaces Tab writes, whatever the file uses.
pub(crate) const TAB_WIDTH: usize = 4;

/// A text file as read, with what was asked about it at the same time.
pub(crate) struct Loaded {
    pub(crate) text: String,
    pub(crate) format: TextFormat,
    pub(crate) writable: bool,
    pub(crate) seen: Seen,
    /// `file::wraps` of the text.
    pub(crate) wrap: bool,
    /// None: this window keeps no edits.
    pub(crate) kept: Option<KeptEdits>,
}

pub(crate) struct TextItem {
    document: Document,
    pub(crate) view: Entity<TextView>,
}

impl TextItem {
    pub(crate) fn new(document: Document, watches: Rc<Watches>, ports: Ports, cx: &mut App) -> Self {
        let (path, showing, home) = (document.path.clone(), document.showing(), document.home());
        let browsers = Browsers::new(document.browsers());
        let view = cx.new(|cx| TextView::new(path, showing, watches, home, browsers, ports, cx));
        Self { document, view }
    }

    fn name(&self) -> String {
        label_of(&documents::file_name(&self.document.path.borrow()))
    }
}

impl WorkItem for TextItem {
    fn title(&self) -> String {
        self.name()
    }

    fn view(&self) -> AnyView {
        self.view.clone().into()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.view.read(cx).focus.clone()
    }

    fn loading(&self, cx: &App) -> bool {
        matches!(self.view.read(cx).content, Content::Loading)
    }

    fn tab(&self, cx: &App) -> TabLook {
        let view = self.view.read(cx);
        let locked = view.locked();
        let mark = match &locked {
            _ if view.gone => Some(TabMark::Deleted),
            Some(_) => Some(TabMark::ReadOnly),
            // A mark that comes and goes with every word tells nothing.
            None => (view.is_unsaved() && !view.saves_itself()).then_some(TabMark::Unsaved),
        };
        let state = if view.gone {
            Some(text::DELETED)
        } else if view.is_unsaved() && !view.saves_itself() {
            Some(text::UNSAVED)
        } else {
            locked.map(|locked| locked.tooltip)
        };
        TabLook {
            label: self.name(),
            description: self.document.description(),
            mark,
            tooltip: (self.document.path.borrow().display().to_string(), state.map(Into::into)),
            lead: None,
            icon_only: None,
        }
    }

    fn unsaved(&self, cx: &App) -> Option<Unsaved> {
        let view = self.view.read(cx);
        // A large view writes nothing: its deleted file takes no question.
        let unsaved = view.is_unsaved() || (view.gone && !view.is_large());
        unsaved.then(|| Unsaved {
            name: self.name(),
            path: self.document.path.borrow().clone(),
            deleted: view.gone,
            can_save: true,
        })
    }

    fn save(&mut self, cx: &mut App) -> Task<Saved> {
        self.view.update(cx, |view, cx| match view.saves_itself() {
            true => view.save_by_itself(cx),
            false => view.save(SaveMode::Checked, cx),
        })
    }

    fn keep(&mut self, cx: &mut App) -> Task<()> {
        self.view.update(cx, |view, cx| view.save_or_keep(cx))
    }

    fn saves_itself(&self, cx: &App) -> bool {
        self.view.read(cx).saves_itself()
    }

    fn is_kept(&self, cx: &App) -> bool {
        self.view.read(cx).is_kept()
    }

    fn give_up(&mut self, cx: &mut App) {
        self.view.update(cx, |view, cx| view.give_up(cx));
    }
}

/// What a tab shows: exactly one of these.
enum Content {
    /// The file is still being read: the fields that come from it hold placeholders.
    Loading,
    Text,
    Large(Large),
}

/// The text on screen. The kit's editor needs a `Window` to be made, which the opener has not: it is made at the first
/// draw, with the text read.
pub struct TextView {
    content: Content,
    /// Soft wrap as wanted and as the editor has it; the draw makes them one.
    wrap: bool,
    wrapped: bool,
    path: PathBuf,
    format: TextFormat,
    /// Asked with each read (`disk::writable`).
    writable: bool,
    seen: Seen,
    /// The text as last read or saved, as shown (line endings `\n`).
    saved: SharedString,
    dirty: bool,
    /// Edits brought back, until the first draw gives them to the editor.
    undrawn: Option<SharedString>,
    keeping: Keeping,
    /// The compare in flight; a newer text drops it, and with it its answer.
    comparing: Option<Task<()>>,
    /// The file was not at its path at the last look: its text is only here.
    gone: bool,
    /// A look at the disk is in flight; `look_again` asks for one more after it or after the save in flight.
    looking: bool,
    look_again: bool,
    showing: Rc<Showing>,
    watches: Rc<Watches>,
    look: Look,
    /// The window of `editor`, which a reload needs.
    window: Option<AnyWindowHandle>,
    /// A save failed and none has succeeded since: the text may be nowhere on disk, also when it equals `saved`.
    save_failed: bool,
    saving: Option<Saving>,
    /// The toasts of failed saves not answered by a save that worked.
    failures: Vec<NoticeKey>,
    /// The toast that offers Overwrite, while this tab's save is refused because the file changed.
    conflict: Option<NoticeKey>,
    /// The disk's version beside the text, or being read for it.
    compare: Option<Compare>,
    /// What was shown is gone and the text, or its rendered form, is to take the keys.
    refocus: bool,
    focus: FocusHandle,
    editor: Option<Entity<EditorState>>,
    ports: Ports,
    subscriptions: Vec<Subscription>,
    shared: Rc<RefCell<PathBuf>>,
    _renames: Subscription,
    /// A Markdown file shows its rendered text instead of the editor.
    preview: bool,
    browsers: Browsers,
    reveal: Option<Reveal>,
    /// The top of a reload's text that no draw has shown yet.
    top: Option<place::Top>,
    find: Option<find::Find>,
    changes: changes::ChangeMarks,
    blame: blame::Blame,
    drawn: Option<WeakEntity<changes::Drawn>>,
    #[cfg(feature = "test-support")]
    texts_set: usize,
}

impl TextView {
    fn new(
        shared: Rc<RefCell<PathBuf>>,
        showing: Rc<Showing>,
        watches: Rc<Watches>,
        home: Rc<Home>,
        browsers: Browsers,
        ports: Ports,
        cx: &mut Context<Self>,
    ) -> Self {
        let renames = cx.observe_global::<contract::renames::Renames>(|this, cx| {
            if let Some(new) = documents::renamed(&this.path, cx) {
                this.path = new.clone();
                *this.shared.borrow_mut() = new;
                this.keep_anew(cx);
                this.restart_changes(cx);
                // Also moves the watch to the new folder.
                this.look_at_disk(cx);
                cx.notify();
                this.showing.moved(cx);
            }
        });
        let path = shared.borrow().clone();
        let item = cx.entity_id();
        // The toast's button would do nothing once the tab is gone.
        let closed = cx.on_release(move |this, cx| {
            this.withdraw_question(cx);
            this.watches.unwatch(item);
            this.showing.gone(item, cx);
        });
        let look = follow::start(&watches, &path, Self::look_at_disk, cx);
        Self {
            content: Content::Loading,
            wrap: false,
            wrapped: false,
            path,
            format: TextFormat { encoding: Encoding::Utf8, endings: Endings::None, exact: true },
            writable: true,
            seen: Seen::not_read(),
            saved: SharedString::default(),
            dirty: false,
            undrawn: None,
            keeping: Keeping::new(home),
            comparing: None,
            gone: false,
            looking: false,
            look_again: false,
            showing,
            watches,
            look,
            window: None,
            save_failed: false,
            saving: None,
            failures: Vec::new(),
            conflict: None,
            compare: None,
            refocus: false,
            focus: cx.focus_handle(),
            editor: None,
            ports,
            subscriptions: vec![closed],
            shared,
            _renames: renames,
            preview: false,
            browsers,
            reveal: None,
            top: None,
            find: None,
            changes: Default::default(),
            blame: Default::default(),
            drawn: None,
            #[cfg(feature = "test-support")]
            texts_set: 0,
        }
    }

    pub(crate) fn load(&mut self, Loaded { text, format, writable, seen, wrap, kept }: Loaded, cx: &mut Context<Self>) {
        self.content = Content::Text;
        self.format = format;
        self.writable = writable;
        self.seen = seen;
        self.saved = text.into();
        self.wrap = wrap;
        self.bring_back(kept, cx);
        // The file may have changed since it was read, and a folder already watched does not report that again.
        self.look_at_disk(cx);
        cx.notify();
    }

    fn is_large(&self) -> bool {
        matches!(self.content, Content::Large(_))
    }

    fn locked(&self) -> Option<Locked> {
        let name = self.path.file_name().unwrap_or_default().to_string_lossy();
        if let Content::Large(large) = &self.content {
            return Some(text::large(&name, large.reason, large.bytes));
        }
        text::locked(&name, &self.format, self.writable)
    }

    /// The one notice of the bar; a deleted file is said first.
    fn notice_words(&self) -> Option<((IconName, u32), String, String)> {
        let (icon, lead, rest) = self.file_words()?;
        Some(match &self.content {
            // What happened is said first, where a narrow bar still shows it; a deleted file's notice stands alone.
            Content::Large(large) if large.copy_cut && !self.gone => {
                (icon, text::COPY_CUT.to_string(), format!("{lead} {rest}"))
            }
            _ => (icon, lead, rest),
        })
    }

    /// What the notice says of the file itself.
    fn file_words(&self) -> Option<((IconName, u32), String, String)> {
        if self.gone {
            let name = self.path.file_name().unwrap_or_default().to_string_lossy();
            let (lead, rest) = text::deleted(&name);
            // The rest promises the text is kept and saved again, which a large view does not do.
            let rest = if self.is_large() { "" } else { rest };
            return Some((WARNING, lead, rest.into()));
        }
        self.locked().map(|locked| {
            let icon = if locked.no_permission { (IconName::Lock, theme::FG) } else { WARNING };
            (icon, locked.lead, locked.rest)
        })
    }

    fn notice(&self) -> Option<AnyElement> {
        let (icon, lead, rest) = self.notice_words()?;
        Some(to_the_edges(div().child(notice_bar(icon, lead, &rest, None))).into_any_element())
    }

    fn is_markdown(&self) -> bool {
        self.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"))
    }

    fn make_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<EditorState> {
        let undo_limit = reload::UNDO_LIMIT;
        #[cfg(feature = "test-support")]
        let undo_limit = cx.try_global::<UndoLimit>().map_or(undo_limit, |given| given.0);
        let tab = TabSize { tab_size: TAB_WIDTH, hard_tabs: false };
        let state = cx.new(|cx| {
            EditorState::new(window, cx)
                .searchable(false)
                .soft_wrap(self.wrap)
                .tab_size(tab)
                .external_undo_limit(undo_limit)
        });
        self.wrapped = self.wrap;
        let file_name = self.path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        if let Some(picked) = crate::highlighter::pick(&file_name, &self.ports.contributions) {
            state.update(cx, |state, cx| {
                state.set_highlighter_factory(crate::highlighter::factory(picked), cx);
                state.set_highlighter(picked.name(), cx);
            });
        }
        state.update(cx, |state, cx| {
            state.set_value(self.undrawn.take().unwrap_or_else(|| self.saved.clone()), window, cx);
            state.set_scrollbar_renderer(Some(surface::sliders()));
            surface::set_colors(state, cx);
        });
        self.subscriptions.push(surface::stamp_keys(cx));
        #[cfg(feature = "test-support")]
        {
            self.texts_set += 1;
        }
        self.window = Some(window.window_handle());
        self.subscriptions.push(cx.subscribe_in(&state, window, |this, state, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::Change) {
                this.blame.text_changed();
                this.edited(cx);
                this.update_changes(cx);
                this.compare(cx);
                this.search_again(window, cx);
                // A long line pasted in wraps at once. An edit never turns wrap off: the rows would move under the hands.
                let state = state.read(cx);
                let line = state.cursor_position().line as usize;
                let text = state.text();
                this.wrap |= file::line_wraps(text.slice_line(line).len(), text.lines_len() as u64);
                cx.notify();
            }
        }));
        // The frame focuses the view's own handle; the typing goes to the editor.
        self.subscriptions.push(cx.on_focus(&self.focus, window, |this, window, cx| this.focus_editor(window, cx)));
        self.editor = Some(state.clone());
        self.blame.text_changed();
        self.restart_changes(cx);
        if self.focus.is_focused(window) {
            self.focus_editor(window, cx);
        }
        state
    }

    fn scroll_to_start(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &self.editor else { return };
        editor.update(cx, |state, cx| state.set_scroll_offset(point(px(0.), px(0.)), cx));
    }

    /// Whether closing would lose text: what the tab's mark and the close question read.
    pub(crate) fn is_unsaved(&self) -> bool {
        self.dirty || self.save_failed || self.outruns_save()
    }

    fn focus_editor(&self, window: &mut Window, cx: &mut Context<Self>) {
        // An editor that is not drawn would lose the focus for the frame and the keys.
        let editor = self.editor.as_ref().filter(|_| !self.rendered());
        let target = editor.map_or(self.focus.clone(), |editor| editor.read(cx).focus_handle(cx));
        if self.shown().is_none() {
            theme::focus_while_drawing(&target, window, cx);
        }
    }
}

impl Render for TextView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.showing.drawn(Source::Text(cx.weak_entity()), &self.focus, window, cx);
        self.note_drawn(window, cx);
        if matches!(self.content, Content::Loading) {
            let bar = loading_at_the_top("text-loading");
            return div().track_focus(&self.focus).relative().size_full().child(bar).into_any_element();
        }
        if let Content::Large(large) = &self.content {
            return self.render_large(large, window, cx);
        }
        let editor = match &self.editor {
            Some(editor) => editor.clone(),
            None => self.make_editor(window, cx),
        };
        // The hidden editor must not take the keys of the compare view, which scrolls by them.
        if editor.focus_handle(cx).is_focused(window) || self.focus.is_focused(window) {
            self.focus_compare(window, cx);
        }
        if std::mem::take(&mut self.refocus) && self.focus.contains_focused(window, cx) {
            self.focus_editor(window, cx);
        }
        if self.wrapped != self.wrap {
            self.wrapped = self.wrap;
            editor.update(cx, |state, cx| state.set_soft_wrap(self.wrapped, window, cx));
        }
        if self.reveal.is_some() {
            cx.defer_in(window, Self::step_reveal);
        }
        let root = div()
            .id("text-item")
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .on_action(cx.listener(|this, _: &Save, _, cx| this.save(SaveMode::Checked, cx).detach()))
            .on_action(cx.listener(Self::use_entry))
            .on_action(cx.listener(Self::toggle_blame))
            .on_action(cx.listener(Self::preview_key))
            .capture_key_down(cx.listener(Self::change_escape))
            // The kit scrolls sideways only to a row it has laid out: from far right the start of the text would stay
            // out of view. The find bar's fields have the action too.
            .capture_action(cx.listener(|this, _: &MoveToStart, window, cx| {
                if this.editor.as_ref().is_some_and(|editor| editor.focus_handle(cx).is_focused(window)) {
                    cx.defer_in(window, Self::scroll_to_start);
                }
            }))
            .flex()
            .flex_col();
        let root = self.find_keys(root, cx);
        if let Some(compare) = self.compare_view(cx) {
            self.close_find(false, window, cx);
            return root.child(compare).into_any_element();
        }
        if self.rendered() {
            self.close_find(false, window, cx);
        }
        let find = self.shown_bar(cx);
        root.children(self.notice())
            .children(find.clone())
            .children(self.view_bar(cx))
            .child(if self.rendered() {
                let text = editor.read(cx).value().to_string();
                let folder = self.path.parent().map(Path::to_path_buf).unwrap_or_default();
                div()
                    .id("markdown-preview")
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(preview::page(text, folder, cx))
                    .into_any_element()
            } else {
                // The draw applies the scroll a reload asked for.
                self.top = None;
                surface::stamped(surface::editor(&editor, self.locked().is_some(), cx))
                    .when(self.blame.is_enabled(), |surface| {
                        surface.relative().pl(px(blame::COLUMN_WIDTH)).child(self.blame_column(&editor, cx))
                    })
                    .children(self.change_overlay(&editor, cx))
                    .when(find.is_some(), |this| this.child(find::after_the_text(cx.weak_entity())))
                    .children(self.change_popover(window, cx))
                    .into_any_element()
            })
            // Last, so that it lies over the notice.
            .children(self.reading_takes_long().then(|| loading_at_the_top("compare-loading")))
            .into_any_element()
    }
}
