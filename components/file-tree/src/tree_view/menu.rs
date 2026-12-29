//! The tree's folder menu: opening it at a folder row or from the keyboard, using an entry, ending it with its
//! folder.

use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::*;
use theme::menu::{Menu, MenuEvent, MenuRow, Opening as MenuOpening, Outside};

/// The row with a level of the installed agents.
const AGENTS: &str = "Open with Agent";
/// The level's one row when none is installed.
const NO_AGENT: &str = "No agent found";
/// Why an agent is off: the user's path for it cannot start one.
const NO_PROGRAM: &str = "no program at its path";
/// One of the two is there: Always Show on entries that are hidden and shown by the eye.
const HIDE: &str = "Hide";
/// The tree's own rows, above the contributions', in groups: make, open, copy, paths, change.
const OWN: [&str; 13] = [
    "New File...",
    "New Folder...",
    "Open in Terminal",
    AGENTS,
    "Copy",
    "Paste",
    "Copy Name",
    "Copy Path",
    "Copy Relative Path",
    HIDE,
    ALWAYS_SHOW,
    "Rename...",
    "Delete",
];
const GROUP_STARTS: [&str; 6] = ["Open in Terminal", "Copy", "Copy Name", HIDE, ALWAYS_SHOW, "Rename..."];

/// Of the rows that are the app's own; those every program has (Copy, Rename) go without.
fn icon(row: &str) -> Option<Lucide> {
    match row {
        "New File..." => Some(Lucide::FilePlus),
        "New Folder..." => Some(Lucide::FolderPlus),
        "Open in Terminal" => Some(Lucide::Terminal),
        AGENTS => Some(Lucide::Bot),
        HIDE => Some(Lucide::EyeOff),
        ALWAYS_SHOW => Some(Lucide::Eye),
        _ => None,
    }
}

fn own(hide: HideAct) -> impl Iterator<Item = &'static str> {
    let left_out = if hide.shows { HIDE } else { ALWAYS_SHOW };
    OWN.into_iter().filter(move |text| *text != left_out)
}

fn agent_rows(agents: &[Agent]) -> Vec<MenuRow> {
    if agents.is_empty() {
        return vec![MenuRow::new(NO_AGENT).disabled("")];
    }
    let row = |agent: &Agent| {
        let row = MenuRow::new(agent.name);
        if agent.command.is_some() { row } else { row.disabled(NO_PROGRAM) }
    };
    agents.iter().map(row).collect()
}

fn own_rows(root: bool, agents: &[Agent], hide: HideAct) -> Vec<MenuRow> {
    own(hide)
        .map(|text| {
            let row = MenuRow { icon: icon(text), ..MenuRow::new(text) };
            let row = if text == AGENTS { row.with_children(agent_rows(agents)) } else { row };
            let row = if GROUP_STARTS.contains(&text) { row.starting_group() } else { row };
            if let (HIDE | ALWAYS_SHOW, Some(reason)) = (text, hide.off) {
                return row.disabled(reason);
            }
            if matches!(text, "Copy" | "Rename..." | "Delete") && root { row.disabled("Not for the open folder itself.") } else { row }
        })
        .collect()
}

use super::TreeView;
use super::hidden::{ALWAYS_SHOW, HideAct};
use super::row::{ROW_HEIGHT, name_x};
use crate::agents::{self, Agent, Shell};
use crate::folder_menu;

/// The folder menu while it is open, including its folder path.
pub(super) struct OpenMenu {
    pub(super) menu: Entity<Menu>,
    pub(super) path: PathBuf,
    pub(super) folder: bool,
    agents: Rc<[Agent]>,
    /// As it was when the menu opened: its row keeps its word while the menu is open.
    hide: HideAct,
    #[cfg(feature = "test-support")]
    pub(super) row: String,
    #[cfg(feature = "test-support")]
    pub(super) at: (f32, f32),
    _events: Subscription,
}

