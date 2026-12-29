//! The keyboard shortcuts of the build: the rows the frame and the parts give, as sections and one key table per system.

pub(crate) mod actions;
mod binder;
mod merge;
mod rows;

use std::path::PathBuf;

use contract::shortcuts::{ANYWHERE, By, Keys, More, PerSystem, Place, Row, ShortcutSet, Shown, WINDOW};
use gpui_kit::{App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Global, KeyBinding, Subscription};
use workbench::shortcuts::{self as model, Edit, Fault, Kind, Layout, Level, Levels, PlaceRule, System, Table};

pub(crate) use binder::clear;
use merge::{Merged, SectionRows, merge};

/// The keys file of a level that could not be read, as "{path}: {reason}".
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct Unreadable {
    pub(crate) global: Option<String>,
    pub(crate) project: Option<String>,
}

/// Whose level `Levels::project` is.
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) enum ProjectSide {
    #[default]
    NoFolder,
    /// A folder is open, and its `.side` is not in use.
    NotUsed,
    Of(PathBuf),
}

pub(crate) struct Shortcuts {
    sections: Vec<SectionRows>,
    tables: PerSystem<Table>,
    faults: Vec<(System, Fault)>,
    left_out: Vec<&'static str>,
    places: Vec<&'static Place>,
    more: Vec<&'static More>,
    system: System,
    layout: Layout,
    /// The bindings no row replaces, taken once: each bind starts from them.
    kept: Vec<KeyBinding>,
    levels: Levels,
    project: ProjectSide,
    unreadable: Unreadable,
    undo: Vec<Edit>,
    /// How many changes were made: whoever offers the undo offers it only while its change is the last one.
    made: u64,
    /// The level of the last change.
    changed: Level,
    /// What `made` was for the last change whose undo was ended: its message goes too.
    ended: u64,
}

struct Installed {
    shortcuts: Entity<Shortcuts>,
    anchor: FocusHandle,
    _layout_changes: Subscription,
}

impl Global for Installed {}

/// For the file of that level.
pub(crate) enum ShortcutsEvent {
    Changed(Level, Vec<Edit>),
}

impl EventEmitter<ShortcutsEvent> for Shortcuts {}

/// Binds the frame's rows with the parts' `given`, as `system` has them. Once per process, after every other
/// binding is made.
pub(crate) fn install(given: &[ShortcutSet], system: System, cx: &mut App) {
    let mut shortcuts = Shortcuts::new(given);
    for (system, fault) in &shortcuts.faults {
        log::warn!("shortcuts ({system:?}): {fault:?}");
    }
    for row in &shortcuts.left_out {
        log::warn!("shortcuts: `{row}` names a section or a row the build does not have");
    }
    shortcuts.system = system;
    shortcuts.layout = active_layout(system, cx);
    shortcuts.kept = binder::keep(&shortcuts, cx);
    binder::bind(&shortcuts, cx);
    let shortcuts = cx.new(|_| shortcuts);
    let _layout_changes = cx.on_keyboard_layout_change(|cx| {
        Shortcuts::of(cx).update(cx, |this, cx| this.set_layout(active_layout(this.system, cx), cx));
    });
    let anchor = cx.focus_handle();
    cx.set_global(Installed { shortcuts, anchor, _layout_changes });
}

fn active_layout(system: System, cx: &App) -> Layout {
    Layout::of(system, cx.keyboard_layout().name())
}

impl Shortcuts {
    /// `given`: the parts' sets, in component-id order.
    pub(crate) fn new(given: &[ShortcutSet]) -> Self {
        let sets: Vec<ShortcutSet> = [rows::FRAME].iter().chain(given).copied().collect();
        let merged = merge(&sets);
        let mut faults = Vec::new();
        let mut table = |system| {
            let (table, found) = table(system, &merged);
            faults.extend(found.into_iter().map(|fault| (system, fault)));
            table
        };
        let tables =
            PerSystem { macos: table(System::Macos), windows: table(System::Windows), linux: table(System::Linux) };
        let Merged { sections, places, more, left_out } = merged;
        let (system, layout) = (workbench::shortcuts::System::HERE, Layout::default());
        let (kept, levels) = (Vec::new(), Levels::default());
        Self {
            tables,
            faults,
            sections,
            places,
            more,
            left_out,
            system,
            layout,
            kept,
            levels,
            project: ProjectSide::default(),
            unreadable: Unreadable::default(),
            undo: Vec::new(),
            made: 0,
            changed: Level::Default,
            ended: 0,
        }
    }

    pub(crate) fn of(cx: &App) -> Entity<Shortcuts> {
        cx.global::<Installed>().shortcuts.clone()
    }

