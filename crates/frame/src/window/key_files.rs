//! The keys files and this window, the user's and the open project's: read when the window is made, when an opening or
//! an answer has judged the project's file and when the window becomes active, written in turn with the reads.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::Instant;

use contract::{NoticeAction, NoticeRun};
use workbench::places::Places;
use workbench::project_notices::{
    cannot_read_keys, cannot_read_project_keys, cannot_save_keys, keys_gone, settings_restored,
};
use workbench::shortcuts::{
    Changes, Edit, KeysError, Level, Levels, Lines, ProjectKeys, ProjectWrite, Table, global_file, read_global,
    read_project, write_global, write_project,
};
use workbench::side::{SideError, side_folder};
use workbench::signed;

use super::*;
use crate::recent::LOCK_WAIT;
use crate::shortcuts::{ProjectSide, ShortcutsEvent, Unreadable};

pub(crate) const KEYS: &str = "keys";

#[derive(Clone)]
enum Change {
    Global(Vec<Edit>),
    /// `held`: the lines that the window had when the change was made, so that it can be written after the folder
    /// changed.
    Project {
        folder: PathBuf,
        held: Lines,
        edits: Vec<Edit>,
        /// Whether to say so when the file was gone: not for Restore Settings, which was asked for.
        tell_restored: bool,
    },
}

/// What a read of the project's file says about its keys.
enum ProjectRead {
    /// No lines for a file read through a link.
    Used(Option<Lines>, Changes),
    Refused,
    Unusable(String),
    /// The installation key or the record failed, not the file.
    NoCheck(SideError),
    /// The file is not known here: what is in force stays until the answer.
    Arrived,
    Deleted,
}

pub(super) struct KeyFiles {
    /// `None`: nothing is read or written, and a change holds in memory.
    places: Option<Places>,
    /// The open folder, once its `.side` is judged; its keys are not read before.
    pub(super) project: Option<PathBuf>,
    /// The project's lines of the last good read, every system's.
    held: Lines,
    /// What is in force for the project is all that its file says, so after this window's own write the file says the
    /// same. Not so after a file with a line that cannot be used, or one read through a link.
    in_step: bool,
    /// The user was told that the project's file is gone, and it has not come back.
    told_gone: bool,
    waiting: VecDeque<Change>,
    writing: bool,
    /// Dropped at a change, so that the answer of a read that started before it is never taken.
    reading: Task<()>,
    /// The notices that say a keys file cannot be read, by title: whose it is (`None`: the user's own) and its id.
    told: HashMap<String, (Option<PathBuf>, u64)>,
}

impl KeyFiles {
    pub(super) fn new(places: Option<Places>) -> Self {
        Self {
            places,
            project: None,
            held: Lines::default(),
            in_step: false,
            told_gone: false,
            waiting: VecDeque::new(),
            writing: false,
            reading: Task::ready(()),
            told: HashMap::new(),
        }
    }

    fn holds_project_lines(&self) -> bool {
        self.held != Lines::default()
    }

    /// Whether Restore Settings has keys to write for the open folder: lines of a read, or a change that waits.
    pub(super) fn has_project_keys(&self) -> bool {
        let waits = |change: &Change| {
            matches!(change, Change::Project { folder, edits, .. }
                if Some(folder) == self.project.as_ref() && !edits.is_empty())
        };
        self.holds_project_lines() || self.waiting.iter().any(waits)
    }
}

pub(super) fn end_project_undo(cx: &mut App) {
    Shortcuts::of(cx).update(cx, |shortcuts, cx| shortcuts.end_project_undo(cx));
}

fn read_level(places: &Places, folder: &Path, table: &Table) -> ProjectRead {
    match read_project(places, folder) {
        Ok(ProjectKeys::Lines(lines)) => match table.read(&lines) {
            // Lines read through a link are not held, so none of them is ever written into the project.
            Ok(changes) if signed::is_linked(folder, KEYS) => ProjectRead::Used(None, changes),
            Ok(changes) => ProjectRead::Used(Some(lines), changes),
            Err(faults) => ProjectRead::Unusable(faults[0].reason()),
        },
        Ok(ProjectKeys::Refused) => ProjectRead::Refused,
        Ok(ProjectKeys::Deleted) => ProjectRead::Deleted,
        Err(KeysError::File(SideError::Unsigned { .. })) => ProjectRead::Arrived,
        Err(KeysError::File(error)) if !signed::is_unreadable(folder, KEYS, &error) => ProjectRead::NoCheck(error),
        Err(error) => ProjectRead::Unusable(error.reason()),
    }
}

