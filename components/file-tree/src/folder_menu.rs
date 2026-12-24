//! The folder menu's contents: what the contributions of `FolderMenu` or `FileMenu` give for one row, kept to the menu's
//! depth, as the rows the menu view draws; and the act an index path of the menu stands for.

use std::path::Path;

use contract::{App, Ports, WindowParts};
use file_tree_points::{EntryState, FileMenu, FolderMenu, FolderMenuPart, MAX_DEPTH, MenuContent, MenuEntry, MenuKey};
use theme::menu::MenuRow;

/// What the parts add to the menu of a folder, else of a file.
pub(crate) fn of(is_folder: bool, ports: &Ports) -> &[FolderMenuPart] {
    if is_folder { ports.contributions.of::<FolderMenu>() } else { ports.contributions.of::<FileMenu>() }
}

/// The entries of every contribution to a menu, in the contributions' order, each with its place in `of`.
pub(crate) fn entries(
    given: &[FolderMenuPart],
    path: &Path,
    parts: &WindowParts,
    ports: &Ports,
    cx: &App,
) -> Vec<(usize, MenuEntry)> {
    let mut all = Vec::new();
    for (place, part) in given.iter().enumerate() {
        all.extend(kept((part.entries)(path, parts, ports, cx), 1).into_iter().map(|entry| (place, entry)));
    }
    all
}

/// Drops what the menu cannot show: an entry below `MAX_DEPTH` levels and a group left with no entries.
fn kept(entries: Vec<MenuEntry>, depth: usize) -> Vec<MenuEntry> {
    entries
        .into_iter()
        .filter_map(|entry| {
            let MenuEntry { label, icon, state, content } = entry;
            if depth > MAX_DEPTH {
                log::warn!("folder menu: \"{label}\" is deeper than {MAX_DEPTH} levels and is dropped");
                return None;
            }
            let content = match content {
                MenuContent::Act(key) => MenuContent::Act(key),
                MenuContent::Group(children) => {
                    let children = kept(children, depth + 1);
                    if children.is_empty() {
                        log::warn!("folder menu: the group \"{label}\" has no entries and is dropped");
                        return None;
                    }
                    MenuContent::Group(children)
                }
            };
            Some(MenuEntry { label, icon, state, content })
        })
        .collect()
}

pub(crate) fn rows(entries: &[(usize, MenuEntry)]) -> Vec<MenuRow> {
    entries.iter().map(|(_, entry)| row(entry)).collect()
}

fn row(entry: &MenuEntry) -> MenuRow {
    let row = MenuRow { icon: entry.icon, ..MenuRow::new(entry.label) };
    let row = match entry.state {
        EntryState::Enabled => row,
        EntryState::Disabled(reason) => row.disabled(reason),
    };
    match &entry.content {
        MenuContent::Act(_) => row,
        MenuContent::Group(children) => row.with_children(children.iter().map(self::row).collect()),
    }
}

/// The enabled act at `path` through enabled groups, and the place of the contribution that gave it.
pub(crate) fn act_at(entries: &[(usize, MenuEntry)], path: &[usize]) -> Option<(usize, MenuKey)> {
    let (first, rest) = path.split_first()?;
    let (place, mut entry) = entries.get(*first).map(|(place, entry)| (*place, entry))?;
    for index in rest {
        if entry.state != EntryState::Enabled {
            return None;
        }
        let MenuContent::Group(children) = &entry.content else { return None };
        entry = children.get(*index)?;
    }
    match entry.content {
        MenuContent::Act(key) if entry.state == EntryState::Enabled => Some((place, key)),
        _ => None,
    }
}