    pub(crate) fn system(&self) -> System {
        self.system
    }

    /// The page's sections in order; one without a row is not among them.
    pub(crate) fn sections(&self) -> &[SectionRows] {
        &self.sections
    }

    pub(crate) fn places(&self) -> &[&'static Place] {
        &self.places
    }

    pub(crate) fn table(&self, system: System) -> &Table {
        match system {
            System::Macos => &self.tables.macos,
            System::Windows => &self.tables.windows,
            System::Linux => &self.tables.linux,
        }
    }

    pub(crate) fn levels(&self) -> &Levels {
        &self.levels
    }

    pub(crate) fn project(&self) -> &ProjectSide {
        &self.project
    }

    pub(crate) fn unreadable(&self) -> &Unreadable {
        &self.unreadable
    }

    pub(crate) fn set_unreadable(&mut self, unreadable: Unreadable, cx: &mut Context<Self>) {
        if self.unreadable != unreadable {
            self.unreadable = unreadable;
            cx.notify();
        }
    }

    /// The open project as the page names it; empty without one.
    pub(crate) fn project_name(&self) -> String {
        let ProjectSide::Of(folder) = &self.project else { return String::new() };
        folder.file_name().unwrap_or(folder.as_os_str()).to_string_lossy().into_owned()
    }

    pub(crate) fn set_project(&mut self, project: ProjectSide, cx: &mut Context<Self>) {
        if self.project != project {
            self.project = project;
            cx.notify();
        }
    }

    pub(crate) fn layout(&self) -> Layout {
        self.layout
    }

    /// The focus of a window where nothing else has it.
    pub(crate) fn anchor(cx: &App) -> FocusHandle {
        cx.global::<Installed>().anchor.clone()
    }

    /// `handle`, unless it is the anchor: to whoever gives a focus back, the anchor is nothing.
    pub(crate) fn real_focus(handle: Option<FocusHandle>, cx: &App) -> Option<FocusHandle> {
        handle.filter(|handle| *handle != cx.global::<Installed>().anchor)
    }

    pub(crate) fn set_layout(&mut self, layout: Layout, cx: &mut Context<Self>) {
        if self.layout != layout {
            self.layout = layout;
            self.rebind(cx);
        }
    }

    /// What the files say; no change is told.
    pub(crate) fn set_levels(&mut self, levels: Levels, cx: &mut Context<Self>) {
        if self.levels != levels {
            self.levels = levels;
            self.rebind(cx);
        }
    }

    /// Puts `edits` in force at once and tells them; the answer undoes them.
    pub(crate) fn change(&mut self, at: Level, edits: Vec<Edit>, cx: &mut Context<Self>) -> Vec<Edit> {
        let changes = match at {
            Level::Default => return Vec::new(),
            Level::Global => &mut self.levels.global,
            Level::Project => &mut self.levels.project,
        };
        self.undo = changes.apply(&edits);
        self.made += 1;
        self.changed = at;
        self.rebind(cx);
        cx.emit(ShortcutsEvent::Changed(at, edits));
        self.undo.clone()
    }

    pub(crate) fn undo(&self) -> &[Edit] {
        &self.undo
    }

    /// The project's file was answered about, so an undo of a change in it would write over another file than the one
    /// that change was made in.
    pub(crate) fn end_project_undo(&mut self, cx: &mut Context<Self>) {
        if self.changed == Level::Project {
            self.ended = self.made;
            self.made += 1;
            cx.notify();
        }
    }

    pub(crate) fn ended(&self) -> u64 {
        self.ended
    }

    pub(crate) fn made(&self) -> u64 {
        self.made
    }

    /// `were`: the lines that a refused file had for rows of the last change. The memory never held them, so without
    /// them the undo would take them out of the file.
    pub(crate) fn restore_in_undo(&mut self, were: Vec<Edit>) {
        for line in were {
            if let Some(edit) = self.undo.iter_mut().find(|edit| edit.row == line.row) {
                *edit = line;
            }
        }
    }

    fn rebind(&self, cx: &mut Context<Self>) {
        binder::bind(self, cx);
        cx.notify();
    }
}

pub(crate) fn of_system<T: Copy>(value: PerSystem<T>, system: System) -> T {
    match system {
        System::Macos => value.macos,
        System::Windows => value.windows,
        System::Linux => value.linux,
    }
}

fn table(system: System, merged: &Merged) -> (Table, Vec<Fault>) {
    let places = merged
        .places
        .iter()
        .map(|place| PlaceRule { id: place.id, keeps: place.keeps, bare_delete: place.bare_delete })
        .collect();
    let rows = merged.sections.iter().flat_map(|section| &section.rows).map(|row| table_row(system, row)).collect();
    Table::new(system, places, rows)
}