impl AppWindow {
    pub(super) fn follow_keys(&mut self, cx: &mut Context<Self>) {
        cx.subscribe(&Shortcuts::of(cx), |this, _, event: &ShortcutsEvent, cx| this.keys_changed(event, cx)).detach();
        self.read_keys(cx);
    }

    pub(super) fn use_project_keys(&mut self, folder: Option<PathBuf>, cx: &mut Context<Self>) {
        self.keys.project = folder;
        self.tell_side(cx);
        self.read_keys(cx);
    }

    /// The folder goes: its keys act no more, from this call on.
    pub(super) fn drop_project_keys(&mut self, cx: &mut Context<Self>) {
        self.keys.project = None;
        self.keys.held = Lines::default();
        self.keys.in_step = false;
        self.keys.told_gone = false;
        Shortcuts::of(cx).update(cx, |shortcuts, cx| {
            let global = shortcuts.levels().global.clone();
            shortcuts.set_levels(Levels { global, project: Changes::default() }, cx);
            let unreadable = Unreadable { project: None, ..shortcuts.unreadable().clone() };
            shortcuts.set_unreadable(unreadable, cx);
        });
        self.tell_side(cx);
        cx.emit(SideSettled);
        // A change that waits for an answer about the folder that was left has nothing to wait for.
        self.write_keys(cx);
    }

    fn tell_side(&self, cx: &mut Context<Self>) {
        let side = match &self.keys.project {
            // Without the record of known settings nothing of `.side` is read or written.
            Some(folder) if self.places().is_some() => ProjectSide::Of(folder.clone()),
            Some(_) => ProjectSide::NotUsed,
            None if self.asking.no_more && !self.folder.is_gone() => ProjectSide::NotUsed,
            None => ProjectSide::NoFolder,
        };
        Shortcuts::of(cx).update(cx, |shortcuts, cx| shortcuts.set_project(side, cx));
    }

    /// Nothing is read while a write runs or a change waits: the last write is followed by a read of its own.
    pub(super) fn read_keys(&mut self, cx: &mut Context<Self>) {
        if !self.keys.waiting.is_empty() {
            // The answer may yet drop the change.
            if !self.asking.is_deciding() {
                self.write_keys(cx);
            }
            return;
        }
        let Some(places) = self.keys.places.clone().filter(|_| !self.keys.writing) else { return };
        let table = self.running_table(cx);
        let project = self.keys.project.clone().zip(self.places());
        let read = cx.background_spawn(async move {
            let global = read_global(&places)
                .map_err(|error| (error.path().to_path_buf(), error.reason()))
                .and_then(|lines| table.read(&lines).map_err(|faults| (global_file(&places), faults[0].reason())));
            let project = project.map(|(folder, places)| (read_level(&places, &folder, &table), folder));
            (global, project)
        });
        self.keys.reading = cx.spawn(async move |this, cx| {
            let (global, project) = read.await;
            let _ = this.update(cx, |this, cx| this.take_keys(global, project, cx));
        });
    }

