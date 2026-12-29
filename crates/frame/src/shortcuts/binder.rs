//! The only code that binds a key: the running keymap is built from the rows.

use std::collections::HashSet;
use std::rc::Rc;

use contract::shortcuts::{Act, Bind, By, Keys, More, Row};
use gpui_kit::{Action, App, KeyBinding, KeyBindingContextPredicate, NoAction};
use workbench::shortcuts::{Key, Layout};

use super::{Shortcuts, of_system};
use super::actions::Carry;

/// Before the first binding is made: a process set up again (a test) starts as a new one does.
pub(crate) fn clear(cx: &mut App) {
    cx.clear_key_bindings();
}

/// The keymap as it stands, less the bindings that a changeable row replaces, so that none of its old keys stays.
pub(super) fn keep(shortcuts: &Shortcuts, cx: &App) -> Vec<KeyBinding> {
    let replaced: HashSet<&str> = rows(shortcuts)
        .filter(|row| matches!(row.keys, Keys::Changeable { .. }))
        .flat_map(|row| acts(shortcuts, row))
        .filter_map(|act| match act {
            // Without a key: where the key picks the action, none of the choices is bound yet.
            Act::Action { make, .. } => Some(make("").name()),
            Act::Window(_) => None,
        })
        .collect();
    let keymap = cx.key_bindings();
    let keymap = keymap.borrow();
    keymap.bindings().filter(|binding| !replaced.contains(binding.action().name())).cloned().collect()
}

/// Replaces the whole keymap: what was kept, the fixed rows, the keys in force, also as the active layout reports
/// them, and what the places keep.
pub(super) fn bind(shortcuts: &Shortcuts, cx: &mut App) {
    let table = shortcuts.table(shortcuts.system);
    let force = table.in_force(&shortcuts.levels);
    let reported = table.reported(&force, shortcuts.layout);
    // Windows itself puts each sign of a US keyboard on its physical key in the active layout.
    let equivalents = shortcuts.layout == Layout::UkrainianWindows;
    let mut bindings = shortcuts.kept.clone();
    for bind in rows(shortcuts).flat_map(|row| binds(shortcuts, row)) {
        for &text in of_system(bind.keys, shortcuts.system) {
            match Key::parse(text) {
                Some(key) => bindings.extend(act_binding(&key, &bind.act, false, cx)),
                None => log::error!("shortcuts: `{text}` is not a key"),
            }
        }
    }
    // A menu shows the key that was bound last, so a row's first key comes after its others.
    let first_last = force.binds.chunk_by(|one, next| one.0 == next.0).flat_map(|keys| keys.iter().rev());
    for (id, key) in first_last.chain(&reported.binds) {
        if let Some(row) = rows(shortcuts).find(|row| row.id == *id) {
            bindings.extend(acts(shortcuts, row).filter_map(|act| act_binding(key, act, equivalents, cx)));
        }
    }
    for (id, key) in force.free.iter().chain(&reported.free) {
        if let Some(place) = shortcuts.places.iter().find(|place| place.id == *id) {
            bindings.extend(load(key, Box::new(NoAction), Some(place.context), equivalents, cx));
        }
    }
    cx.clear_key_bindings();
    cx.bind_keys(bindings);
}

fn rows(shortcuts: &Shortcuts) -> impl Iterator<Item = &'static Row> {
    shortcuts.sections.iter().flat_map(|section| section.rows.iter().copied())
}

fn acts(shortcuts: &Shortcuts, row: &'static Row) -> impl Iterator<Item = &'static Act> {
    let own = match row.keys {
        Keys::Changeable { acts, .. } => acts,
        Keys::Fixed { .. } => &[],
    };
    let added = shortcuts.more.iter().filter_map(|more| match **more {
        More::Acts { row: id, acts } if id == row.id => Some(acts),
        _ => None,
    });
    own.iter().chain(added.flatten())
}

fn binds(shortcuts: &Shortcuts, row: &'static Row) -> impl Iterator<Item = &'static Bind> {
    let own = match row.keys {
        Keys::Fixed { by: By::Binds(binds), .. } => binds,
        _ => &[],
    };
    let added = shortcuts.more.iter().filter_map(|more| match **more {
        More::Binds { row: id, binds } if id == row.id => Some(binds),
        _ => None,
    });
    own.iter().chain(added.flatten())
}

fn act_binding(key: &Key, act: &Act, equivalents: bool, cx: &App) -> Option<KeyBinding> {
    let (action, context): (Box<dyn Action>, _) = match *act {
        Act::Action { context, make } => (make(key.as_str()), context),
        Act::Window(act) => (Box::new(Carry(act)), Some("Window")),
    };
    load(key, action, context, equivalents, cx)
}

/// A mistake of a part costs its row this key; it is logged.
fn load(key: &Key, action: Box<dyn Action>, context: Option<&str>, equivalents: bool, cx: &App) -> Option<KeyBinding> {
    let name = action.name();
    let predicate = match context.map(KeyBindingContextPredicate::parse).transpose() {
        Ok(predicate) => predicate.map(Rc::new),
        Err(error) => {
            log::error!("shortcuts: the context of {name}: {error}");
            return None;
        }
    };
    KeyBinding::load(key.as_str(), action, predicate, equivalents, None, cx)
        .inspect_err(|error| log::error!("shortcuts: {} for {name}: {error}", key.as_str()))
        .ok()
}
