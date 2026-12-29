//! New File and New Folder from the tree's menu: a name typed in a bar over the tree; `/` in it
//! makes the folders on the way.

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

use contract::{FileRequest, Opening};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::*;

use super::TreeView;
use file_tree::{DiskChange, ops};
use super::hidden::Made;
use super::sniff::{kind_of, uuid_v4};
use crate::notice::{post_error, post_refused};

#[derive(Clone, Copy)]
enum Answer {
    Replace,
    KeepBoth,
    Skip,
}

/// Pasted paths whose names the folder already holds, asked one by one.
pub(super) struct Conflicts {
    dir: PathBuf,
    queue: std::collections::VecDeque<PathBuf>,
    /// One path was pasted: Keep Both opens the name bar instead of taking the next free name.
    single: bool,
    /// Targets given out in this paste, so two items of one name never get the same target.
    handed: Handed,
}

type Handed = std::sync::Arc<std::sync::Mutex<HashSet<PathBuf>>>;

fn h_flex_row() -> Div {
    div().flex().flex_row().flex_wrap().gap(px(4.))
}

pub(super) struct Creating {
    /// The folder the name is relative to (absolute).
    dir: PathBuf,
    folder: bool,
    /// Rename this path (absolute) instead of making a new one.
    rename: Option<PathBuf>,
    /// Copy this path (absolute) under the typed name instead.
    paste: Option<PathBuf>,
    /// Write these bytes (an image from the clipboard) under the typed name instead.
    bytes: Option<std::sync::Arc<Vec<u8>>>,
    input: Entity<InputState>,
    _events: Subscription,
}

impl TreeView {
    pub(super) fn start_create(&mut self, dir: PathBuf, folder: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.start_bar(dir, folder, None, None, window, cx);
    }