impl TreeView {
    /// The shell is asked once for a window, not for each project opened in it.
    pub(super) fn find_agents(&self, cx: &mut Context<Self>) {
        self.agents.update(cx, |agents, cx| {
            agents.look(cx);
            if agents.shell() == Shell::NotAskedYet {
                agents.ask_shell(cx);
            }
        });
    }

    /// Opens the menu of the row at `index` (the open folder itself when none) with its top-left at `at`, instead of
    /// the one open.
    pub(super) fn open_menu(
        &mut self,
        index: Option<usize>,
        at: Point<Pixels>,
        opening: MenuOpening,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.picking.is_some() {
            return;
        }
        let (is_folder, path, _name) = match index {
            Some(index) => {
                let Some(row) = self.rows.get(index).filter(|row| row.message.is_none()) else { return };
                (row.kind.is_folder(), row.path.clone(), row.name.clone())
            }
            None => (true, PathBuf::new(), String::new()),
        };
        #[cfg(feature = "test-support")]
        let name = _name;
        let folder = self.root.join(&path);
        for part in folder_menu::of(is_folder, &self.ports) {
            (part.opened)(&folder, &self.parts, &self.ports, cx);
        }
        if let Some(old) = self.menu.take() {
            // The old menu gives the focus back first, so that the new one remembers what had it before both.
            if let Some(restore) = old.menu.read(cx).restore() {
                window.focus(&restore, cx);
            }
        }
        let is_root = path.as_os_str().is_empty();
        let (rows_of, parts_of, ports_of) = (folder, self.parts.clone(), self.ports.clone());
        let this = cx.weak_entity();
        // The rows stay in their places while the menu is open: a program installed now is in the next one.
        let agents: Rc<[Agent]> = agents::offered(self.agents.read(cx).rows()).into();
        let hide = self.hide_act(&path, cx);
        let shown = agents.clone();
        self.agents.update(cx, |agents, cx| agents.look(cx));
        let menu = cx.new(|cx| {
            Menu::new(
                move |cx| {
                    let mut rows = own_rows(is_root, &shown, hide);
                    let given = folder_menu::of(is_folder, &ports_of);
                    let mut more = folder_menu::rows(&folder_menu::entries(given, &rows_of, &parts_of, &ports_of, cx));
                    if let Some(first) = more.first_mut() {
                        first.starts_group = true;
                    }
                    rows.extend(more);
                    rows
                },
                at,
                opening,
                move |event, _, cx| {
                    // A secondary press on a folder row opens the menu again through the row's own handler; a primary
                    // one only closes, so the click it ends does nothing.
                    if event.button == MouseButton::Left {
                        this.update(cx, |this, _| this.closed_press = Some(event.position)).ok();
                    }
                    Outside::Close
                },
                window,
                cx,
            )
            .id("folder-menu")
        });
        let events = cx.subscribe_in(&menu, window, |this, menu, event: &MenuEvent, window, cx| match event {
            MenuEvent::Used(path) => this.use_entry(path, menu, window, cx),
            MenuEvent::Closed => {
                this.menu = None;
                cx.notify();
            }
        });
        self.menu = Some(OpenMenu {
            menu,
            path,
            folder: is_folder,
            agents,
            hide,
            #[cfg(feature = "test-support")]
            row: name,
            #[cfg(feature = "test-support")]
            at: (f32::from(at.x), f32::from(at.y)),
            _events: events,
        });
        cx.notify();
    }

