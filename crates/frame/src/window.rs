//! The window: title bar, side bar with the folder header and the side view, the work area with the items' tabs.

use std::cell::Cell;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use contract::points::{FolderOpened, ItemKind, SideHeaderElement, SideView, TitleBarElement};
use contract::{FolderGone, ItemEnded, Ports, RestartFacts, Saved, WindowParts, WindowRestart};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use layout::{ItemId, KindId};
use workbench::project_list::Rows;
use workbench::{Folder, Notice, Notices, RecentChoice, TitleBarText, display_path};

use crate::kinds::Kinds;
use crate::project_list::{Chosen, Emptied, ProjectList};
use crate::recent::checks::{CheckEvent, Checker};
use crate::recent::{LocalTime, Origin, ProjectsSetup, Recent, RecentEvent};
use crate::registry::{Launch, Registry};
use crate::shortcuts::Shortcuts;
use crate::work_area::{NewAt, WorkArea, WorkAreaEvent};
use close_guard::Leave;

#[cfg(feature = "test-support")]
mod queries;
#[cfg(feature = "test-support")]
pub use queries::{DrawnLine, DrawnNotice, DrawnProject, OpenProjectButton, ShownNotice, ShownPopup, ShownProject};
mod acts;
mod arrived;
mod close_guard;
mod files;
mod items;
mod keep;
mod key_files;
pub(crate) use key_files::KEYS;
mod open_files;
mod open_folder;
mod placement;
use items::frame_notice;
mod popup;
mod ports;
mod screens;
mod side_line;
mod start_screen;
pub(crate) use files::hand_over;
pub(crate) use popup::POPUP_WIDTH;
pub(crate) use screens::outlined_button;
#[cfg(feature = "test-support")]
pub(crate) use popup::popup_list_height;
pub(crate) use start_screen::column_width;
#[cfg(feature = "test-support")]
pub(crate) use start_screen::list_height;

/// The gear's tooltip and name, and the window's heading.
pub(crate) const SETTINGS: &str = "Settings";
/// The header button's tooltip and name.
const OPEN_PROJECT: &str = "Open Project…";

/// The keys in force and what of `.side` is refused may differ now: an answer about it, or its end without one, is
/// followed by this.
pub struct SideSettled;

impl EventEmitter<SideSettled> for AppWindow {}

/// What the frame knows about its own start: the incoming end of the restart handshake and the title's version. A
/// part's own configuration is not here.
pub struct WindowSetup {
    /// This window's own version, shown after the app's name in the title.
    pub own_version: String,
    /// The file `Restart` gave this process (`--restart-file`): removed after the first frame.
    pub restart_file: Option<PathBuf>,
}

pub type StartInstance = Rc<dyn Fn(&Path) -> std::io::Result<()>>;

/// The focus of the four buttons: the gear, Open Project…, Open Folder… of the gone folder and of the start.
struct OpenFocus {
    settings: FocusHandle,
    project: FocusHandle,
    gone: FocusHandle,
    primary: FocusHandle,
}

impl OpenFocus {
    fn new(cx: &mut Context<AppWindow>) -> Self {
        let stop = |cx: &mut Context<AppWindow>| cx.focus_handle().tab_stop(true);
        Self { settings: stop(cx), project: stop(cx), gone: stop(cx), primary: stop(cx) }
    }
}