fn table_row(system: System, row: &Row) -> model::Row {
    let place = match row.place {
        ANYWHERE => model::Place::Anywhere,
        WINDOW => model::Place::Window,
        other => model::Place::In(other),
    };
    let (kind, keys) = match row.keys {
        Keys::Changeable { defaults, .. } => (Kind::Changeable, of_system(defaults, system).to_vec()),
        Keys::Fixed { shown, by } => {
            let kind = match by {
                By::Binds(_) | By::Kit => Kind::Bound,
                By::Handler => Kind::Handler,
                By::Program => Kind::Program,
            };
            let keys = of_system(shown, system)
                .iter()
                .flat_map(|shown| match shown {
                    Shown::Keys(keys) => *keys,
                    Shown::Words(_) => &[],
                })
                .copied()
                .collect();
            (kind, keys)
        }
    };
    model::Row { id: row.id, place, kind, keys }
}

#[cfg(feature = "test-support")]
pub(crate) mod test_support {
    use std::cell::RefCell;
    use std::rc::Rc;

    use contract::points::Shortcuts as Point;
    use contract::shortcuts::ShortcutSet;
    use gpui_kit::App;
    use workbench::shortcuts::{Edit, Layout, Level, Levels, System};

    use super::{Shortcuts, ShortcutsEvent};
    use crate::registry::Launch;

    #[derive(Default)]
    pub struct ShortcutsSeen {
        pub changed: Vec<(Level, Vec<Edit>)>,
        pub notified: usize,
    }

    pub fn change_shortcuts(cx: &mut App, at: Level, edits: Vec<Edit>) -> Vec<Edit> {
        Shortcuts::of(cx).update(cx, |shortcuts, cx| shortcuts.change(at, edits, cx))
    }

    /// The undo of the last change as it stands now, with what its write brought back.
    pub fn shortcut_undo(cx: &mut App) -> Vec<Edit> {
        Shortcuts::of(cx).read(cx).undo().to_vec()
    }

    pub fn set_shortcut_levels(cx: &mut App, levels: Levels) {
        Shortcuts::of(cx).update(cx, |shortcuts, cx| shortcuts.set_levels(levels, cx));
    }

    pub fn watch_shortcuts(cx: &mut App) -> Rc<RefCell<ShortcutsSeen>> {
        let seen = Rc::new(RefCell::new(ShortcutsSeen::default()));
        let shortcuts = Shortcuts::of(cx);
        let log = seen.clone();
        cx.subscribe(&shortcuts, move |_, event, _| {
            let ShortcutsEvent::Changed(level, edits) = event;
            log.borrow_mut().changed.push((*level, edits.clone()));
        })
        .detach();
        let log = seen.clone();
        cx.observe(&shortcuts, move |_, _| log.borrow_mut().notified += 1).detach();
        seen
    }

    fn of_launch(launch: &Launch) -> Shortcuts {
        Shortcuts::new(launch.start().of::<Point>())
    }

    /// What a change of the system's layout does; the test platform has one layout and tells no change.
    pub fn set_keyboard_layout(name: &str, cx: &mut App) {
        Shortcuts::of(cx).update(cx, |this, cx| this.set_layout(Layout::of(this.system, name), cx));
    }

    pub fn shortcuts_left_out(launch: &Launch) -> Vec<&'static str> {
        of_launch(launch).left_out
    }

    /// Every mistake in `given` beside the frame's own rows, on each of the three systems.
    pub fn shortcut_faults(given: &[ShortcutSet]) -> Vec<String> {
        Shortcuts::new(given).faults.iter().map(|(system, fault)| format!("{system:?}: {fault:?}")).collect()
    }

    /// The keys each row shows before any change, with the row's place.
    pub fn shortcut_keys(launch: &Launch, system: System) -> Vec<(&'static str, String)> {
        let shortcuts = of_launch(launch);
        let table = shortcuts.table(system);
        shortcuts
            .sections
            .iter()
            .flat_map(|section| &section.rows)
            .flat_map(|row| {
                let (keys, _) = table.keys(row.id, &Levels::default(), Level::Default);
                keys.into_iter().map(|key| (row.place, key.as_str().to_string()))
            })
            .collect()
    }

    /// The page's sections in order, each with the ids of its rows.
    pub fn shortcut_sections(launch: &Launch) -> Vec<(&'static str, Vec<&'static str>)> {
        of_launch(launch)
            .sections
            .iter()
            .map(|section| (section.section.id, section.rows.iter().map(|row| row.id).collect()))
            .collect()
    }
}