    /// Pastes the paths copied (one per line, as Copy puts them): a free name is copied at once; a taken one opens the
    /// bar with the next free name (`name(1).ext`, `name(2).ext`, ...) when it is the only one, else takes that name.
    pub(super) fn paste(&mut self, dir: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else { return };
        let mut sources: Vec<PathBuf> = Vec::new();
        let mut image = None;
        for entry in item.entries() {
            match entry {
                ClipboardEntry::ExternalPaths(paths) => sources.extend(paths.paths().iter().cloned()),
                ClipboardEntry::String(text) => sources.extend(text.text().lines().filter_map(path_of_line)),
                ClipboardEntry::Image(found) => image = Some(found.clone()),
            }
        }
        sources.retain(|path| path.is_absolute());
        sources.dedup();
        let ports = self.ports.clone();
        let task = cx.background_spawn(async move {
            sources.retain(|path| path.symlink_metadata().is_ok());
            let handed = Handed::default();
            let mut free = Vec::new();
            let mut taken = std::collections::VecDeque::new();
            for source in sources {
                let Some(name) = source.file_name() else { continue };
                let target = dir.join(name);
                if target.symlink_metadata().is_err() && handed.lock().is_ok_and(|mut set| set.insert(target.clone())) {
                    free.push((source, target));
                } else {
                    taken.push_back(source);
                }
            }
            (dir, free, taken, handed)
        });
        cx.spawn_in(window, async move |this, cx| {
            let (dir, free, queue, handed) = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if free.is_empty() && queue.is_empty() {
                    this.paste_image(image, dir, window, cx);
                    return;
                }
                let made = this.made_by_paste(&dir, cx);
                for (source, target) in free {
                    copy_in_background(source, target, ports.clone(), made.clone(), cx);
                }
                if !queue.is_empty() {
                    let single = queue.len() == 1;
                    this.conflicts = Some(Conflicts { dir, queue, single, handed });
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn paste_image(&mut self, image: Option<Image>, dir: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let Some(image) = image else { return };
        let Some(ext) = kind_of(&image.bytes) else {
            self.post_error(String::from("Cannot paste: the copied content is of an unknown type"), "", cx);
            return;
        };
        self.start_bar(dir, false, None, None, window, cx);
        if let Some(creating) = &mut self.creating {
            creating.bytes = Some(std::sync::Arc::new(image.bytes));
            creating.input.update(cx, |input, cx| input.set_value(format!("{}.{ext}", uuid_v4()), window, cx));
        }
    }

    /// The answer for the first taken name; `all` gives the same answer to the rest.
    fn answer(&mut self, answer: Answer, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut conflicts) = self.conflicts.take() else { return };
        let ports = self.ports.clone();
        let mut keep = Vec::new();
        let count = if all { conflicts.queue.len() } else { 1 };
        for _ in 0..count {
            let Some(source) = conflicts.queue.pop_front() else { break };
            let Some(name) = source.file_name().map(|name| name.to_string_lossy().into_owned()) else { continue };
            let target = conflicts.dir.join(&name);
            match answer {
                Answer::Skip => {}
                Answer::Replace if target != source => replace_in_background(source, target, ports.clone(), cx),
                Answer::Replace | Answer::KeepBoth => keep.push((source, name)),
            }
        }
        if !keep.is_empty() {
            let (dir, single, handed) = (conflicts.dir.clone(), conflicts.single, conflicts.handed.clone());
            let task = cx.background_spawn({
                let dir = dir.clone();
                async move {
                    keep.into_iter().map(|(source, name)| (source, free_name(&dir, &name, &handed))).collect::<Vec<_>>()
                }
            });
            cx.spawn_in(window, async move |this, cx| {
                let names = task.await;
                let _ = this.update_in(cx, |this, window, cx| {
                    let made = this.made_by_paste(&dir, cx);
                    for (source, free) in names {
                        if single {
                            this.start_bar(dir.clone(), false, None, Some(source), window, cx);
                            if let Some(creating) = &this.creating {
                                creating.input.update(cx, |input, cx| input.set_value(free, window, cx));
                            }
                        } else {
                            copy_in_background(source, dir.join(free), ports.clone(), made.clone(), cx);
                        }
                    }
                });
            })
            .detach();
        }
        if !conflicts.queue.is_empty() {
            self.conflicts = Some(conflicts);
        }
        cx.notify();
    }

    pub(super) fn conflict_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        // A picker pastes nothing: the question waits until Done.
        let conflicts = self.conflicts.as_ref().filter(|_| self.picks().is_none())?;
        let name = conflicts.queue.front()?.file_name()?.to_string_lossy().into_owned();
        let more = conflicts.queue.len() > 1;
        let button = |id: &'static str, text: &'static str, answer: Answer, all: bool, cx: &mut Context<Self>| {
            div()
                .id(id)
                .test_support()
                .px(px(6.))
                .py(px(2.))
                .rounded(px(3.))
                .bg(rgb(0x3c3c3c))
                .hover(|s| s.bg(rgb(0x505050)))
                .cursor_pointer()
                .child(text)
                .on_click(cx.listener(move |this, _, window, cx| this.answer(answer, all, window, cx)))
        };
        let mut buttons = h_flex_row()
            .child(button("paste-replace", "Replace", Answer::Replace, false, cx))
            .child(button("paste-both", "Keep Both", Answer::KeepBoth, false, cx))
            .child(button("paste-skip", "Skip", Answer::Skip, false, cx));
        if more {
            buttons = buttons
                .child(button("paste-replace-all", "Replace All", Answer::Replace, true, cx))
                .child(button("paste-skip-all", "Skip All", Answer::Skip, true, cx));
        }
        Some(
            div()
                .id("tree-paste-conflict")
                .test_support()
                .px(px(theme::SIDEBAR_CONTENT_INSET))
                .py(px(6.))
                .bg(rgb(theme::BG_CHROME))
                .text_color(rgb(0xcccccc))
                .text_size(px(12.))
                .child(div().pb(px(4.)).child(format!("\"{name}\" already exists here. Replace it?")))
                .child(buttons)
                .into_any_element(),
        )
    }

    pub(super) fn start_rename(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_else(|| self.root.clone());
        self.start_bar(dir, false, Some(path), None, window, cx);
    }

    fn start_bar(
        &mut self,
        dir: PathBuf,
        folder: bool,
        rename: Option<PathBuf>,
        paste: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let placeholder = match (&rename, folder) {
            (Some(_), _) => "New name",
            (None, _) if paste.is_some() => "Name of the copy",
            (None, true) => "New folder name (a/b makes both)",
            (None, false) => "New file name, e.g. src/main.rs",
        };
        let current = rename.as_ref().and_then(|path| path.file_name()).map(|name| name.to_string_lossy().into_owned());
        let input = cx.new(|cx| {
            let state = InputState::new(window, cx).placeholder(placeholder);
            match current {
                Some(name) => state.default_value(name),
                None => state,
            }
        });
        let events = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => this.finish_create(window, cx),
            InputEvent::Blur => {
                this.creating = None;
                cx.notify();
            }
            _ => {}
        });
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        self.creating = Some(Creating { dir, folder, rename, paste, bytes: None, input, _events: events });
        cx.notify();
    }

