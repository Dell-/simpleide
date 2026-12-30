//! The two hidden lists as the window has them: the user's own in the state folder and the project's in `.side/hidden`,
//! read when they may have changed and written at each act, one write at a time.

use std::collections::VecDeque;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use contract::settings::SettingsLevel;
use contract::{Ports, SideChoice, SideFiles};
use file_tree::{HideList, HideRules, Rule};
use gpui_kit::*;
use workbench::level_file::{LevelError, LevelFile, ProjectLines};
use workbench::places::Places;
use workbench::side::{Document, Pairs, SideError};
use workbench::signed::{is_linked, shown_name};

use crate::notice::post_error;

/// The file's name in both places.
pub(crate) const HIDDEN: &str = "hidden";
const FILE: LevelFile = LevelFile { name: HIDDEN, header: "# simple-ide: what the file tree hides" };
const LOCK_WAIT: Duration = Duration::from_secs(2);

/// Where an act was made: its message and Undo stand there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MadeIn {
    Tree,
    Settings,
}

#[derive(Clone, Debug)]
struct Change {
    level: SettingsLevel,
    before: HideList,
    after: HideList,
}

/// A change on its way to the disk, with all it needs once another project is open.
struct Waiting {
    change: Change,
    /// The project's folder; none for the global list.
    folder: Option<PathBuf>,
    /// The project it was made in, as `project_number` counts.
    number: usize,
    /// In place of a refused or a deleted file these and the change make the whole file.
    held: Pairs,
}

/// The last act.
pub(crate) struct Said {
    pub(crate) text: SharedString,
    pub(crate) failed: bool,
    pub(crate) made_in: MadeIn,
    /// None once it was taken back or failed.
    undo: Option<Change>,
    /// What an act of the tree made and a rule hides, from the project's folder: offered to be always shown.
    pub(crate) made: Vec<PathBuf>,
}

impl Said {
    pub(crate) fn offers_undo(&self) -> bool {
        self.undo.is_some()
    }
}

struct Project {
    folder: PathBuf,
    side_files: SideFiles,
    /// Nothing of the project's settings is in use here, or an answer about them is on its way: nothing is written.
    left: bool,
    /// The frame was told that the file is unknown and has not answered: Restore Settings writes the list in force now.
    asked: bool,
    /// The list came through a link: no row of it is ever written into the project.
    linked: bool,
}

pub(crate) struct HiddenFiles {
    /// None: the window keeps nothing, and an act holds until it closes.
    places: Option<Places>,
    rules: HideRules,
    project: Option<Project>,
    /// Counts the projects, so that nothing read or written for one reaches another.
    project_number: usize,
    /// Why a list cannot be read or a line of it is left out, by level.
    faults: [Option<SharedString>; 2],
    /// False until the files of this project were read: what is hidden is not known.
    ready: bool,
    /// The paths of both lists that the project does not have now.
    missing: Vec<Rule>,
    waiting: VecDeque<Waiting>,
    writing: bool,
    said: Option<Said>,
    ports: Ports,
    _reading: Task<()>,
}

struct Read {
    global: Result<Option<Pairs>, LevelError>,
    project: Option<Result<ProjectLines, LevelError>>,
    linked: bool,
    missing: Vec<Rule>,
}

fn missing(folder: &Path, lists: &[Option<&Pairs>]) -> Vec<Rule> {
    // The names that a release adds are no paths: the level makes no difference here.
    let lists = lists.iter().flatten().filter_map(|lines| list_of(SettingsLevel::Project, lines).ok());
    let rules = lists.flat_map(|(list, _)| list.rows).map(|row| row.rule);
    let is_gone = |rule: &Rule| {
        let found = rule.path().map(|path| folder.join(path).symlink_metadata());
        found.is_some_and(|found| found.is_err_and(|error| error.kind() == ErrorKind::NotFound))
    };
    rules.filter(is_gone).collect()
}