    /// An act was used: the menu closes and the focus goes back first, then the contribution's `used` runs, deferred, so
    /// that what the act focuses keeps the focus.
    pub(super) fn use_entry(
        &mut self,
        path: &[usize],
        menu: &Entity<Menu>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = self.menu.take() else { return };
        let folder = self.root.join(&open.path);
        if let Some(restore) = menu.read(cx).restore() {
            window.focus(&restore, cx);
        }
        cx.notify();
        self.hidden.update(cx, |hidden, cx| hidden.dismiss(cx));
        if let Some(own) = path.first().and_then(|first| own(open.hide).nth(*first)) {
            let name = folder.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            let root = open.path.as_os_str().is_empty();
            let dir = self.folder_of(&open.path, open.folder);
            match own {
                "Copy Name" => super::create::copy(name, cx),
                "Copy" => self.copy_rows(&open.path, cx),
                "Copy Path" => super::create::copy(folder.display().to_string(), cx),
                "Copy Relative Path" => super::create::copy(open.path.display().to_string(), cx),
                "Paste" => self.paste(dir, window, cx),
                "Open in Terminal" => contract::renames::open_terminal_in(dir, None, cx),
                AGENTS => {
                    let agent = path.get(1).and_then(|place| open.agents.get(*place));
                    if let Some(command) = agent.and_then(|agent| agent.command.clone()) {
                        contract::renames::open_terminal_in(dir, Some(command), cx);
                    }
                }
                HIDE | ALWAYS_SHOW => self.hide_or_show(&open.path, cx),
                "Rename..." | "Delete" if root => {}
                "Rename..." => self.rename_row(&open.path, window, cx),
                "Delete" => self.delete_rows(&open.path, cx),
                "New File..." => self.start_create(dir, false, window, cx),
                "New Folder..." => self.start_create(dir, true, window, cx),
                _ => {}
            }
            return;
        }
        let mut path = path.to_vec();
        path[0] -= own(open.hide).count();
        let path = path.as_slice();
        let is_folder = open.folder;
        let given = folder_menu::of(is_folder, &self.ports);
        let entries = folder_menu::entries(given, &folder, &self.parts, &self.ports, cx);
        let Some((place, key)) = folder_menu::act_at(&entries, path) else { return };
        let used = given[place].used;
        let (parts, ports) = (self.parts.clone(), self.ports.clone());
        let path = path.to_vec();
        cx.defer(move |cx| {
            // An effect between closing the menu and running the act can change the contributor's entries.
            let entries = folder_menu::entries(folder_menu::of(is_folder, &ports), &folder, &parts, &ports, cx);
            if folder_menu::act_at(&entries, &path) == Some((place, key)) {
                used(&folder, key, &parts, &ports, cx);
            }
        });
    }

    /// The menu ends with its folder: the row is gone or no longer a folder, or the open folder is.
    pub(super) fn drop_stale_menu(&mut self, root_gone: bool, cx: &mut Context<Self>) {
        let Some(open) = self.menu.as_ref() else { return };
        let row_stays = open.path.as_os_str().is_empty()
            || self.rows.iter().any(|row| row.path == open.path && row.message.is_none());
        if root_gone || !row_stays {
            self.restore = open.menu.read(cx).restore();
            self.menu = None;
        }
    }

    /// Shift+F10 on the selected row: the menu opens at its label's left, a pixel above the row's bottom. A row
    /// not wholly in view is scrolled in first and the menu opens at the next frame (`scrolled`).
    pub(super) fn open_menu_from_keyboard(&mut self, scrolled: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.rows.iter().position(|row| row.selected) else { return };
        let Some(row) = self.rows.get(index).filter(|row| row.message.is_none()) else { return };
        let depth = row.depth;
        let (list, offset, pending) = {
            let state = self.scroll.0.borrow();
            (state.base_handle.bounds(), state.base_handle.offset(), state.deferred_scroll_to_item.is_some())
        };
        let top = list.top() + offset.y + px(ROW_HEIGHT * index as f32);
        if !scrolled && (pending || top < list.top() || top + px(ROW_HEIGHT) > list.bottom()) {
            self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
            cx.notify();
            let this = cx.weak_entity();
            window.on_next_frame(move |window, cx| {
                this.update(cx, |this, cx| this.open_menu_from_keyboard(true, window, cx)).ok();
            });
            return;
        }
        let at = point(list.left() + px(theme::SIDEBAR_CONTENT_INSET + name_x(depth)), top + px(ROW_HEIGHT - 1.));
        self.open_menu(Some(index), at, MenuOpening::Keyboard, window, cx);
    }
}