    pub(super) fn cancel_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.creating.take().is_some() {
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    fn finish_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(creating) = self.creating.take() else { return };
        window.focus(&self.focus, cx);
        cx.notify();
        let name = creating.input.read(cx).value().trim().to_string();
        let relative = Path::new(&name);
        if name.is_empty() || !relative.components().all(|c| matches!(c, Component::Normal(_))) {
            return;
        }
        let target = creating.dir.join(relative);
        let ports = self.ports.clone();
        let tree = cx.weak_entity();
        let pasted = self.made_by_paste(&creating.dir, cx);
        if let Some(bytes) = creating.bytes {
            off_ui(
                cx,
                {
                    let target = target.clone();
                    move || ops::write_new(&target, bytes.as_slice())
                },
                move |written, cx| match written {
                    Ok(()) => pasted.tell(&target, cx),
                    Err(error) => {
                        post_error(&ports, format!("Cannot paste as {}", target.display()), error.to_string(), cx);
                    }
                },
            );
            return;
        }
        if let Some(source) = creating.paste {
            let work_target = target.clone();
            off_ui(
                cx,
                move || ops::ensure_free(&work_target).map_err(|error| error.to_string()),
                move |free, cx| match free {
                    Ok(()) => copy_in_background(source, target, ports, pasted, cx),
                    Err(error) => post_error(&ports, format!("Cannot paste as {}", target.display()), error, cx),
                },
            );
            return;
        }
        if let Some(source) = creating.rename {
            if source == target {
                return;
            }
            off_ui(
                cx,
                {
                    let (source, target) = (source.clone(), target.clone());
                    move || ops::rename(&source, &target)
                },
                move |moved, cx| match moved {
                    Ok(()) => {
                        contract::renames::announce(source.clone(), target.clone(), cx);
                        tree.update(cx, |this, cx| this.follow_rename(&source, &target, cx)).ok();
                    }
                    Err(error) => {
                        post_error(&ports, format!("Cannot rename {}", source.display()), error.to_string(), cx);
                    }
                },
            );
            return;
        }
        let folder = creating.folder;
        off_ui(
            cx,
            {
                let target = target.clone();
                move || ops::create(&target, folder)
            },
            move |made, cx| match made {
                Ok(()) => {
                    let shown = tree.update(cx, |this, cx| {
                        this.show_made(&target, cx);
                        this.tell_if_hidden(&target, &mut Made::new(&creating.dir, "made"), cx);
                    });
                    shown.ok();
                    if !folder {
                        let request = FileRequest { path: target, at: None, opening: Opening::Keep };
                        (ports.open_file)(request, cx);
                    }
                }
                Err(error) => {
                    let what = if folder { "folder" } else { "file" };
                    post_error(&ports, format!("Cannot create the {what} {}", target.display()), error.to_string(), cx);
                }
            },
        );
    }

    fn follow_rename(&mut self, from: &Path, to: &Path, cx: &mut Context<Self>) {
        let (Some(old), Some(new)) = (self.relative(from), self.relative(to)) else { return };
        let was_hidden = self.tree.hides_any_part(&old);
        let heir = self.tree.heir(|path| path.starts_with(&old));
        for request in self.tree.renamed(&old, &new) {
            self.load(request, None, cx);
        }
        self.hidden.update(cx, |hidden, cx| hidden.follow_rename(&old, &new, cx));
        // Now, not when the observer runs: what follows asks whether the new name is hidden.
        self.follow_hidden(cx);
        if !was_hidden {
            let dir = from.parent().unwrap_or(from);
            self.tell_if_hidden(to, &mut Made::new(dir, "renamed"), cx);
            if let Some(heir) = heir.filter(|_| !self.tree.shows_hidden() && self.tree.hides_any_part(&new)) {
                self.tree.select(&heir);
            }
        }
        self.sync_watch();
        self.changed(None, cx);
        // A name with `/` moved it into another folder, which may not be open or listed yet.
        if old.parent() != new.parent() {
            self.show_made(to, cx);
        }
    }

    fn made_by_paste(&self, dir: &Path, cx: &mut Context<Self>) -> Pasted {
        Pasted { tree: cx.weak_entity(), made: Rc::new(RefCell::new(Made::new(dir, "made"))) }
    }

