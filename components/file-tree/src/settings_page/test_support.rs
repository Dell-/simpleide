//! What the page shows, as text, for the behaviour tests.

use gpui_kit::{App, Entity, Global, WeakEntity};

use super::Page;
use super::view::NOTHING_HIDDEN;
use crate::page_look::NO_MATCH;

/// The page made last, in whichever window.
struct LastPage(WeakEntity<Page>);

impl Global for LastPage {}

pub(super) fn remember(page: &Entity<Page>, cx: &mut App) {
    cx.set_global(LastPage(page.downgrade()));
}

/// The switches, the groups and their rows; what Reset All asks comes last. None: the page is not made or gone.
pub fn page_lines(cx: &App) -> Option<Vec<String>> {
    let page = cx.try_global::<LastPage>()?.0.upgrade()?;
    let page = page.read(cx);
    let hidden = page.hidden.read(cx);
    let mut lines = Vec::new();
    for toggle in page.toggles() {
        let global = (toggle.of)(hidden.rules().global()).unwrap_or(false);
        let own = (toggle.of)(hidden.list(page.level));
        let covers = if page.is_project() && own.is_some() { format!(" (Global: {global})") } else { String::new() };
        lines.push(format!("{}: {}{covers}", toggle.name, own.unwrap_or(global)));
    }
    let groups = page.list_groups(cx);
    let is_empty = groups.iter().all(|group| group.rows.is_empty());
    for group in groups {
        lines.push(format!("[{}]", group.title));
        for row in group.rows {
            let note = row.note.map_or(String::new(), |note| format!(" | {note}"));
            lines.push(format!("{}{note}", row.row.rule));
        }
    }
    if is_empty && page.typed.is_empty() {
        lines.push(NOTHING_HIDDEN.to_owned());
    } else if lines.is_empty() {
        lines.push(NO_MATCH.to_owned());
    }
    if let Some(why) = page.adding.as_ref().and_then(|adding| adding.refused.as_ref()) {
        lines.push(format!("refused: {why}"));
    }
    if let Some((title, says)) = page.asked(cx).filter(|_| page.is_asking()) {
        lines.push(title);
        lines.extend(says);
    }
    Some(lines)
}