    fn take_keys(
        &mut self,
        global: Result<Changes, (PathBuf, String)>,
        project: Option<(ProjectRead, PathBuf)>,
        cx: &mut Context<Self>,
    ) {
        let mut unreadable = Unreadable::default();
        let (global, notice) = match global {
            Ok(changes) => {
                self.take_back_told(None, cx);
                (changes, None)
            }
            Err((path, reason)) => {
                unreadable.global = Some(format!("{}: {reason}", display_path(&path, self.home.as_deref())));
                let notice = cannot_read_keys(&path, &reason, self.home.as_deref());
                (Changes::default(), Some((None, notice)))
            }
        };
        // A read of a folder that was left says nothing about this one.
        let project = project.filter(|(_, folder)| self.keys.project.as_ref() == Some(folder));
        let mut unusable = None;
        let project = match project {
            // Until the answer, the lines in hand are what Restore Settings writes, whatever another window has noted
            // meanwhile; a read follows the answer.
            Some(_) if self.asking.is_deciding() => {
                let shortcuts = Shortcuts::of(cx).read(cx);
                unreadable.project = shortcuts.unreadable().project.clone();
                Some(shortcuts.levels().project.clone())
            }
            Some((ProjectRead::Used(lines, changes), folder)) => {
                self.take_back_told(Some(&folder), cx);
                let was_in_step = std::mem::replace(&mut self.keys.in_step, lines.is_some());
                self.keys.held = lines.unwrap_or_default();
                self.keys.told_gone = false;
                // This window's own changes are in force already, so the difference came from outside, as another
                // window's answer does.
                if was_in_step && self.keys.in_step && changes != Shortcuts::of(cx).read(cx).levels().project {
                    end_project_undo(cx);
                }
                Some(changes)
            }
            // This window's own write leaves a file neither refused nor unusable, and an Undo would replace it.
            Some((ProjectRead::Refused, folder)) => {
                self.take_back_told(Some(&folder), cx);
                self.keys.held = Lines::default();
                self.keys.in_step = true;
                self.keys.told_gone = false;
                end_project_undo(cx);
                None
            }
            Some((ProjectRead::Unusable(reason), folder)) => {
                end_project_undo(cx);
                self.keys.held = Lines::default();
                self.keys.in_step = false;
                let file = display_path(&side_folder(&folder).join(KEYS), self.home.as_deref());
                unreadable.project = Some(format!("{file}: {reason}"));
                let notice = cannot_read_project_keys(&folder, &reason, self.home.as_deref());
                unusable = Some((Some(folder), notice));
                None
            }
            Some((ProjectRead::NoCheck(error), folder)) => {
                self.keys.held = Lines::default();
                self.keys.in_step = false;
                self.tell_unusable(&folder, &error, cx);
                None
            }
            Some((ProjectRead::Arrived, _)) => {
                self.settings_arrived(cx);
                Some(Shortcuts::of(cx).read(cx).levels().project.clone())
            }
            Some((ProjectRead::Deleted, folder)) => {
                self.tell_keys_gone(folder, cx);
                // The held lines alone: a change that could not be written is taken back.
                Some(self.running_table(cx).read(&self.keys.held).unwrap_or_default())
            }
            None => None,
        };
        let levels = Levels { global, project: project.unwrap_or_default() };
        Shortcuts::of(cx).update(cx, |shortcuts, cx| {
            shortcuts.set_levels(levels, cx);
            shortcuts.set_unreadable(unreadable, cx);
        });
        cx.emit(SideSettled);
        for (about, notice) in notice.into_iter().chain(unusable) {
            self.tell_once(about, notice, cx);
        }
    }

    fn tell_keys_gone(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        if !self.keys.holds_project_lines() || std::mem::replace(&mut self.keys.told_gone, true) {
            return;
        }
        let notice = keys_gone(&folder);
        let this = cx.weak_entity();
        let run = NoticeRun::new(move |cx| {
            let _ = this.update(cx, |this, cx| {
                // The notice may outlive the folder it speaks of.
                if this.keys.project.as_ref() == Some(&folder) {
                    this.restore_keys(false, cx);
                }
            });
        });
        self.warn_with(notice, vec![NoticeAction { label: "Restore Settings".into(), primary: true, run }]);
        cx.notify();
    }

    /// Restore Settings: the lines in hand are written over what stands there, in their turn.
    pub(super) fn restore_keys(&mut self, tell_restored: bool, cx: &mut Context<Self>) {
        let Some(folder) = self.keys.project.clone() else { return };
        let held = self.keys.held.clone();
        self.keys.waiting.push_back(Change::Project { folder, held, edits: Vec::new(), tell_restored });
        self.write_keys(cx);
    }

    /// The answer about the project's file is not to write over it.
    pub(super) fn drop_waiting_keys(&mut self, cx: &mut Context<Self>) {
        let open = self.keys.project.as_ref();
        self.keys.waiting.retain(|change| !matches!(change, Change::Project { folder, .. } if Some(folder) == open));
        self.write_keys(cx);
    }

    /// Another window refused the project's file: the change that met it here goes, and its keys act no more.
    pub(super) fn follow_refused_keys(&mut self, cx: &mut Context<Self>) {
        // A write that runs has not met the refused file.
        if !self.keys.writing {
            self.drop_waiting_keys(cx);
            end_project_undo(cx);
        }
    }

