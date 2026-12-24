//! A proposed change of a file as a work item: the file on disk beside the proposed text, with Accept and Reject.
//! It writes nothing: whoever asked does, after Accept. Only the user's own press on Accept accepts.

mod edit;

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use contract::{AddMode, ItemKey, Lucide, Placement, Ports, TabLead, TabLook, TabMark, Unsaved, WorkItem};
use editor::compare;
use editor::disk::{self, Seen};
use editor::file::{self, OpenReason, Opened};
use editor::reload::{self, Found, Place};
use editor::{text, unseen};
use editor_points::{Answer, Change, Withdraw};
use gpui_kit::assets::IconName;
use gpui_kit::component::Disableable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::diff::{DiffDecoration, DiffFile, DiffState};
use gpui_kit::*;

use crate::documents::{self, ChangeTab, Documents};
use crate::highlighter::{self, Picked};
use crate::notice_bar::{notice_bar, to_the_edges};
use crate::watch::Look;
use crate::{diff_view, follow, hold};
use edit::Edit;

/// The buttons take nothing for this long after the change came to the screen: a click or a key meant for what was
/// there before must not answer.
const SOONEST: Duration = Duration::from_millis(500);

/// The file as it was read for the left side.
#[derive(Clone)]
enum Base {
    /// There was none.
    Missing,
    Text(Seen),
}

impl Base {
    fn is_same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Missing, Self::Missing) => true,
            (Self::Text(one), Self::Text(other)) => one.hash == other.hash,
            _ => false,
        }
    }

    /// Whether the file still is what the left side shows, and a write still ends at `target`; not known counts as no.
    /// Blocking.
    fn holds(&self, path: &Path, target: &Path) -> bool {
        let same_text = match self {
            Self::Missing => matches!(reload::place(path), Place::Gone),
            Self::Text(seen) => match reload::look(path, seen) {
                Found::Unchanged => true,
                Found::Read { seen: now, .. } => now.hash == seen.hash,
                Found::Gone | Found::Unreadable => false,
            },
        };
        same_text && disk::target(path).as_deref() == Some(target)
    }
}

/// A path as the user is to read it.
fn on_one_line(path: &str) -> String {
    unseen::reveal(path).replace(['\n', '\t'], " ")
}

/// Without the prefix that Windows puts before a resolved path.
fn plain(path: &Path) -> String {
    let path = path.to_string_lossy();
    path.strip_prefix(r"\\?\").unwrap_or(&path).to_string()
}

/// Named only when they are not the usual ones: the sides are compared without them.
fn line_ends(text: &str) -> &'static str {
    let (all, with_return) = (text.matches('\n').count(), text.matches("\r\n").count());
    match with_return {
        0 => "",
        _ if with_return == all => " (CRLF line ends)",
        _ => " (mixed line ends)",
    }
}

struct Read {
    base: Base,
    /// Where a write to the path ends.
    target: PathBuf,
    files: Vec<DiffFile>,
    marked: Vec<DiffDecoration>,
    /// What the right side says of the line ends of the proposed text.
    line_ends: &'static str,
}

/// None when the two texts cannot be shown. Blocking.
fn read(path: &Path, new: &str, name: &str, picked: Option<Picked>) -> Option<Read> {
    let (old, base) = match file::open(path) {
        Ok(Opened::Text { text, seen, .. }) => (text, Base::Text(seen)),
        Err(error) if error.reason == OpenReason::Gone && matches!(reload::place(path), Place::Gone) => {
            (String::new(), Base::Missing)
        }
        _ => return None,
    };
    let target = disk::target(path)?;
    let lines = file::line_count(new.bytes().filter(|&byte| byte == b'\n').count() as u64);
    // As it is drawn: a character written out is longer.
    let too_long = |text: &str| compare::too_long_to_show(&unseen::reveal(text));
    if lines > file::LARGE_LINES || too_long(&old) || too_long(new) {
        return None;
    }
    // Claude Code keeps the line ends of the file; the differences are found before the unseen is written out.
    let same_ends = |text: &str| text.replace("\r\n", "\n");
    let (files, marked) = diff_view::diff(&same_ends(&old), &same_ends(new), name, picked, unseen::reveal)
        .inspect_err(|error| log::warn!("a change of {} is not shown: {error}", path.display()))
        .ok()?;
    Some(Read { base, target, files, marked, line_ends: line_ends(new) })
}