    /// Selects what an act of the tree made, alone, opening the folders on the way.
    fn show_made(&mut self, path: &Path, cx: &mut Context<Self>) {
        let Some(relative) = self.relative(path) else { return };
        self.marked.clear();
        // A reveal waits only for a listing that was asked for, and the watch may not have asked yet.
        for dir in relative.ancestors().skip(1) {
            for request in self.tree.refresh(&DiskChange::Dir(dir.to_path_buf())) {
                self.load(request, None, cx);
            }
        }
        self.reveal(path, cx);
    }

    pub(super) fn create_bar(&self) -> Option<impl IntoElement> {
        let creating = self.creating.as_ref()?;
        Some(
            div()
                .id("tree-create")
                .test_support()
                .px(px(theme::SIDEBAR_CONTENT_INSET))
                .py(px(4.))
                .bg(rgb(theme::BG_CHROME))
                .child(Input::new(&creating.input)),
        )
    }
}

pub(super) fn copy(text: String, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(text));
}

impl TreeView {
    pub(super) fn post_error(&self, title: String, detail: &str, cx: &mut App) {
        post_error(&self.ports, title, detail.to_string(), cx);
    }
}

/// Runs `work` on a background thread and `done` with its result on the UI thread.
fn off_ui<T: Send + 'static>(cx: &mut App, work: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(T, &mut App) + 'static) {
    let task = cx.background_spawn(async move { work() });
    cx.spawn(async move |cx| {
        let result = task.await;
        cx.update(|cx| done(result, cx));
    })
    .detach();
}

/// `name(1).ext`, `name(2).ext`, ... : the first that `dir` does not hold and `handed` has not given out (a folder or
/// a name without a dot: `name(1)`). The name found is added to `handed`.
fn free_name(dir: &Path, name: &str, handed: &Handed) -> String {
    let (stem, ext) = match name.rfind('.') {
        Some(dot) if dot > 0 => (&name[..dot], &name[dot..]),
        _ => (name, ""),
    };
    let Ok(mut handed) = handed.lock() else { return name.to_string() };
    (1..)
        .map(|n| format!("{stem}({n}){ext}"))
        .find(|candidate| {
            let target = dir.join(candidate);
            target.symlink_metadata().is_err() && handed.insert(target)
        })
        .unwrap_or_else(|| name.to_string())
}

/// What one paste makes, told of together.
#[derive(Clone)]
struct Pasted {
    tree: WeakEntity<TreeView>,
    made: Rc<RefCell<Made>>,
}

impl Pasted {
    fn tell(&self, target: &Path, cx: &mut App) {
        self.tree.update(cx, |tree, cx| tree.tell_if_hidden(target, &mut self.made.borrow_mut(), cx)).ok();
    }
}

fn copy_in_background(source: PathBuf, target: PathBuf, ports: contract::Ports, pasted: Pasted, cx: &mut App) {
    let task = cx.background_spawn({
        let (source, target) = (source.clone(), target.clone());
        async move { ops::copy_tree(&source, &target) }
    });
    cx.spawn(async move |cx| {
        let copied = task.await;
        cx.update(|cx| match copied {
            Ok(_) => pasted.tell(&target, cx),
            Err(refused) => post_refused(&ports, format!("Cannot paste {}", source.display()), refused, cx),
        });
    })
    .detach();
}

/// A path from one line of copied text: a plain absolute path or a `file://` URI (percent-decoded); `copy` / `cut`
/// lines of a file manager's list give none.
fn path_of_line(line: &str) -> Option<PathBuf> {
    let line = line.trim();
    if let Some(uri) = line.strip_prefix("file://") {
        let path = uri.find('/').map(|slash| &uri[slash..])?;
        return Some(PathBuf::from(percent_decode(path)));
    }
    line.starts_with('/').then(|| PathBuf::from(line))
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let [high, low, ..] = bytes[i + 1..]
            && let (Some(high), Some(low)) = ((high as char).to_digit(16), (low as char).to_digit(16))
        {
            out.push((high * 16 + low) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Replace: the old one goes to the trash, so a wrong answer can be undone.
fn replace_in_background(source: PathBuf, target: PathBuf, ports: contract::Ports, cx: &mut App) {
    let task = cx.background_spawn({
        let (source, target) = (source.clone(), target.clone());
        async move { ops::replace(&source, &target) }
    });
    cx.spawn(async move |cx| {
        if let Err(refused) = task.await {
            cx.update(|cx| post_refused(&ports, format!("Cannot replace with {}", source.display()), refused, cx));
        }
    })
    .detach();
}