pub struct AppWindow {
    start_instance: StartInstance,
    folder: Folder,
    notices: Notices,
    /// What a part's notices carry beyond the model: the tone and the buttons.
    marks: Vec<crate::notices_view::NoticeMarks>,
    registry: Registry,
    /// The side bar's view of the open folder, from the first `SideView` contribution; none with no folder, with the
    /// folder gone or with no component that has one.
    side: Option<AnyView>,
    /// The handle the side view's maker gave, to focus the view.
    side_focus: Option<FocusHandle>,
    /// The side view waits for the check of `.side`: the side bar is drawn with its header alone.
    side_pending: bool,
    /// What a part put in the side bar's header, made and dropped with `side`.
    side_button: Option<AnyView>,
    /// The side bar's width in pixels; its right edge is dragged to change it.
    side_width: f32,
    side_drag: bool,
    /// The layout as last kept, and whether a kept one is being brought back.
    kept_text: String,
    layout_pending: Option<(PathBuf, String)>,
    layout_writing: bool,
    /// The user was told that the layout cannot be saved: once per window.
    layout_notice_shown: bool,
    restoring: bool,
    /// The last reading of the folder's kept file says to leave the file as it is.
    leave_kept_file: bool,
    kinds: Kinds,
    /// What the parts keep for this window (AR-7); it goes with the window.
    parts: Rc<WindowParts>,
    /// The window's own ports, handed to every maker.
    ports: Ports,
    work: Entity<WorkArea>,
    recent: Entity<Recent>,
    projects: Entity<ProjectList>,
    keys: key_files::KeyFiles,
    /// The Open Project popup while it is open.
    popup: Option<popup::ProjectPopup>,
    time: Arc<dyn LocalTime>,
    checker: Entity<Checker>,
    /// What the command-line folder counts as.
    origin: Origin,
    first_frame_stamped: bool,
    launch_notices: Vec<Notice>,
    home: Option<PathBuf>,
    open_focus: OpenFocus,
    /// Where Open Project… was drawn last: its popup stands under it.
    project_at: Rc<Cell<Bounds<Pixels>>>,
    /// What the parts put at the title bar's right end, in component-id order.
    title_elements: Vec<AnyView>,
    /// The window's handle: the restart port's test query and the question of opening a project here read it.
    handle: AnyWindowHandle,
    /// The window's own close question.
    close: close_guard::Guard,
    asking: arrived::Asking,
    /// The file `Restart` gave this process: removed after the first frame.
    restart_file: Option<PathBuf>,
    /// This window's own version, shown after the app's name in the title.
    version: String,
    /// The program's own folder in the HOME; none when it is unavailable.
    app_home: Option<PathBuf>,
    /// Takes the files the program is started with while this folder is open.
    listener: Option<window_link::Listener>,
    listening: Task<()>,
    /// They wait for the tabs of the folder.
    files_to_show: Vec<PathBuf>,
    /// The focus as the last draw began.
    #[cfg(feature = "test-support")]
    focus_at_draw: Option<FocusHandle>,
}

impl AppWindow {
    /// Open a window using the launch installed during process initialization.
    pub fn from_prepared_launch(
        folder_arg: Option<OsString>,
        start_instance: StartInstance,
        setup: WindowSetup,
        projects: ProjectsSetup,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let launch = cx.global::<Launch>().clone();
        Self::with_launch(&launch, folder_arg, start_instance, setup, projects, window, cx)
    }