    fn keys_changed(&mut self, event: &ShortcutsEvent, cx: &mut Context<Self>) {
        let ShortcutsEvent::Changed(level, edits) = event;
        if self.keys.places.is_none() {
            return;
        }
        let edits = edits.clone();
        let change = match (level, &self.keys.project) {
            (Level::Global, _) => Change::Global(edits),
            (Level::Project, Some(folder)) => {
                Change::Project { folder: folder.clone(), held: self.keys.held.clone(), edits, tell_restored: true }
            }
            (Level::Project, None) | (Level::Default, _) => return,
        };
        self.keys.waiting.push_back(change);
        self.write_keys(cx);
    }

    /// One write at a time, in the order of the changes.
    fn write_keys(&mut self, cx: &mut Context<Self>) {
        let Some(places) = self.keys.places.clone().filter(|_| !self.keys.writing) else { return };
        let Some(change) = self.keys.waiting.pop_front() else { return };
        let project_places = self.places();
        self.keys.reading = Task::ready(());
        self.keys.writing = true;
        let table = self.running_table(cx);
        let made = change.clone();
        let write = cx.background_spawn(async move {
            match made {
                Change::Global(edits) => {
                    let were = write_global(&places, &table, &edits, Instant::now() + LOCK_WAIT);
                    were.map(|were| ProjectWrite { were, restored: false })
                }
                Change::Project { folder, held, edits, .. } => match project_places {
                    Some(places) => write_project(&places, &folder, &table, &held, &edits),
                    None => Ok(ProjectWrite::default()),
                },
            }
        });
        cx.spawn(async move |this, cx| {
            let written = write.await;
            let _ = this.update(cx, |this, cx| this.written_keys(change, written, cx));
        })
        .detach();
    }

    fn written_keys(&mut self, change: Change, written: Result<ProjectWrite, KeysError>, cx: &mut Context<Self>) {
        self.keys.writing = false;
        match written {
            Ok(ProjectWrite { were, restored }) => {
                if restored && let Change::Project { folder, tell_restored: true, .. } = &change {
                    self.warn(settings_restored(folder, KEYS));
                    cx.notify();
                }
                // A later change has an undo of its own.
                if self.keys.waiting.is_empty() {
                    Shortcuts::of(cx).update(cx, |shortcuts, _| shortcuts.restore_in_undo(were));
                }
            }
            // The change waits at the head for the answer.
            Err(KeysError::File(SideError::Unsigned { .. })) if matches!(&change, Change::Project { folder, .. } if self.keys.project.as_ref() == Some(folder)) =>
            {
                self.keys.waiting.push_front(change);
                return self.settings_arrived(cx);
            }
            // Restore Settings of a folder that was left loses no change: its next opening asks about the file.
            Err(KeysError::File(SideError::Unsigned { .. })) if matches!(&change, Change::Project { edits, .. } if edits.is_empty()) =>
                {}
            Err(error) => {
                let notice = cannot_save_keys(error.path(), &error.reason(), self.home.as_deref());
                // Under Settings a toast would lie behind the dimming.
                let told = format!("{} {}", notice.title, notice.detail);
                if !crate::settings::say_failed(self.handle, told, cx) {
                    self.notices.push(notice);
                }
                cx.notify();
            }
        }
        if self.keys.waiting.is_empty() {
            self.read_keys(cx);
        } else {
            self.write_keys(cx);
        }
    }

    fn running_table(&self, cx: &App) -> Table {
        let shortcuts = Shortcuts::of(cx);
        let shortcuts = shortcuts.read(cx);
        shortcuts.table(shortcuts.system()).clone()
    }

    fn tell_once(&mut self, about: Option<PathBuf>, notice: Notice, cx: &mut Context<Self>) {
        if let Entry::Vacant(told) = self.keys.told.entry(notice.title.clone()) {
            told.insert((about, self.notices.push(notice)));
            cx.notify();
        }
    }

    /// The file can be read again: what was said of it no longer holds, and a new fault is told anew.
    fn take_back_told(&mut self, folder: Option<&Path>, cx: &mut Context<Self>) {
        let taken: Vec<_> = self.keys.told.extract_if(|_, (about, _)| about.as_deref() == folder).collect();
        for (_, (_, id)) in taken {
            self.dismiss_notice(id, cx);
        }
    }
}

#[cfg(feature = "test-support")]
impl AppWindow {
    /// What an activation does with the keys, in the same turn as the caller's other steps.
    pub fn read_keys_again(&mut self, cx: &mut Context<Self>) {
        self.read_keys(cx);
    }
}
