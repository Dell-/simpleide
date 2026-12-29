//! The page "File Tree" of Settings: the two switches and the list of what the tree hides, for the user and for a project.

mod editing;
mod list;
mod reset;
#[cfg(feature = "test-support")]
pub(crate) mod test_support;
mod view;

use std::collections::HashMap;
use std::rc::Rc;

use contract::settings::{
    BottomLine, Levels, PageHost, PageLine, PageState, Refused, SettingsLevel, SettingsPage, SettingsPageKind,
};
use contract::WindowParts;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::dialog::DialogId;
use gpui_kit::*;

use crate::hidden_files::{HIDDEN, HiddenFiles, MadeIn};
use editing::Adding;

pub(crate) const KIND: SettingsPageKind = SettingsPageKind {
    id: "file-tree",
    title: "File Tree",
    icon: Lucide::FolderTree,
    order: 200,
    levels: Levels::GlobalAndProject { file: HIDDEN },
    make,
};

const HINT: &str = "A name hides it in every folder, /docs/old hides one entry, *.log what fits it.";
/// The width under which the sentences are the short ones, as on Keyboard Shortcuts.
const FULL_FROM: Pixels = px(992.);

fn make(host: &PageHost, _window: &mut Window, cx: &mut App) -> Rc<dyn SettingsPage> {
    let hidden = crate::hidden_files(&host.parts, &host.ports, cx);
    let undo = host.undo.clone();
    let page = cx.new(|cx| Page::new(hidden, host.parts.clone(), undo, cx));
    #[cfg(feature = "test-support")]
    test_support::remember(&page, cx);
    Rc::new(FileTreePage(page))
}

pub(crate) struct Page {
    hidden: Entity<HiddenFiles>,
    /// Where the window's tree is, for Pick in Tree.
    parts: WindowParts,
    level: SettingsLevel,
    project: SharedString,
    /// The text of the search in lower case.
    typed: String,
    adding: Option<Adding>,
    /// Alive while Reset All asks.
    question: WeakEntity<reset::Question>,
    question_dialog: Option<DialogId>,
    undo: FocusHandle,
    scroll: ScrollHandle,
    /// Of the buttons, by their ids.
    stops: HashMap<SharedString, FocusHandle>,
}

impl Page {
    fn new(hidden: Entity<HiddenFiles>, parts: WindowParts, undo: FocusHandle, cx: &mut Context<Self>) -> Self {
        cx.observe(&hidden, |_, _, cx| cx.notify()).detach();
        Self {
            hidden,
            parts,
            level: SettingsLevel::Global,
            project: SharedString::default(),
            typed: String::new(),
            adding: None,
            question: WeakEntity::new_invalid(),
            question_dialog: None,
            undo,
            scroll: ScrollHandle::new(),
            stops: HashMap::new(),
        }
    }

    fn stop(&mut self, id: impl Into<SharedString>, cx: &mut Context<Self>) -> FocusHandle {
        self.stops.entry(id.into()).or_insert_with(|| cx.focus_handle().tab_stop(true)).clone()
    }

    fn is_project(&self) -> bool {
        self.level == SettingsLevel::Project
    }

    fn close_open(&mut self, cx: &mut Context<Self>) -> bool {
        let was = self.adding.take().is_some();
        if was {
            cx.notify();
        }
        was
    }
}

struct FileTreePage(Entity<Page>);

impl SettingsPage for FileTreePage {
    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    fn shown(&self, _window: &mut Window, cx: &mut App) {
        let hidden = self.0.read(cx).hidden.clone();
        hidden.update(cx, |hidden, cx| hidden.read(cx));
    }

    fn state_changed(&self, state: &PageState, window: &mut Window, cx: &mut App) {
        self.0.update(cx, |page, cx| {
            // What is open was made for the side or the project that is left.
            if page.level != state.level || page.project != state.project {
                page.close_open(cx);
                page.close_question(window, cx);
            }
            page.level = state.level;
            page.project = state.project.clone();
            cx.notify();
        });
    }

    fn line(&self, state: &PageState, cx: &App) -> PageLine {
        if let Some(fault) = self.0.read(cx).hidden.read(cx).fault(state.level) {
            return PageLine::CannotRead(fault.clone());
        }
        let (project, compact) = (&state.project, state.size.width < FULL_FROM);
        let not_used = |text: String| PageLine::NotUsed(text.into());
        if state.level == SettingsLevel::Global {
            return PageLine::Usual("Used in every project, unless the project says otherwise.".into());
        }
        match state.refused {
            Refused::Own if compact => not_used("The list that arrived is not used.".to_owned()),
            Refused::Own => {
                not_used(format!("The list that arrived in {project} is not used. A change here replaces its file."))
            }
            Refused::Others if compact => not_used("Other arrived settings are not used.".to_owned()),
            Refused::Others => {
                not_used(format!("Settings that arrived in {project} are not used. Its list is not among them."))
            }
            Refused::No if compact => PageLine::Usual(format!("Only in {project}. Shared in its .side/{HIDDEN}.").into()),
            Refused::No => PageLine::Usual(
                format!("Only in {project}, over the global list. Kept in its .side/{HIDDEN} for everyone who uses it.").into(),
            ),
        }
    }

    fn bottom_line(&self, _state: &PageState, cx: &App) -> BottomLine {
        match self.0.read(cx).hidden.read(cx).said_in(MadeIn::Settings) {
            Some(said) => {
                BottomLine::Said { text: said.text.clone(), failed: said.failed, undo: said.offers_undo() }
            }
            None => BottomLine::Hint(vec![HINT.into()]),
        }
    }

    fn undo(&self, window: &mut Window, cx: &mut App) {
        self.0.update(cx, |page, cx| {
            page.hidden.update(cx, |hidden, cx| hidden.undo(cx));
            // Undo goes with its message.
            let add = page.stop("tree-list-add", cx);
            window.focus(&add, cx);
        });
    }

    fn controls(&self, _state: &PageState, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        Some(self.0.update(cx, |page, cx| page.controls(window, cx).into_any_element()))
    }

    fn search(&self, text: &str, cx: &mut App) {
        self.0.update(cx, |page, cx| {
            page.typed = text.trim().to_lowercase();
            cx.notify();
        });
    }

    fn matches(&self, cx: &App) -> bool {
        let page = self.0.read(cx);
        page.typed.is_empty() || page.finds_anything(cx)
    }

    fn go_to(&self, _group: Option<usize>, cx: &mut App) {
        self.0.read(cx).scroll.set_offset(Point::default());
    }

    fn escape(&self, window: &mut Window, cx: &mut App) -> bool {
        self.0.update(cx, |page, cx| {
            let closed = page.close_open(cx);
            if closed {
                let opener = page.stop("tree-list-add", cx);
                window.focus(&opener, cx);
            }
            closed
        })
    }

    fn is_asking(&self, cx: &App) -> bool {
        self.0.read(cx).is_asking()
    }
}