/// Shows the change in a tab once its file is read. The returned call takes it back, also before that.
pub(crate) fn open(
    change: Change,
    documents: Rc<Documents>,
    ports: Ports,
    placement: Placement,
    cx: &mut App,
) -> Withdraw {
    let withdrawn = Rc::new(Cell::new(false));
    let shown: Rc<RefCell<WeakEntity<ChangeView>>> = Rc::new(RefCell::new(WeakEntity::new_invalid()));
    let withdraw: Withdraw = Box::new({
        let (withdrawn, shown) = (withdrawn.clone(), shown.clone());
        move |cx| {
            withdrawn.set(true);
            let view = shown.borrow().clone();
            // The view itself may be what asks.
            cx.defer(move |cx| {
                let _ = view.update(cx, |view, cx| view.withdraw(cx));
            });
        }
    });
    let name = documents::file_name(&change.path);
    let picked = highlighter::pick(&name, &ports.contributions);
    cx.spawn(async move |cx| {
        let (path, new) = (change.path.clone(), change.text.clone());
        let read = cx.background_spawn(async move { read(&path, &new, &name, picked) }).await;
        cx.update(|cx| {
            if withdrawn.get() {
                return;
            }
            let Some(read) = read else { return (change.answer)(Answer::NotShown) };
            let view = cx.new(|cx| ChangeView::new(change, read, picked, documents.clone(), cx));
            let item = Box::new(ChangeItem { view: view.clone() });
            let Ok(key) = placement.add(item, AddMode { pinned: false, preview: false, focus: false }, cx) else {
                return view.update(cx, |view, _| view.tell(Answer::NotShown));
            };
            shown.replace(view.downgrade());
            view.update(cx, |view, _| view.tab = Some((placement.clone(), key)));
            documents.add_change(ChangeTab { key, placement, view: view.downgrade() }, cx);
        });
    })
    .detach();
    withdraw
}

struct ChangeItem {
    view: Entity<ChangeView>,
}

impl WorkItem for ChangeItem {
    fn title(&self) -> String {
        "Proposed change".into()
    }

    fn view(&self) -> AnyView {
        self.view.clone().into()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        let view = self.view.read(cx);
        view.edit.as_ref().map_or_else(|| view.diff.focus_handle(cx), |edit| edit.focus_handle(cx))
    }

    fn tab(&self, cx: &App) -> TabLook {
        let view = self.view.read(cx);
        let state = match view.notice {
            Notice::Over => format!("{} no longer asks; your edits are only here", view.asker),
            _ => format!("{} waits for Accept or Reject", view.asker),
        };
        TabLook {
            label: on_one_line(&documents::file_name(&view.path)),
            description: Some(format!("{}'s change", view.asker)),
            mark: Some(TabMark::Question),
            tooltip: (on_one_line(&view.path.display().to_string()), Some(state)),
            lead: Some(TabLead::Icon(Lucide::GitCompare)),
            icon_only: None,
        }
    }

    /// The user's own typing. No save keeps it: whoever asked writes the file, and only after Accept.
    fn unsaved(&self, cx: &App) -> Option<Unsaved> {
        let view = self.view.read(cx);
        view.has_typed(cx).then(|| Unsaved {
            name: on_one_line(&documents::file_name(&view.path)),
            path: view.path.clone(),
            deleted: false,
            can_save: false,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Notice {
    Asking,
    /// Accept was pressed while a tab of the file holds unsaved text.
    Unsaved,
    /// The file is no longer the one at the left.
    Old,
    /// The text as the user changed it has a line too long to draw, or too many lines.
    NotShown,
    /// Whoever asked no longer does: the tab stays for what the user typed.
    Over,
}

/// Lives while the view is drawn in every frame, so each return to the screen makes a new one.
struct Lock {
    open: bool,
    _opening: Task<()>,
    _activation: Subscription,
}

impl Lock {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // The click that brings the window to the front was not made after reading either.
        let activation = cx.observe_window_activation(window, |lock: &mut Self, window, cx| {
            if window.is_window_active() {
                lock.open = false;
                lock._opening = Self::opening(cx);
                cx.notify();
            }
        });
        Self { open: false, _opening: Self::opening(cx), _activation: activation }
    }

    fn opening(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SOONEST).await;
            let _ = this.update(cx, |lock, cx| {
                lock.open = true;
                cx.notify();
            });
        })
    }
}

