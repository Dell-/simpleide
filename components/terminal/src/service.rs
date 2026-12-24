//! The window's terminals for the other parts (`Ports.terminals`).

use std::cell::Cell;
use std::rc::Rc;

use contract::{
    AddMode, DispatchPermit, ItemEnded, OpenedTerminal, Placement, Ports, TerminalError, TerminalInput,
    TerminalOpening, TerminalRoutes, TerminalTarget, WindowParts,
};
use gpui_kit::{App, Entity, Focusable as _};

use crate::item::TerminalItem;
use crate::tab::TerminalTab;
use crate::window_state::TerminalWindow;

pub(crate) const KIND: &str = "terminal";
/// The tabs without a shell that programs' openings may leave: one that asks again after each failure would else
/// leave a tab per try.
const MOST_NOT_STARTED: usize = 16;

pub(crate) const ROUTES: TerminalRoutes = TerminalRoutes {
    kind: KIND,
    list: |parts, cx| Ok(parts.get::<TerminalWindow>().facts(cx)),
    // The frame shows a tab itself: only a terminal that has none comes here.
    show: |_, _, _| Err(TerminalError::Gone),
    paste: |target, text, parts, cx| {
        let tab = tab_for_input(target, parts, cx)?;
        let taken = text.is_empty() || tab.update(cx, |tab, cx| tab.paste_text(text, cx));
        taken.then_some(()).ok_or_else(no_room)
    },
    enter: |target, parts, cx| {
        let taken = tab_for_input(target, parts, cx)?.update(cx, |tab, cx| tab.press_enter(cx));
        taken.then_some(()).ok_or_else(no_room)
    },
    open,
    read: |target, lines, parts, cx| tab_of(target, parts)?.read(cx).reader(lines, cx).ok_or(TerminalError::Gone),
    running: |target, parts, cx| tab_of(target, parts)?.read(cx).running(cx).ok_or(TerminalError::Gone),
    close: |target, parts, cx| {
        let window = parts.get::<TerminalWindow>();
        let (_, ended) = window.find(target).ok_or(TerminalError::Gone)?;
        tab_for_agent(target, parts, cx)?;
        ended.report(cx);
        Ok(())
    },
};

fn tab_of(target: &TerminalTarget, parts: &WindowParts) -> Result<Entity<TerminalTab>, TerminalError> {
    parts.get::<TerminalWindow>().find(target).map(|(tab, _)| tab).ok_or(TerminalError::Gone)
}

fn no_room() -> TerminalError {
    TerminalError::Refused("Too much waits to be typed into this terminal already.".into())
}

/// The tab, unless the user has the terminal of an agent: then its badge says that it is asked for.
fn tab_for_agent(
    target: &TerminalTarget,
    parts: &WindowParts,
    cx: &mut App,
) -> Result<Entity<TerminalTab>, TerminalError> {
    let tab = tab_of(target, parts)?;
    let window = parts.get::<TerminalWindow>();
    if window.row_of(target).and_then(|row| window.programs_tab(row)).is_none() {
        return Ok(tab);
    }
    // The focus may be newer than the last draw.
    match has_keys(&tab, cx) {
        Some(true) => tab.update(cx, |tab, cx| tab.take(cx)),
        Some(false) => {}
        None => return Err(TerminalError::Busy),
    }
    if !tab.read(cx).user_has_it() {
        return Ok(tab);
    }
    tab.update(cx, |tab, cx| tab.ask_for_it(cx));
    Err(TerminalError::Busy)
}

/// The first input after the user gave the terminal back is not typed: it may come behind half a line of theirs.
fn tab_for_input(
    target: &TerminalTarget,
    parts: &WindowParts,
    cx: &mut App,
) -> Result<Entity<TerminalTab>, TerminalError> {
    let tab = tab_for_agent(target, parts, cx)?;
    let returned = tab.update(cx, |tab, _| tab.take_return());
    if returned { Err(TerminalError::GivenBack) } else { Ok(tab) }
}

/// Whether what the user types goes there; none when the window is busy with an event and cannot be asked.
fn has_keys(tab: &Entity<TerminalTab>, cx: &mut App) -> Option<bool> {
    let focus = tab.focus_handle(cx);
    let Some(active) = cx.active_window() else { return Some(false) };
    active.update(cx, |_, window, _| focus.is_focused(window)).ok()
}

fn open(
    opening: TerminalOpening,
    permit: DispatchPermit,
    parts: &WindowParts,
    ports: Ports,
    placement: Placement,
    cx: &mut App,
) -> Result<OpenedTerminal, TerminalError> {
    let TerminalOpening { folder, input, by } = opening;
    let TerminalInput::Typed(line) = input else {
        return Err(TerminalError::Refused("a terminal cannot start with a program yet".into()));
    };
    let window = parts.get::<TerminalWindow>();
    let left = window.not_started_for_programs(cx);
    if by.is_some() && left >= MOST_NOT_STARTED {
        let why = format!("{left} terminals asked for by agents did not start. Close them first.");
        return Err(TerminalError::Refused(why));
    }
    window.hear(parts, &ports);
    let title = window.take_name(&[], cx);
    let place = Rc::new(Cell::new(None));
    let ended = ItemEnded::new({
        let (place, placement, window) = (place.clone(), placement.clone(), Rc::downgrade(&window));
        move |cx| {
            let Some((key, row)) = place.get() else { return };
            // The program chooses when its shell ends: the next keys of the user must not go to another terminal then.
            let tab = window.upgrade().and_then(|window| window.programs_tab(row));
            if !tab.is_some_and(|tab| has_keys(&tab, cx).unwrap_or(true)) {
                placement.close(key, cx);
            }
        }
    });
    let item = TerminalItem::new(title.clone(), window.clone(), ports, ended, by, &folder, cx);
    let (row, tab) = (item.row(), item.tab_entity());
    if window.opened_by(row).is_some() {
        tab.update(cx, |tab, _| tab.is_for_agents());
    }
    let bound = window.target_of(row).ok_or(TerminalError::Gone).and_then(|target| permit.bind(&target));
    let mode = AddMode { pinned: false, preview: false, focus: false };
    let placed = bound.and_then(|(grant, receipt)| {
        let key = placement.add(Box::new(item), mode, cx);
        let key = key.map_err(|_| TerminalError::Refused("the window has no room for a terminal".into()))?;
        // A folder the window has left: the item is dropped.
        placement.exists(key, cx).then_some((key, grant, receipt)).ok_or(TerminalError::Gone)
    });
    match placed {
        Ok((key, grant, receipt)) => {
            place.set(Some((key, row)));
            tab.update(cx, |tab, _| tab.type_first(line, grant));
            Ok((receipt.target().clone(), receipt))
        }
        Err(error) => {
            tab.update(cx, |tab, cx| tab.close(cx));
            window.release_name(&title);
            window.strike(row, cx);
            Err(error)
        }
    }
}
