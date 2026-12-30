//! The sample component: the smallest component built exactly as docs/COMPONENTS.md says, one item kind
//! (id `sample`, name "Sample") with a plain view and one contribution to each of three points of other components. A dev-dependency of `simple-ide` only, never in `COMPONENTS`.
#![allow(clippy::result_large_err, reason = "a `Notice` is the error of a rare failure path")]

use std::path::Path;
use std::rc::Rc;

use contract::points::{Home, ItemKind, NewItem, PanelSize, SettingsPages, Shortcuts};
use contract::settings::{BottomLine, Levels, PageHost, PageLine, PageState, SettingsPage, SettingsPageKind};
use contract::shortcuts::{self, Act, Keys, PerSystem, Row, Section, ShortcutSet, WindowAct};
use contract::{Component, Contributes, ItemEnded, Notice, Point, Ports, Start, WindowParts, WorkItem};
use editor_points::{FileTypes, Highlighter, LineHighlight, LineState, Span, class};
use file_tree_points::{EntryState, FileIcon, FolderMenu, FolderMenuPart, MenuContent, MenuEntry, MenuKey};
use gpui_kit::assets::IconName as Icon;
use gpui_kit::component::{IconName, v_flex};
use gpui_kit::*;

/// The descriptor the test build's list names.
pub const COMPONENT: Component = Component {
    id: "sample",
    name: "Sample",
    icon: IconName::FolderOpen,
    written_for: 14,
    can_run: None,
    keeps: None,
    requires: &[],
    replaces: None,
    contributes: &[
        Contributes { point: ItemKind::ID, what: "Work area: Sample panels" },
        Contributes { point: FolderMenu::ID, what: "File tree folder menu: Sample entry" },
        Contributes { point: Highlighter::ID, what: "Editor highlighting: the first word of an INI line" },
        Contributes { point: FileIcon::ID, what: "File tree: the icon of .sample files" },
        Contributes { point: Shortcuts::ID, what: "Settings: the Sample section of the keyboard shortcuts" },
        Contributes { point: SettingsPages::ID, what: "Settings: the Sample page" },
    ],
    start,
};

fn start(start: &mut Start) {
    start.contribute::<ItemKind>(ItemKind {
        single_panel: false,
        id: "sample",
        name: "Sample",
        icon: Icon::File,
        least: PanelSize { w: 220., h: 140. },
        opens_with_folder: false,
        home: Home::Below,
        new_item: NewItem::Open(open),
        restore: None,
        panel_actions: &[],
    });
    start.contribute::<FolderMenu>(FolderMenuPart {
        opened: |_, _, _, _| {},
        entries: menu_entries,
        used: |_, _, _, _, _| {},
    });
    start.contribute::<Highlighter>(Highlighter {
        name: "sample",
        files: FileTypes { names: &[], extensions: &["ini"] },
        make: || Box::new(FirstWord),
    });
    start.contribute::<FileIcon>(FileIcon { names: &[], extensions: &["sample"], icon: Icon::File });
    start.contribute::<Shortcuts>(SHORTCUTS);
    start.contribute::<SettingsPages>(SettingsPageKind {
        id: "sample",
        title: "Sample",
        icon: Icon::File,
        order: 900,
        levels: Levels::Global,
        make: settings_page,
    });
}

fn settings_page(_host: &PageHost, _window: &mut Window, cx: &mut App) -> Rc<dyn SettingsPage> {
    Rc::new(SamplePage { view: cx.new(|_| SampleSettings { matches: true }) })
}

struct SamplePage {
    view: Entity<SampleSettings>,
}

impl SettingsPage for SamplePage {
    fn view(&self) -> AnyView {
        self.view.clone().into()
    }

    fn line(&self, _state: &PageState, _cx: &App) -> PageLine {
        PageLine::Usual("The sample has nothing to set.".into())
    }

    fn bottom_line(&self, _state: &PageState, _cx: &App) -> BottomLine {
        BottomLine::Hint(vec!["A page of a component.".into()])
    }

    fn search(&self, text: &str, cx: &mut App) {
        let matches = "sample".contains(&text.trim().to_lowercase());
        self.view.update(cx, |view, cx| {
            view.matches = matches;
            cx.notify();
        });
    }

    fn matches(&self, cx: &App) -> bool {
        self.view.read(cx).matches
    }
}

struct SampleSettings {
    matches: bool,
}

impl Render for SampleSettings {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        v_flex().id("sample-settings").p(px(12.)).child("Sample")
    }
}

const SHORTCUTS: ShortcutSet = ShortcutSet {
    sections: &[Section {
        id: "sample",
        name: "Sample",
        line: "Anywhere in the window. The sample's own keys.",
        order: 100,
    }],
    rows: &[Row {
        id: "new-sample",
        section: "sample",
        place: shortcuts::WINDOW,
        name: "New Sample",
        note: PerSystem::same(""),
        keys: Keys::Changeable { defaults: PerSystem::same(&[]), acts: &[Act::Window(WindowAct::NewItem("sample"))] },
    }],
    ..ShortcutSet::NONE
};

/// Colours the first word of each line, and keeps no state between lines.
struct FirstWord;

impl LineHighlight for FirstWord {
    fn initial(&self) -> LineState {
        LineState(0)
    }

    fn line(&self, text: &str, state: LineState, spans: &mut Vec<Span>) -> LineState {
        if let Some(word) = text.split_whitespace().next() {
            let start = text.len() - text.trim_start().len();
            spans.push(Span { range: start..start + word.len(), class: class::KEYWORD_CONTROL });
        }
        state
    }
}

fn menu_entries(_folder: &Path, _parts: &WindowParts, _ports: &Ports, _cx: &App) -> Vec<MenuEntry> {
    vec![MenuEntry { label: "Sample", icon: None, state: EntryState::Enabled, content: MenuContent::Act(MenuKey(1)) }]
}

fn open(
    _folder: &Path,
    _parts: &WindowParts,
    _ports: Ports,
    _ended: ItemEnded,
    cx: &mut App,
) -> Result<Box<dyn WorkItem>, Notice> {
    Ok(Box::new(SampleItem { view: cx.new(SampleView::new) }))
}

struct SampleItem {
    view: Entity<SampleView>,
}

impl WorkItem for SampleItem {
    fn title(&self) -> String {
        "Sample".into()
    }

    fn view(&self) -> AnyView {
        self.view.clone().into()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.view.read(cx).focus.clone()
    }
}

struct SampleView {
    focus: FocusHandle,
}

impl SampleView {
    fn new(cx: &mut Context<Self>) -> Self {
        Self { focus: cx.focus_handle() }
    }
}

impl Render for SampleView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        v_flex().id("sample-view").track_focus(&self.focus).p(px(12.)).child("Sample")
    }
}