pub struct ChangeView {
    path: PathBuf,
    target: PathBuf,
    /// The file as the user reads it.
    shown_path: String,
    asker: &'static str,
    /// As it was proposed.
    proposed: Arc<str>,
    /// What Accept accepts: as proposed or as the user edited it.
    text: Arc<str>,
    /// The user changes the text; the two sides are not on screen.
    edit: Option<Edit>,
    /// How often the two sides came back after an edit: each time they are another question.
    round: usize,
    picked: Option<Picked>,
    base: Base,
    diff: Entity<DiffState>,
    marked: Vec<DiffDecoration>,
    line_ends: &'static str,
    /// Gone once it was called; dropped with the view, it tells that nobody answered.
    answer: Option<Box<dyn FnOnce(Answer)>>,
    tab: Option<(Placement, ItemKey)>,
    notice: Notice,
    lock: WeakEntity<Lock>,
    /// The question changed since the last draw, whose lock is not that of the new one.
    relocked: bool,
    documents: Rc<Documents>,
    look: Look,
    /// The last look at the disk; a newer one takes its place.
    looking: Option<Task<()>>,
    /// Accept was pressed: the file is looked at once more.
    accepting: Option<Task<()>>,
    _release: Subscription,
}

impl ChangeView {
    fn new(
        change: Change,
        read: Read,
        picked: Option<Picked>,
        documents: Rc<Documents>,
        cx: &mut Context<Self>,
    ) -> Self {
        let Read { base, target, files, marked, line_ends } = read;
        let look = follow::start(&documents.watches(), &change.path, Self::look_at_disk, cx);
        let item = cx.entity_id();
        let release = cx.on_release(move |this, cx| {
            this.documents.watches().unwatch(item);
            // The next one comes in its place, unless the user looks at something else.
            if this.is_on_screen() {
                let documents = this.documents.clone();
                cx.defer(move |cx| documents.show_next_change(cx));
            }
        });
        let mut shown_path = on_one_line(&change.shown_path);
        // Through a link the change goes somewhere else than the path says.
        if plain(&target) != plain(&change.path) {
            shown_path.push_str(&format!(" (link to {})", on_one_line(&target.display().to_string())));
        }
        let mut this = Self {
            path: change.path,
            target,
            shown_path,
            asker: change.asker,
            proposed: change.text.clone(),
            text: change.text,
            edit: None,
            round: 0,
            picked,
            base,
            diff: diff_view::state(files, picked, cx),
            marked,
            line_ends,
            answer: Some(change.answer),
            tab: None,
            notice: Notice::Asking,
            lock: WeakEntity::new_invalid(),
            relocked: false,
            documents,
            look,
            looking: None,
            accepting: None,
            _release: release,
        };
        // The file may have changed since it was read.
        this.look_at_disk(cx);
        this
    }

    /// Nobody has answered and whoever asked still waits.
    pub(crate) fn asks(&self) -> bool {
        self.answer.is_some()
    }

    pub(crate) fn is_on_screen(&self) -> bool {
        self.lock.upgrade().is_some()
    }