    /// Open a window from the prepared process launch.
    pub fn with_launch(
        launch: &Launch,
        folder_arg: Option<OsString>,
        start_instance: StartInstance,
        setup: WindowSetup,
        projects: ProjectsSetup,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let registry = launch.start();
        let launch_notices = launch.initial_notices();
        let kinds = Kinds::new(registry.of::<ItemKind>());
        let has_side_view = !registry.of::<SideView>().is_empty();
        // The process exits with the window; ending what the parts hold is not left to the entities' drop.
        let this = cx.weak_entity();
        close_guard::watch(this.clone(), window, cx);
        acts::watch(this.clone(), window, cx);
        let WindowSetup { own_version: version, restart_file } = setup;
        let parts = Rc::new(WindowParts::new());
        let restart = Self::restart_port_of(this.clone(), window.window_handle());
        let notices = Self::notice_port_of(this.clone());
        let folder_gone = FolderGone::new({
            let this = this.clone();
            move |cx| {
                let _ = this.update(cx, |this, cx| this.folder_gone(cx));
            }
        });
        let clock = Self::clock_of(&projects);
        let open_file = Self::open_file_of(this.clone());
        let terminals = Self::terminal_port_of(this.clone(), &registry, &parts);
        let open_files = Self::open_files_port(cx);
        let ports = Ports {
            open_file,
            notices,
            folder_gone,
            contributions: registry.contributions(),
            clock,
            terminals,
            open_files,
            launch: registry.shared_facts(),
            side_files: Self::side_files_port(this.clone()),
        };
        let title_elements =
            registry.of::<TitleBarElement>().iter().map(|make| make(&parts, &ports, restart.clone(), cx)).collect();
        cx.observe_global::<contract::renames::TerminalHere>(|this: &mut Self, cx| {
            let asked = cx.global::<contract::renames::TerminalHere>().log.last().cloned();
            let Some((folder, line)) = asked else { return };
            if this.folder.is_gone() || !this.folder.path().is_some_and(|open| folder.starts_with(open)) {
                return;
            }
            let kinds = this.kinds.clone();
            let Some(kind) = kinds.all().iter().find(|kind| kind.opens_with_folder).map(|kind| kind.id) else { return };
            let target = this.work.read(cx).first_panel_of(kind).map_or(NewAt::Open, NewAt::Tab);
            let made = this.add_item(kind, folder, target, None, cx);
            let shell = made.and_then(|item| this.work.read(cx).terminal_of(item));
            if let (Some(shell), Some(line)) = (shell, line) {
                let terminals = this.ports.terminals.clone();
                // The port reads this window. The terminal keeps the line until its shell is there.
                cx.defer(move |cx| {
                    if terminals.paste(&shell, &line, cx).is_ok() {
                        let _ = terminals.enter(&shell, cx);
                    }
                });
            }
        })
        .detach();
        let home = registry.facts().var("HOME").map(PathBuf::from);
        let keys = key_files::KeyFiles::new(projects.places.clone());
        let recent = cx.new(|_| Recent::new(projects.places, projects.list_read_in_run, projects.clock, home.clone()));
        cx.subscribe(&recent, |this, _, event: &RecentEvent, cx| {
            match event {
                RecentEvent::Notice(notice) => {
                    this.notices.push(notice.clone());
                }
                RecentEvent::Changed => this.check_list(cx),
                RecentEvent::Removed => {}
            }
            cx.notify();
        })
        .detach();
        let checker = cx.new(|_| Checker::new(projects.check));
        cx.subscribe(&checker, |this, _, event: &CheckEvent, cx| {
            if let CheckEvent::Chosen(checked) = event {
                this.chosen_checked(checked.clone(), cx);
            }
        })
        .detach();
        let time = projects.time;
        let list = cx
            .new(|cx| ProjectList::new(recent.clone(), checker.clone(), home.clone(), None, time.clone(), window, cx));
        cx.subscribe(&list, |this, _, Chosen(path), cx| {
            this.checker.update(cx, |checker, cx| checker.choose(path.clone(), cx))
        })
        .detach();
        // The last row is removed: the empty screen shows, with the focus on Open Folder….
        cx.subscribe_in(&list, window, |this, _, _: &Emptied, window, cx| window.focus(&this.open_focus.primary, cx))
            .detach();
        cx.observe(&list, |_, _, cx| cx.notify()).detach();
        let mut this = Self {
            start_instance,
            folder: Folder::default(),
            notices: Notices::default(),
            marks: Vec::new(),
            registry,
            side: None,
            side_button: None,
            side_focus: None,
            side_pending: false,
            side_width: 280.,
            side_drag: false,
            kept_text: String::new(),
            layout_pending: None,
            layout_writing: false,
            layout_notice_shown: false,
            restoring: false,
            leave_kept_file: false,
            work: Self::new_work(&kinds, has_side_view, cx),
            kinds,
            parts,
            ports,
            recent,
            projects: list,
            keys,
            popup: None,
            time,
            checker,
            origin: projects.origin,
            first_frame_stamped: false,
            launch_notices,
            home,
            open_focus: OpenFocus::new(cx),
            project_at: Rc::default(),
            title_elements,
            restart_file,
            handle: window.window_handle(),
            close: close_guard::Guard::default(),
            asking: Default::default(),
            version,
            app_home: launch.app_home(),
            listener: None,
            listening: Task::ready(()),
            files_to_show: Vec::new(),
            #[cfg(feature = "test-support")]
            focus_at_draw: None,
        };
        // The no-folder screen is where the user starts: Enter on its button opens the dialog, with a list
        // the search field takes the focus. A list that arrives later never moves it.
        let projects = this.projects.read(cx);
        let start = if projects.has_projects(cx) { projects.focus_handle(cx) } else { this.open_focus.primary.clone() };
        window.focus(&start, cx);
        cx.observe_keystrokes(|_, _, window, cx| theme::note_input(true, window, cx)).detach();
        // The checks run at a showing of the list and when the window gets the focus back.
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.check_list(cx);
                this.read_keys(cx);
            }
        })
        .detach();
        this.check_list(cx);
        this.follow_keys(cx);
        if let Some(arg) = folder_arg {
            this.open_argument(arg, cx);
        }
        this
    }

    /// The folder dialog could not be shown or gave no answer: a toast, naming the list when it has a row to choose.
    pub fn dialog_failed(&mut self, reason: &str, cx: &mut Context<Self>) {
        self.notices.push(Notice::cannot_show_folder_dialog(reason, self.recent_choice(cx)));
        cx.notify();
    }

    /// Whether the list holds a row to choose now: not known to be missing, and not this window's own project.
    fn recent_choice(&self, cx: &App) -> RecentChoice {
        let list = self.recent.read(cx).list();
        let checks = self.checker.read(cx).states();
        RecentChoice::of(&Rows::new(list, "", self.home.as_deref(), self.folder.path(), checks))
    }

    /// The work area asks for what needs the window as events.
    fn new_work(kinds: &Kinds, side_view: bool, cx: &mut Context<Self>) -> Entity<WorkArea> {
        let work = cx.new(|cx| WorkArea::new(kinds.clone(), side_view, cx));
        cx.subscribe(&work, |this, _, event: &WorkAreaEvent, cx| match event {
            WorkAreaEvent::New(kind, target) => this.new_item(*kind, *target, cx),
            WorkAreaEvent::Act(item, action) => this.act_on(*item, action, cx),
            WorkAreaEvent::Close(item) => this.close_tab(*item, cx),
            WorkAreaEvent::CloseTabs(closing) => this.leave_after_question(Leave::Tabs(closing.clone()), cx),
        })
        .detach();
        Self::follow_open_files(&work, cx);
        work
    }

    /// The one place where the window takes a checked folder and records the opening.
    fn open_here(&mut self, path: PathBuf, origin: Origin, cx: &mut Context<Self>) {
        (self.side, self.side_button, self.side_focus) = (None, None, None);
        self.work.update(cx, |work, cx| work.end_items(cx));
        let work = Self::new_work(&self.kinds, !self.registry.of::<SideView>().is_empty(), cx);
        let replaced = std::mem::replace(&mut self.work, work);
        self.work.update(cx, |work, cx| work.number_after(replaced.read(cx)));
        self.work.update(cx, |work, _| {
            work.set_roots(&path, self.home.clone());
            work.waits = true;
        });
        self.kept_text.clear();
        self.restoring = true;
        self.drop_question(cx);
        self.asking.forget_folder();
        self.drop_project_keys(cx);
        self.listen_for_files(&path, cx);
        self.folder.open(path.clone());
        self.open_checked_side(path, origin, cx);
        cx.notify();
    }

    fn open_folder_items(&mut self, path: &Path, cx: &mut Context<Self>) {
        let kinds = self.kinds.clone();
        for kind in kinds.all().iter().filter(|kind| kind.opens_with_folder) {
            self.add_item(kind.id, path.to_path_buf(), NewAt::Open, None, cx);
        }
    }

    /// The side view (the tree and its watch) goes, the window stays; + and Restart Terminal are disabled.
    fn folder_gone(&mut self, cx: &mut Context<Self>) {
        self.folder.mark_gone();
        self.work.update(cx, |work, cx| work.set_gone(true, cx));
        self.side = None;
        self.side_button = None;
        self.side_focus = None;
        self.side_pending = false;
        self.drop_question(cx);
        self.drop_project_keys(cx);
        self.work.update(cx, |work, _| {
            work.waits = false;
            work.set_side_focus(None);
        });
        cx.notify();
    }
}

