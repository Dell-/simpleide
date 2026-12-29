//! What stands in the open folder's `.side` and this installation does not know is asked about: at the opening, where
//! nothing of the project acts before, and in an open project when a write or a read finds it.

use std::collections::HashMap;

use contract::{SideChoice, SideChosen};
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::dialog::DialogId;
use workbench::arrived_text;
use workbench::places::Places;
use workbench::project_notices::{cannot_check_settings, cannot_use_settings, settings_gone, settings_restored};
use workbench::recent;
use workbench::side::SideError;
use workbench::signed::{self, Answer, Look, Versions};

use self::dialog::{Body, show};
use super::keep::LAYOUT;
use super::key_files::{KEYS, end_project_undo};
use super::*;

mod dialog;

/// How an opening may go on.
enum Checked {
    /// Everything in `.side` is known here or answered about, or the window keeps nothing.
    Known,
    /// What is known here cannot be told: nothing of `.side` is read or written, and only a path that the recent list
    /// holds already may move up in it.
    Failed { listed: bool },
}

type Answered = Box<dyn FnOnce(&mut Window, &mut App)>;

enum Moment {
    Opening(Origin),
    Open,
    /// About what was refused before, in an open project.
    Again(Answered),
}

#[derive(Clone, Copy, PartialEq)]
enum Choice {
    Restore,
    Use,
    Stay,
}

struct Question {
    dialog: DialogId,
    body: Entity<Body>,
    path: PathBuf,
    moment: Moment,
    arrived: Versions,
}

#[derive(Default)]
pub(super) struct Asking {
    question: Option<Question>,
    /// The disk is looked at, or an answer is being kept, for the open project.
    busy: bool,
    /// Nothing can be noted for this folder: no further question in this window.
    pub(super) no_more: bool,
    /// The parts that hold a file of `.side`, and what each does with an answer about it.
    holders: HashMap<&'static str, SideChosen>,
    /// The user was told that the known settings cannot be used: once per window.
    fault_told: bool,
}

impl Asking {
    /// An answer is on its way, given or still to come.
    pub(super) fn is_deciding(&self) -> bool {
        self.busy || self.question.is_some()
    }

    /// The question about what was refused is open and `concern` is among it, so a write would go over a file that the
    /// user has not answered for yet.
    pub(super) fn is_asking_again_about(&self, concern: &str) -> bool {
        self.question.as_ref().is_some_and(|question| {
            matches!(question.moment, Moment::Again(_))
                && question.arrived.files().any(|(name, _)| name == Some(concern))
        })
    }

    pub(super) fn forget_folder(&mut self) {
        self.busy = false;
        self.no_more = false;
        self.holders.clear();
    }
}

fn is_listed(places: &Places, project: &Path) -> bool {
    let (list, _) = recent::load(&recent::list_file(places));
    list.entries().iter().any(|entry| entry.path == project)
}

impl AppWindow {
    /// The user's own places; none when the window keeps nothing.
    pub(super) fn places(&self) -> Option<Places> {
        self.app_home.as_deref().map(Places::at)
    }

    pub(super) fn open_checked_side(&mut self, path: PathBuf, origin: Origin, cx: &mut Context<Self>) {
        if self.places().is_none() {
            return self.finish_opening(&path, origin, Checked::Known, cx);
        }
        self.side_pending = !self.registry.of::<SideView>().is_empty();
        self.at_opening(path, origin, signed::check, Self::looked, cx);
    }