    fn look_at_disk(&mut self, cx: &mut Context<Self>) {
        let (path, base, target) = (self.path.clone(), self.base.clone(), self.target.clone());
        self.looking = Some(cx.spawn(async move |this, cx| {
            let look = async move { (base.holds(&path, &target), follow::nearest_folder(&path)) };
            let (holds, folder) = cx.background_spawn(look).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(folder) = folder {
                    this.documents.watches().watch(cx.entity_id(), &folder, this.look.clone(), cx);
                }
                this.follow(holds, cx);
            });
        }));
    }

    fn follow(&mut self, holds: bool, cx: &mut Context<Self>) {
        let notice = match (holds, self.notice) {
            (_, Notice::Over) => Notice::Over,
            (false, _) => Notice::Old,
            (true, Notice::Old) => Notice::Asking,
            (true, notice) => notice,
        };
        if notice != self.notice {
            self.notice = notice;
            cx.notify();
        }
    }

    fn accept(&mut self, cx: &mut Context<Self>) {
        if self.is_locked(cx) || self.edit.is_some() || self.notice == Notice::Old {
            return;
        }
        if self.notice != Notice::Unsaved && self.documents.is_unsaved(&self.path, &self.target, cx) {
            self.notice = Notice::Unsaved;
            self.relocked = true;
            return cx.notify();
        }
        let (path, base, target) = (self.path.clone(), self.base.clone(), self.target.clone());
        let held = hold::gate(hold::Step::Look, cx);
        self.accepting = Some(cx.spawn(async move |this, cx| {
            let holds = cx
                .background_spawn(async move {
                    held.await;
                    base.holds(&path, &target)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.accepting = None;
                this.follow(holds, cx);
                if holds {
                    this.end(Answer::Accept(this.text.clone()), cx);
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn reject(&mut self, cx: &mut Context<Self>) {
        if !self.is_locked(cx) {
            self.end(Answer::Reject, cx);
        }
    }

    /// Asked by the presses too: one can come before the draw that disables the buttons.
    fn is_locked(&self, cx: &App) -> bool {
        !self.asks()
            || self.relocked
            || self.accepting.is_some()
            || !self.lock.upgrade().is_some_and(|lock| lock.read(cx).open)
    }

    /// Whether the user typed something that goes with the tab. Line ends are not typed: the editor may change them.
    fn has_typed(&self, cx: &App) -> bool {
        // Answered: the tab is closing.
        if self.tab.is_none() {
            return false;
        }
        let same_ends = |text: &str| text.replace("\r\n", "\n");
        same_ends(&self.text_now(cx)) != same_ends(&self.proposed)
    }

    fn text_now(&self, cx: &App) -> Arc<str> {
        self.edit.as_ref().map_or_else(|| self.text.clone(), |edit| edit.text(cx).into())
    }

    /// The question is over without an answer here. The tab goes, unless it holds what the user typed.
    fn withdraw(&mut self, cx: &mut Context<Self>) {
        self.answer = None;
        self.accepting = None;
        if !self.has_typed(cx) {
            return self.close(cx);
        }
        if let Some(edit) = &mut self.edit {
            edit.stay();
        }
        self.notice = Notice::Over;
        cx.notify();
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(self.text_now(cx).to_string()));
    }

    fn tell(&mut self, answer: Answer) {
        if let Some(tell) = self.answer.take() {
            tell(answer);
        }
    }

    fn end(&mut self, answer: Answer, cx: &mut Context<Self>) {
        self.tell(answer);
        self.close(cx);
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if let Some((placement, key)) = self.tab.take() {
            // Closing reads the view, which is being changed now.
            cx.defer(move |cx| placement.close(key, cx));
        }
    }

    fn words(&self) -> (String, &'static str) {
        match self.notice {
            Notice::Over => text::change_is_over(self.asker, &self.shown_path),
            Notice::NotShown => text::edited_change_not_shown(&self.shown_path),
            Notice::Asking | Notice::Unsaved if self.edit.is_some() => text::editing_change(&self.shown_path),
            Notice::Asking => text::proposed(self.asker, &self.shown_path, matches!(self.base, Base::Missing)),
            Notice::Unsaved => text::change_beside_unsaved(&self.shown_path),
            Notice::Old => text::change_is_old(&self.shown_path),
        }
    }

    /// The bold words of the bar, for the behaviour tests.
    #[cfg(feature = "test-support")]
    pub fn lead(&self) -> String {
        self.words().0
    }

    /// The lines of both sides as they are drawn, for the behaviour tests.
    #[cfg(feature = "test-support")]
    pub fn drawn_text(&self, cx: &App) -> String {
        let lines = self.diff.read(cx).files().iter().flat_map(DiffFile::source_lines);
        lines.map(|(_, text)| format!("{text}\n")).collect()
    }

    /// What a chat that asks no more does, for the behaviour tests.
    #[cfg(feature = "test-support")]
    pub fn end_question(&mut self, cx: &mut Context<Self>) {
        self.withdraw(cx);
    }

    #[cfg(feature = "test-support")]
    pub fn is_edited(&self) -> bool {
        self.text != self.proposed
    }

    /// The numbers of added and of removed lines, for the behaviour tests.
    #[cfg(feature = "test-support")]
    pub fn counts(&self, cx: &App) -> (usize, usize) {
        let files = self.diff.read(cx).files();
        files.first().map_or((0, 0), |file| (file.additions(), file.deletions()))
    }
}

impl Render for ChangeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Another label under the pointer is another question: it locks anew.
        let anyway = self.notice == Notice::Unsaved;
        let key = SharedString::from(format!("change-lock-{}-{anyway}-{}", cx.entity_id(), self.round));
        let lock = window.use_keyed_state(key, cx, Lock::new);
        self.lock = lock.downgrade();
        self.relocked = false;
        let locked = self.is_locked(cx);
        let (lead, rest) = self.words();
        let icon = match self.notice {
            Notice::Asking => (IconName::GitCompare, theme::FG),
            Notice::Unsaved | Notice::Old | Notice::NotShown | Notice::Over => {
                (IconName::TriangleAlert, theme::WARNING)
            }
        };
        let buttons = div().flex().flex_none().gap(px(8.));
        let buttons = if self.notice == Notice::Over {
            buttons.child(
                Button::new("change-copy")
                    .secondary()
                    .h(px(28.))
                    .label(text::COPY_TEXT)
                    .on_click(cx.listener(|this, _, _, cx| this.copy(cx))),
            )
        } else {
            buttons
                .child(match &self.edit {
                    None => Button::new("change-edit")
                        .secondary()
                        .h(px(28.))
                        .label(text::EDIT)
                        .disabled(locked)
                        .on_click(cx.listener(|this, _, window, cx| this.start_edit(window, cx))),
                    // Accept comes back in its place, locked: a double click does not reach it.
                    Some(edit) => Button::new("change-show")
                        .primary()
                        .h(px(28.))
                        .label(text::SHOW_CHANGES)
                        .disabled(edit.is_ending())
                        .on_click(cx.listener(|this, _, window, cx| this.end_edit(window, cx))),
                })
                .children(self.edit.is_none().then(|| {
                    Button::new("change-accept")
                        .primary()
                        .h(px(28.))
                        .label(if anyway { text::ACCEPT_ANYWAY } else { text::ACCEPT })
                        .disabled(locked || self.notice == Notice::Old)
                        .on_click(cx.listener(|this, _, _, cx| this.accept(cx)))
                }))
                .child(
                    Button::new("change-reject")
                        .secondary()
                        .h(px(28.))
                        .label(text::REJECT)
                        .disabled(locked)
                        .on_click(cx.listener(|this, _, _, cx| this.reject(cx))),
                )
        };
        let bar = notice_bar(icon, lead, rest, Some(buttons.into_any_element()));
        let column = to_the_edges(div().flex().flex_col().size_full()).child(bar);
        if let Some(edit) = &self.edit {
            return column.child(edit.view());
        }
        let left = if matches!(self.base, Base::Missing) { text::NOT_ON_DISK } else { text::ON_DISK_NOW };
        let edited = if self.text != self.proposed { ", edited by you" } else { "" };
        let right = format!("Proposed by {}{edited}{}", self.asker, self.line_ends);
        column
            .child(diff_view::sides(("change-on-disk", left.into()), ("change-proposed", right.into())))
            .child(diff_view::view(&self.diff, &self.marked, true))
    }
}