impl AppWindow {
    /// The one constructor of the window's restart port; the title-bar elements and the test query use it. Closing is
    /// as always: the window's close ends what the parts hold.
    fn restart_port_of(this: WeakEntity<Self>, handle: AnyWindowHandle) -> WindowRestart {
        let (facts, folder, save) = (this.clone(), this.clone(), this);
        WindowRestart::new(
            move |cx| {
                let asked = facts.update(cx, |this, cx| this.restart_facts(cx));
                asked.unwrap_or_else(|_| Task::ready(RestartFacts::default()))
            },
            move |cx| folder.read_with(cx, |this, _| this.usable_folder()).ok().flatten(),
            move |cx| save.update(cx, |this, cx| this.save_all(cx)).unwrap_or_else(|_| Task::ready(Saved::Done)),
            move |cx| {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            },
        )
    }
}

impl AppWindow {
    pub fn dismiss_notice(&mut self, id: u64, cx: &mut Context<Self>) {
        self.notices.dismiss(id);
        cx.notify();
    }

    /// The open folder's path as the user knows it, with `~` for the home folder.
    fn folder_path_text(&self) -> String {
        self.folder.path().map(|p| display_path(p, self.home.as_deref())).unwrap_or_default()
    }

    /// The title bar's own area: the gear and Open Project… at the left end, the title centred, the pill at the right end.
    /// The row is absolute so the bar's width never depends on the text; the right part never shrinks below the pill, so a long title moves
    /// left and then cuts the folder name.
    fn title_row(
        &self,
        title: TitleBarText,
        settings: impl IntoElement,
        project: Option<impl IntoElement>,
    ) -> impl IntoElement {
        div().relative().flex_1().h_full().child(
            h_flex()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .text_size(px(12.))
                .text_color(rgb(theme::FG_MUTED))
                .child(h_flex().flex_1().h_full().gap(px(4.)).child(settings).children(project))
                .child(
                    h_flex()
                        .min_w_0()
                        .children(title.folder.map(|folder| {
                            div()
                                .id("title-folder")
                                .test_support()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                // The slack of a cut name falls on its left, so "…" meets the app name's space.
                                .text_right()
                                .child(folder)
                        }))
                        .child(div().id("title-app").test_support().flex_none().whitespace_nowrap().child(title.app)),
                )
                .child(h_flex().flex_1().justify_end().h_full().children(self.title_elements.clone())),
        )
    }