fn at(level: SettingsLevel) -> usize {
    usize::from(level == SettingsLevel::Project)
}

/// The list, and a word about a line that says nothing; an error for a file that is no list.
fn list_of(level: SettingsLevel, lines: &Pairs) -> Result<(HideList, Option<SharedString>), String> {
    if let Some(why) = HideList::too_much(lines) {
        return Err(why);
    }
    let (list, refused) = match level {
        SettingsLevel::Global => HideList::from_global_lines(lines),
        SettingsLevel::Project => HideList::from_lines(lines),
    };
    let line = refused.first().map(|line| shown_name(line));
    Ok((list, line.map(|line| format!("“{line}” says nothing and is left out.").into())))
}

/// The lines with the change made, those of a newer version kept; an error leaves them as they are.
fn edited(lines: &Pairs, change: &Change) -> Result<Pairs, String> {
    let (list, _) = list_of(change.level, lines)?;
    let list = list.changed(&change.before, &change.after);
    HideList::too_much(&list.lines()).map_or(Ok(()), Err)?;
    Ok(match change.level {
        SettingsLevel::Global => list.global_lines(lines),
        SettingsLevel::Project => list.lines_over(lines),
    })
}

impl HiddenFiles {
    pub(crate) fn new(ports: &Ports, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            places: ports.launch.app_home().ok().map(|home| Places::at(&home)),
            rules: HideRules::default(),
            project: None,
            project_number: 0,
            faults: Default::default(),
            ready: false,
            missing: Vec::new(),
            waiting: VecDeque::new(),
            writing: false,
            said: None,
            ports: ports.clone(),
            _reading: Task::ready(()),
        };
        this.read(cx);
        this
    }

    pub(crate) fn rules(&self) -> &HideRules {
        &self.rules
    }

    pub(crate) fn is_ready(&self) -> bool {
        self.ready
    }

    pub(crate) fn fault(&self, level: SettingsLevel) -> Option<&SharedString> {
        self.faults[at(level)].as_ref()
    }

    pub(crate) fn list(&self, level: SettingsLevel) -> &HideList {
        match level {
            SettingsLevel::Global => self.rules.global(),
            SettingsLevel::Project => self.rules.project(),
        }
    }

    pub(crate) fn is_missing(&self, rule: &Rule) -> bool {
        self.missing.contains(rule)
    }

    pub(crate) fn said_in(&self, place: MadeIn) -> Option<&Said> {
        self.said.as_ref().filter(|said| said.made_in == place)
    }

    /// Why nothing of the project can be changed now.
    pub(crate) fn project_off(&self) -> Option<&'static str> {
        match &self.project {
            None => Some("No project is open."),
            Some(project) if project.left => Some("The project's settings are not in use."),
            Some(_) => None,
        }
    }

    /// The window's folder goes; the global list alone acts.
    pub(crate) fn leave_project(&mut self, cx: &mut Context<Self>) {
        self.project = None;
        self.project_number += 1;
        self.faults[1] = None;
        self.missing.clear();
        self.said = None;
        self.set(SettingsLevel::Project, HideList::default());
        cx.notify();
    }

    pub(crate) fn open_project(&mut self, folder: PathBuf, side_files: SideFiles, cx: &mut Context<Self>) {
        self.leave_project(cx);
        self.ready = false;
        self.project = Some(Project { folder, side_files, left: false, asked: false, linked: false });
        self.hold(cx);
        self.read(cx);
    }

    /// The frame tells of each answer about the project's file.
    fn hold(&self, cx: &mut Context<Self>) {
        let Some(project) = &self.project else { return };
        let (this, number) = (cx.weak_entity(), self.project_number);
        let chosen = move |choice, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                if this.project_number == number {
                    this.answered(choice, cx);
                }
            });
        };
        project.side_files.keeps(HIDDEN, chosen, cx);
    }

    fn answered(&mut self, choice: SideChoice, cx: &mut Context<Self>) {
        let Some(project) = &mut self.project else { return };
        match choice {
            SideChoice::Restore => {
                project.asked = false;
                let held = self.rules.project().clone();
                self.wait(Change { level: SettingsLevel::Project, before: held.clone(), after: held });
                self.write(cx);
            }
            SideChoice::Leave => {
                (project.left, project.asked) = (true, false);
                self.drop_waiting_project();
                self.end_project_undo();
                self.set(SettingsLevel::Project, HideList::default());
                // In place of a read that runs already and would bring the list back.
                self.read(cx);
            }
            SideChoice::Read => {
                (project.left, project.asked) = (false, false);
                self.drop_waiting_project();
                self.end_project_undo();
                self.hold(cx);
                self.read(cx);
            }
        }
        cx.notify();
    }

    fn drop_waiting_project(&mut self) {
        let number = self.project_number;
        self.waiting.retain(|waiting| waiting.folder.is_none() || waiting.number != number);
    }

    /// The file that the act was made to is another one now.
    fn end_project_undo(&mut self) {
        let undo = self.said.as_ref().and_then(|said| said.undo.as_ref());
        if undo.is_some_and(|change| change.level == SettingsLevel::Project) {
            self.said = None;
        }
    }

    fn set(&mut self, level: SettingsLevel, list: HideList) {
        self.rules = match level {
            SettingsLevel::Global => HideRules::new(list, self.rules.project().clone()),
            SettingsLevel::Project => HideRules::new(self.rules.global().clone(), list),
        };
    }

    /// Reads both files off the UI thread: another window, git or a hand may have changed them.
    pub(crate) fn read(&mut self, cx: &mut Context<Self>) {
        let Some(places) = self.places.clone() else {
            self.ready = true;
            return;
        };
        let folder = self.project.as_ref().filter(|project| !project.left).map(|project| project.folder.clone());
        let number = self.project_number;
        let read = cx.background_spawn(async move {
            let global = FILE.read_global(&places);
            let project = folder.as_ref().map(|folder| FILE.read_project(&places, folder));
            let linked = folder.as_ref().is_some_and(|folder| is_linked(folder, HIDDEN));
            let missing = folder.map_or_else(Vec::new, |folder| {
                let own = match &project {
                    Some(Ok(ProjectLines::Lines(lines))) => Some(lines),
                    _ => None,
                };
                missing(&folder, &[global.as_ref().ok().and_then(Option::as_ref), own])
            });
            Read { global, project, linked, missing }
        });
        self._reading = cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                // What waits to be written is newer than what was read, and its end reads again.
                if this.project_number == number && !this.writing && this.waiting.is_empty() {
                    this.take(read, cx);
                }
            });
        });
    }

    fn take(&mut self, read: Read, cx: &mut Context<Self>) {
        let initial = |why: String| {
            let file = self.places.as_ref().map(|places| FILE.global(places).display().to_string()).unwrap_or_default();
            (HideList::initial(), Some(format!("{file} cannot be read: {why}. The initial list acts.").into()))
        };
        let (global, global_fault) = match read.global {
            Ok(None) => (HideList::initial(), None),
            Ok(Some(lines)) => list_of(SettingsLevel::Global, &lines).unwrap_or_else(initial),
            Err(error) => initial(error.reason()),
        };
        let none = |why: String| {
            (HideList::default(), Some(SharedString::from(format!(".side/{HIDDEN} cannot be read: {why}."))))
        };
        let in_hand = || (self.rules.project().clone(), None);
        let asked = self.project.as_ref().is_some_and(|project| project.asked);
        let (mut arrived, mut ends_undo, mut linked) = (false, false, None);
        let (project, project_fault) = match read.project {
            None => Default::default(),
            // Not known here: what is in force stays until the answer, for Restore Settings writes it. After an opening
            // that is nothing. Another window's answer does not change it while this one asks.
            Some(Err(LevelError::File(SideError::Unsigned { .. }))) => {
                arrived = true;
                in_hand()
            }
            // Told again: the frame may have asked nothing the first time, and then answers `Read`.
            Some(_) if asked => {
                arrived = true;
                in_hand()
            }
            Some(Ok(ProjectLines::Lines(lines))) => {
                linked = Some(read.linked);
                list_of(SettingsLevel::Project, &lines).unwrap_or_else(none)
            }
            // The next change makes the file again, whole.
            Some(Ok(ProjectLines::Deleted)) => in_hand(),
            Some(Ok(ProjectLines::Refused)) => {
                (linked, ends_undo) = (Some(false), true);
                Default::default()
            }
            Some(Err(error)) => {
                (linked, ends_undo) = (Some(false), true);
                none(error.reason())
            }
        };
        let had_line = self.said.is_some();
        if ends_undo {
            self.end_project_undo();
        }
        let faults = [global_fault, project_fault];
        let same = self.ready
            && had_line == self.said.is_some()
            && (self.rules.global(), self.rules.project()) == (&global, &project)
            && (&self.faults, &self.missing) == (&faults, &read.missing);
        if let Some(project) = &mut self.project {
            project.linked = linked.unwrap_or(project.linked);
            project.asked |= arrived;
        }
        if !same {
            self.faults = faults;
            self.missing = read.missing;
            self.rules = HideRules::new(global, project);
            self.ready = true;
            cx.notify();
        }
        if let Some(project) = &self.project {
            if arrived {
                project.side_files.arrived(cx);
            }
            project.side_files.settled(cx);
        }
    }

    /// Seen at once and written after; `text` says what was done.
    pub(crate) fn change(
        &mut self,
        made_in: MadeIn,
        level: SettingsLevel,
        after: HideList,
        text: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let change = Change { level, before: self.list(level).clone(), after };
        if change.before == change.after {
            return;
        }
        self.said = Some(Said { text: text.into(), failed: false, made_in, undo: Some(change.clone()), made: Vec::new() });
        self.act(change, cx);
    }

    /// An act of the tree made what a rule hides at once.
    pub(crate) fn tell_made(&mut self, text: String, made: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.said = Some(Said { text: text.into(), failed: false, made_in: MadeIn::Tree, undo: None, made });
        cx.notify();
    }

    /// The project's rows go along with an entry that the tree renamed; the global ones are other projects' too and stay.
    pub(crate) fn follow_rename(&mut self, from: &Path, to: &Path, cx: &mut Context<Self>) {
        // Its Undo may be about the old path.
        self.dismiss(cx);
        if self.project_off().is_some() {
            return;
        }
        let before = self.list(SettingsLevel::Project).clone();
        let Some(after) = before.renamed(from, to) else { return };
        self.act(Change { level: SettingsLevel::Project, before, after }, cx);
    }

    pub(crate) fn undo(&mut self, cx: &mut Context<Self>) {
        if let Some(Change { level, before, after }) = self.said.take().and_then(|said| said.undo) {
            self.act(Change { level, before: after, after: before }, cx);
        }
    }

    pub(crate) fn dismiss(&mut self, cx: &mut Context<Self>) {
        if self.said.take().is_some() {
            cx.notify();
        }
    }

    fn act(&mut self, change: Change, cx: &mut Context<Self>) {
        let after = self.list(change.level).changed(&change.before, &change.after);
        if let Some(why) = HideList::too_much(&after.lines()) {
            self.tell_failed("Cannot change what the tree hides".to_owned(), format!("The list: {why}."), cx);
            return cx.notify();
        }
        self.wait(change.clone());
        self.set(change.level, after);
        self.write(cx);
        cx.notify();
    }

    /// Before the change is seen: what the window holds without it goes along.
    fn wait(&mut self, change: Change) {
        let project = self.project.as_ref().filter(|_| change.level == SettingsLevel::Project);
        let held = project.filter(|project| !project.linked).map(|_| self.rules.project().lines());
        let folder = project.map(|project| project.folder.clone());
        self.waiting.push_back(Waiting { change, folder, number: self.project_number, held: held.unwrap_or_default() });
    }

    fn write(&mut self, cx: &mut Context<Self>) {
        if self.writing {
            return;
        }
        let Some(places) = self.places.clone() else { return self.waiting.clear() };
        let Some(Waiting { change, folder, number, held }) = self.waiting.pop_front() else { return };
        self.writing = true;
        let level = change.level;
        let write = cx.background_spawn(async move {
            match (change.level, folder) {
                (SettingsLevel::Global, _) => {
                    let initial = HideList::initial().lines();
                    let edit = |current: Option<&Pairs>| match edited(current.unwrap_or(&initial), &change) {
                        Ok(lines) => (Some(lines), Ok(false)),
                        Err(why) => (None, Err(why)),
                    };
                    let done = FILE.change_global(&places, Instant::now() + LOCK_WAIT, edit);
                    done.map_err(Failed::File).and_then(|done| done.map_err(|why| Failed::List(FILE.global(&places), why)))
                }
                (SettingsLevel::Project, Some(folder)) => {
                    let restores = change.before == change.after;
                    let edit = |current: &Pairs| {
                        let (lines, done) = match edited(current, &change) {
                            Ok(lines) => (lines, Ok(())),
                            Err(why) => (current.clone(), Err(why)),
                        };
                        (Document::new(FILE.header, &HideList::KEYS, lines), done)
                    };
                    let (done, edited) =
                        FILE.change_project(&places, &folder, &held, restores, edit).map_err(Failed::File)?;
                    let file = || PathBuf::from(format!(".side/{HIDDEN}"));
                    edited.map(|()| done.restored).map_err(|why| Failed::List(file(), why))
                }
                (SettingsLevel::Project, None) => Ok(false),
            }
        });
        cx.spawn(async move |this, cx| {
            let written = write.await;
            let _ = this.update(cx, |this, cx| this.written(level, number, written, cx));
        })
        .detach();
    }

    fn written(&mut self, level: SettingsLevel, number: usize, written: Result<bool, Failed>, cx: &mut Context<Self>) {
        self.writing = false;
        let here = level == SettingsLevel::Global || self.project_number == number;
        match written {
            Ok(restored) => {
                if let Some(project) = self.project.as_ref().filter(|_| here && restored) {
                    project.side_files.restored(HIDDEN, cx);
                }
            }
            // The question decides what stands there: the act is not carried over it. The read below asks it.
            Err(Failed::File(LevelError::File(SideError::Unsigned { .. }))) if here => self.end_project_undo(),
            Err(failed) => {
                let (path, why) = failed.said();
                self.tell_failed(format!("Cannot save {}", path.display()), format!("{why}."), cx);
            }
        }
        if self.waiting.is_empty() {
            // Also puts back the list of an act that was not saved.
            self.read(cx);
        } else {
            self.write(cx);
        }
        cx.notify();
    }

    fn tell_failed(&mut self, title: String, detail: String, cx: &mut Context<Self>) {
        // Under Settings a toast would lie behind the dimming.
        if self.said_in(MadeIn::Settings).is_some() {
            let text = format!("{title}: {detail}").into();
            self.said = Some(Said { text, failed: true, made_in: MadeIn::Settings, undo: None, made: Vec::new() });
        } else {
            self.said = None;
            post_error(&self.ports, title, detail, cx);
        }
    }
}

/// Why a change is not on the disk.
enum Failed {
    File(LevelError),
    /// The file is no list that can be changed.
    List(PathBuf, String),
}

impl Failed {
    fn said(self) -> (PathBuf, String) {
        match self {
            Failed::File(error) => (error.path().to_path_buf(), error.reason()),
            Failed::List(path, why) => (path, why),
        }
    }
}