    /// Runs `step` on the disk and goes on with what it gave, unless another folder was opened meanwhile.
    fn on_disk<T: Send + 'static>(
        &mut self,
        path: PathBuf,
        step: impl FnOnce(&Places, &Path) -> T + Send + 'static,
        then: impl FnOnce(&mut Self, PathBuf, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(places) = self.places() else { return };
        let project = path.clone();
        let done = cx.background_spawn(async move { step(&places, &project) });
        let work = self.work.clone();
        cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |this, cx| {
                // A new work area means that another folder was opened meanwhile.
                if this.work == work && !this.folder.is_gone() {
                    then(this, path, done, cx);
                }
            });
        })
        .detach();
    }

    /// A step of an opening: a failure ends it on the defaults.
    fn at_opening<T: Send + 'static>(
        &mut self,
        path: PathBuf,
        origin: Origin,
        step: impl FnOnce(&Places, &Path) -> Result<T, SideError> + Send + 'static,
        then: impl FnOnce(&mut Self, PathBuf, Origin, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let step = move |places: &Places, project: &Path| {
            step(places, project).map_err(|error| (error, is_listed(places, project)))
        };
        let go_on = move |this: &mut Self, path: PathBuf, done, cx: &mut Context<Self>| match done {
            Ok(value) => then(this, path, origin, value, cx),
            Err((error, listed)) => {
                this.tell_unusable(&path, &error, cx);
                this.finish_opening(&path, origin, Checked::Failed { listed }, cx);
            }
        };
        self.on_disk(path, step, go_on, cx);
    }

    pub(super) fn tell_unusable(&mut self, project: &Path, error: &SideError, cx: &mut Context<Self>) {
        log::warn!("cannot use the settings: {}: {}", error.path().display(), error.reason());
        // A folder that went away says nothing about the key or the record.
        if error.path() != project && !std::mem::replace(&mut self.asking.fault_told, true) {
            self.notices.push(cannot_use_settings(error, self.home.as_deref()));
            cx.notify();
        }
    }

    /// Under Settings a toast would lie behind the dimming, and it comes once: the page's button would seem dead.
    fn tell_the_page(&mut self, project: &Path, error: &SideError, cx: &mut Context<Self>) {
        let notice = cannot_use_settings(error, self.home.as_deref());
        let told = format!("{} {}", notice.title, notice.detail);
        // A folder that went away says nothing about the key or the record.
        if error.path() == project || !crate::settings::say_not_looked(self.handle, told, cx) {
            self.tell_unusable(project, error, cx);
        }
    }

    fn looked(&mut self, path: PathBuf, origin: Origin, look: Look, cx: &mut Context<Self>) {
        if let Some(error) = &look.unseen {
            self.notices.push(cannot_check_settings(&path, error));
        }
        if !look.gone.is_empty() {
            self.warn(settings_gone(&path, &look.gone));
        }
        cx.notify();
        if look.arrived.is_empty() {
            self.finish_opening(&path, origin, Checked::Known, cx);
        } else {
            self.ask(path, Moment::Opening(origin), look.arrived, cx);
        }
    }

    /// Never two questions: with the window's own one open, the next write or read asks.
    fn close_asks(&self) -> bool {
        !matches!(self.close, close_guard::Guard::Closed)
    }

    /// A write or a read of the open folder found a version that is not known here.
    pub(super) fn settings_arrived(&mut self, cx: &mut Context<Self>) {
        if self.asking.question.is_some() || self.close_asks() || self.asking.busy || self.asking.no_more {
            return;
        }
        let Some(path) = self.folder.path().map(Path::to_path_buf) else { return };
        self.asking.busy = true;
        let concerns: Vec<_> = self.asking.holders.keys().copied().chain([LAYOUT, KEYS]).collect();
        let look = |places: &Places, project: &Path| {
            let look = signed::look(places, project);
            let missing: Vec<_> = concerns.into_iter().filter(|concern| !signed::stands(project, concern)).collect();
            (look, missing)
        };
        self.on_disk(path, look, Self::looked_again, cx);
    }

    fn looked_again(
        &mut self,
        path: PathBuf,
        (look, missing): (Result<Look, SideError>, Vec<&'static str>),
        cx: &mut Context<Self>,
    ) {
        self.asking.busy = false;
        match look {
            Err(error) => self.tell_unusable(&path, &error, cx),
            // Another window answered: a file that stands there was accepted or refused, so it waits for the user's
            // next change.
            Ok(look) if look.arrived.is_empty() => {
                if look.refused.has(KEYS) {
                    self.follow_refused_keys(cx);
                }
                // Nobody asked for this window's keys to come back, so the user is told when they do.
                if missing.contains(&KEYS) {
                    self.restore_keys(true, cx);
                }
                let missing: Vec<_> = missing.into_iter().filter(|concern| *concern != KEYS).collect();
                self.write_again(&missing, cx);
                self.tell_to_read(self.asking.holders.clone(), cx);
                // A change that waited goes into the accepted file, and its keys act here.
                self.read_keys(cx);
            }
            // A close may have asked while the disk was looked at.
            Ok(look) if !self.close_asks() => self.ask(path, Moment::Open, look.arrived, cx),
            Ok(_) => {}
        }
    }

    fn ask(&mut self, path: PathBuf, moment: Moment, arrived: Versions, cx: &mut Context<Self>) {
        let words = match moment {
            Moment::Opening(_) => arrived_text::opening_question(&path, arrived.files()),
            Moment::Open => arrived_text::open_project_question(&path, arrived.files(), |concern| self.holds(concern)),
            Moment::Again(_) => arrived_text::opening_question(&path, arrived.files()),
        };
        let body = cx.new(|cx| Body {
            words,
            armed: false,
            arming: None,
            restore: cx.focus_handle(),
            accept: cx.focus_handle(),
            defaults: cx.focus_handle(),
            close: matches!(moment, Moment::Opening(_)).then(|| cx.focus_handle()),
        });
        let this = cx.weak_entity();
        let Ok(dialog) = self.handle.update(cx, |_, window, cx| show(body.clone(), this, window, cx)) else { return };
        self.asking.question = Some(Question { dialog, body, path, moment, arrived });
    }

    /// Whether this window has something of its own to write over the file of `concern`.
    fn holds(&self, concern: &str) -> bool {
        match concern {
            LAYOUT => true,
            KEYS => self.keys.has_project_keys(),
            _ => self.asking.holders.contains_key(concern),
        }
    }

    fn armed_question(&self, cx: &App) -> Option<&Question> {
        self.asking.question.as_ref().filter(|question| question.body.read(cx).armed)
    }

    fn answer_arrived(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        if self.armed_question(cx).is_none() {
            return;
        }
        let Some(Question { path, moment, arrived, .. }) = self.asking.question.take() else { return };
        window.close_dialog(cx);
        // Restore Settings refuses what arrived, and then writes over it.
        let answer = if choice == Choice::Use { Answer::Accept } else { Answer::Defaults };
        let concerns: Vec<_> = arrived.files().filter_map(|(concern, _)| concern).collect();
        if choice != Choice::Restore && concerns.contains(&KEYS) {
            end_project_undo(cx);
        }
        let keep = move |places: &Places, project: &Path| signed::answer(places, project, &arrived, answer);
        let then = match moment {
            Moment::Opening(origin) => {
                let go_on = |this: &mut Self, path: PathBuf, origin, (), cx: &mut Context<Self>| {
                    this.finish_opening(&path, origin, Checked::Known, cx);
                };
                return self.at_opening(path, origin, keep, go_on, cx);
            }
            Moment::Open => None,
            // The refusal stands already, so there is nothing to keep.
            Moment::Again(then) if choice == Choice::Stay => {
                window.defer(cx, then);
                // A change that was held for this question goes on.
                return self.read_keys(cx);
            }
            Moment::Again(then) => Some(then),
        };
        self.asking.busy = true;
        let used = choice == Choice::Use;
        // Before the answer signs: a write that found its file signed would replace what was accepted.
        let answered = self.holders_of(&concerns);
        if used {
            self.carry_to_holders(choice, &concerns, cx);
        }
        let kept = move |this: &mut Self, path: PathBuf, kept, cx: &mut Context<Self>| {
            this.asking.busy = false;
            match kept {
                Ok(()) => {
                    if !used {
                        this.carry_to_holders(choice, &concerns, cx);
                    }
                    // What Restore Settings writes is what the part holds already.
                    if choice != Choice::Restore {
                        this.tell_to_read(answered, cx);
                    }
                    this.read_keys(cx);
                }
                Err(error) => {
                    this.asking.no_more = true;
                    this.drop_project_keys(cx);
                    this.tell_unusable(&path, &error, cx);
                }
            }
            if let Some(then) = then {
                this.answered(then, cx);
            }
        };
        self.on_disk(path, keep, kept, cx);
    }

    fn answered(&self, then: Answered, cx: &mut Context<Self>) {
        let _ = self.handle.update(cx, |_, window, cx| window.defer(cx, then));
    }

    fn carry_to_holders(&mut self, choice: Choice, concerns: &[&'static str], cx: &mut Context<Self>) {
        let layout = concerns.contains(&LAYOUT);
        if choice != Choice::Restore && concerns.contains(&KEYS) {
            self.drop_waiting_keys(cx);
        }
        // Both say that the file is replaced, also after an earlier "Use These Settings" that left it alone.
        if choice != Choice::Use {
            self.leave_kept_file &= !layout;
        }
        match choice {
            Choice::Restore => self.write_again(concerns, cx),
            Choice::Use => {
                if layout {
                    self.leave_kept_file = true;
                    self.layout_pending = None;
                }
                for concern in concerns {
                    // A part that writes nothing any more has nothing for a later question.
                    if let Some(chosen) = self.asking.holders.remove(concern) {
                        cx.defer(move |cx| chosen(SideChoice::Leave, cx));
                    }
                }
            }
            // By the next change: what is on the screen now is none.
            Choice::Stay => {
                if let Some(folder) = self.folder.path().map(Path::to_path_buf).filter(|_| layout) {
                    self.take_as_kept(&folder, cx);
                }
            }
        }
    }

    fn holders_of(&self, concerns: &[&'static str]) -> HashMap<&'static str, SideChosen> {
        let holders = self.asking.holders.iter().filter(|(concern, _)| concerns.contains(concern));
        holders.map(|(concern, chosen)| (*concern, chosen.clone())).collect()
    }

    fn tell_to_read(&self, holders: HashMap<&'static str, SideChosen>, cx: &mut Context<Self>) {
        for chosen in holders.into_values() {
            cx.defer(move |cx| chosen(SideChoice::Read, cx));
        }
    }

    /// The next draw writes the layout, and each part what it holds.
    fn write_again(&mut self, concerns: &[&'static str], cx: &mut Context<Self>) {
        if concerns.contains(&LAYOUT) {
            self.kept_text.clear();
            cx.notify();
        }
        // Of keys that this window has not, the question says that they stay as they are.
        if concerns.contains(&KEYS) && self.keys.has_project_keys() {
            self.restore_keys(false, cx);
        }
        for chosen in concerns.iter().filter_map(|concern| self.asking.holders.get(concern).cloned()) {
            cx.defer(move |cx| chosen(SideChoice::Restore, cx));
        }
    }

    pub(super) fn hold_side_file(&mut self, concern: &'static str, chosen: SideChosen, cx: &mut App) {
        // Nothing of `.side` is in use for this folder, so the part keeps nothing there.
        if self.asking.no_more {
            return cx.defer(move |cx| chosen(SideChoice::Leave, cx));
        }
        self.asking.holders.insert(concern, chosen);
    }

    pub(super) fn tell_restored(&mut self, concern: &'static str, cx: &mut Context<Self>) {
        let Some(folder) = self.folder.path() else { return };
        let notice = settings_restored(folder, concern);
        self.warn(notice);
        cx.notify();
    }

    fn close_unanswered(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.armed_question(cx).is_some() {
            self.request_close(Leave::Window, window, cx);
        }
    }

    /// The folder that the question is about goes: nothing is answered.
    pub(super) fn drop_question(&mut self, cx: &mut Context<Self>) {
        let Some(Question { dialog, .. }) = self.asking.question.take() else { return };
        let handle = self.handle;
        // The window may be in its own update now.
        cx.defer(move |cx| _ = handle.update(cx, |_, window, cx| window.close_dialog_by_id(dialog, cx)));
    }

    /// The order holds: a part that is told of the folder finds its side view, and the recent list gets a path only
    /// after the check.
    fn finish_opening(&mut self, path: &Path, origin: Origin, checked: Checked, cx: &mut Context<Self>) {
        self.side_pending = false;
        let made =
            self.registry.of::<SideView>().first().copied().map(|make| make(path, &self.parts, self.ports.clone(), cx));
        (self.side, self.side_focus) = made.map(|made| (made.view, made.focus)).unzip();
        let button = self.registry.of::<SideHeaderElement>().first().copied();
        self.side_button = button.filter(|_| self.side.is_some()).map(|make| make(&self.parts, cx));
        let focus = self.side_focus.clone();
        self.work.update(cx, |work, _| {
            work.waits = false;
            work.set_side_focus(focus);
        });
        let (read, record) = match checked {
            Checked::Known => (true, true),
            Checked::Failed { listed } => (false, listed),
        };
        self.asking.no_more = !read;
        self.restore_layout(path, read, cx);
        self.use_project_keys(read.then(|| path.to_path_buf()), cx);
        self.leave_kept_file = !read;
        if record && origin == Origin::ByUser {
            self.recent.update(cx, |recent, cx| recent.opened(path.to_path_buf(), cx));
        }
        self.registry.of::<FolderOpened>().iter().for_each(|opened| opened(path, &self.parts, &self.ports, cx));
        cx.notify();
    }
}

impl AppWindow {
    /// Whether a question about arrived settings is open: what lies under it is dimmed.
    pub fn is_asking_arrived(&self) -> bool {
        self.asking.question.is_some()
    }

    /// `then` gets what of the open project is refused now; it does not run after the folder changed.
    pub fn look_refused(&mut self, then: impl FnOnce(Versions, &mut App) + 'static, cx: &mut Context<Self>) {
        let Some(path) = self.keys.project.clone() else { return };
        let looked = |this: &mut Self, path: PathBuf, look: Result<Look, SideError>, cx: &mut Context<Self>| match look
        {
            Ok(look) => cx.defer(move |cx| then(look.refused, cx)),
            Err(error) => this.tell_the_page(&path, &error, cx),
        };
        self.on_disk(path, signed::look, looked, cx);
    }

    /// Opens the question about every refused file. `then` runs when it is answered, or at once when nothing is
    /// refused any more; it does not run after the folder changed, nor when another question has the window.
    pub fn ask_refused(&mut self, then: impl FnOnce(&mut Window, &mut App) + 'static, cx: &mut Context<Self>) {
        // Not the window's folder: one that is still opening has its own question.
        let Some(path) = self.keys.project.clone() else { return };
        let looked = |this: &mut Self, path: PathBuf, look: Result<Look, SideError>, cx: &mut Context<Self>| {
            if this.asking.is_deciding() || this.asking.no_more || this.close_asks() {
                return;
            }
            match look {
                Err(error) => this.tell_the_page(&path, &error, cx),
                Ok(look) if look.refused.is_empty() => this.answered(Box::new(then), cx),
                Ok(look) => this.ask(path, Moment::Again(Box::new(then)), look.refused, cx),
            }
        };
        self.on_disk(path, signed::look, looked, cx);
    }
}

/// What the behaviour tests ask of the question; a normal build has none of it.
#[cfg(feature = "test-support")]
impl AppWindow {
    /// The `Dialog`'s lines (title, sentence, rows, paragraphs, button labels) while the question is open.
    pub fn arrived_question_lines(&self, cx: &App) -> Option<Vec<String>> {
        let words = &self.asking.question.as_ref()?.body.read(cx).words;
        let mut lines = vec![words.title.clone(), words.body.to_string()];
        lines.extend(words.rows.iter().map(|(what, path)| format!("{what} {path}")));
        lines.extend(words.more.clone());
        lines.extend(words.paragraphs.clone());
        lines.extend(words.restore.map(String::from));
        lines.extend([words.accept.to_string(), words.defaults.to_string()]);
        Some(lines)
    }

    /// The label of the button that has the focus while the question is open; "close" for its x.
    pub fn arrived_question_focus(&self, window: &Window, cx: &App) -> Option<String> {
        let body = self.asking.question.as_ref()?.body.read(cx);
        let restore = body.words.restore.map(|label| (&body.restore, label));
        let close = body.close.as_ref().map(|focus| (focus, "close"));
        let buttons = [(&body.accept, body.words.accept), (&body.defaults, body.words.defaults)];
        let mut buttons = restore.into_iter().chain(buttons).chain(close);
        buttons.find(|(focus, _)| focus.is_focused(window)).map(|(_, label)| label.to_string())
    }
}