    /// The first frame is drawn: the restart file has been read, so it goes (it is the new window's "I am up").
    fn remove_restart_file(&mut self, cx: &mut Context<Self>) {
        let Some(file) = self.restart_file.take() else { return };
        cx.background_spawn(async move {
            if let Err(error) = std::fs::remove_file(&file) {
                log::warn!("cannot remove {}: {error}", file.display());
            }
        })
        .detach();
    }

    fn right_area(&self) -> impl IntoElement {
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(rgb(theme::BG_WINDOW_BAR))
            .when(self.side_bar_drawn(), |area| area.pr(px(theme::PANEL_EDGE_INSET)).pb(px(theme::PANEL_EDGE_INSET)))
            .child(self.work.clone())
    }
}

impl Render for AppWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.keep_layout(cx);
        #[cfg(feature = "test-support")]
        {
            self.focus_at_draw = window.focused(cx);
        }
        if !self.first_frame_stamped {
            self.first_frame_stamped = true;
            contract::probe::stamp("first_frame", cx);
            self.remove_restart_file(cx);
            self.recent.update(cx, |recent, cx| recent.first_frame(cx));
            let notices = std::mem::take(&mut self.launch_notices);
            if !notices.is_empty() {
                let this = cx.weak_entity();
                cx.defer(move |cx| {
                    let _ = this.update(cx, |this, cx| {
                        for notice in notices {
                            this.notices.push(notice);
                        }
                        cx.notify();
                    });
                });
            }
        }
        let title = self.folder.title_bar(&self.version);
        let settings = self.settings_button(window, cx);
        let project = self.project_button(window, cx);
        let side = self.side_bar_drawn().then(|| match self.side.clone() {
            Some(side) => side.into_any_element(),
            None if self.folder.is_gone() => self.gone(window, cx).into_any_element(),
            None => div().into_any_element(),
        });
        let body = match side {
            Some(content) => h_flex()
                .size_full()
                .items_stretch()
                .child(self.side_bar(content))
                .child(self.side_line(cx))
                .child(self.right_area())
                .into_any_element(),
            // No component has a side view: the terminals fill the window.
            None if self.folder.path().is_some() => self.right_area().into_any_element(),
            None => self.no_folder(window, cx).into_any_element(),
        };
        v_flex()
            // The place of the keys that act wherever the focus is in the window; a dialog is drawn outside it.
            .key_context("Window")
            .size_full()
            .relative()
            .when(self.side_drag, |d| d.cursor_col_resize())
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.work.update(cx, |work, cx| work.escape(cx));
                }
            }))
            .bg(rgb(theme::BG_MAIN))
            .text_color(rgb(theme::FG))
            // First, so that Tab from it goes to the first stop and Shift+Tab to the last, as with nothing focused.
            .child(div().track_focus(&Shortcuts::anchor(cx)))
            .child(
                close_guard::title_bar(cx.weak_entity())
                    .h(px(30.))
                    .bg(rgb(theme::BG_WINDOW_BAR))
                    .child(self.title_row(title, settings, project)),
            )
            .child(theme::note_presses())
            .child(self.follow_side_line(cx))
            .child(div().flex_1().min_h_0().child(body))
            .children(self.popup_view(window, cx))
            .children(self.toast_stack(window, cx))
    }
}
