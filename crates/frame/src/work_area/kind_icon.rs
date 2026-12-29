//! What a kind's icon in the kind strip shows: whether its action is disabled, its tooltip and its entry.

use gpui_kit::*;
use layout::{KindId, KindState};
use workbench::kind_text::{self, IconState};

use super::{GONE_REASON, NO_ROOM, WorkArea};
use crate::kind_strip::{self, Entry};

impl WorkArea {
    /// Whether the icon's action is disabled: a new item needs the folder and room, a hidden panel room.
    pub(super) fn icon_disabled(&self, kind: KindId, state: KindState) -> bool {
        match state {
            // A hint kind makes no item, so a gone folder does not disable it.
            KindState::Absent => (self.gone && !self.kinds.get(kind).is_hint()) || !self.fits_open(kind),
            KindState::Hidden => !self.fits_show_all(kind),
            KindState::Shown | KindState::Focused => false,
        }
    }

    pub fn tooltip(&self, kind: KindId, window: &Window, cx: &App) -> String {
        let name = self.kinds.get(kind).name;
        let panels = self.layout.panels_of(kind).len();
        if panels >= 2 {
            return format!("{name} - {panels} panels");
        }
        let state = self.icon_state(kind, window, cx);
        if self.kinds.get(kind).is_hint() {
            let words = match state {
                _ if self.icon_disabled(kind, state) => IconState::NoRoom,
                KindState::Absent => IconState::Absent,
                KindState::Hidden => IconState::Hidden,
                KindState::Shown => IconState::Shown,
                KindState::Focused => IconState::Focused,
            };
            return kind_text::tooltip(name, words, self.count(kind));
        }
        match state {
            KindState::Absent if self.gone => format!("New {name}: {GONE_REASON}"),
            KindState::Absent if self.icon_disabled(kind, state) => format!("New {name}: {NO_ROOM}"),
            KindState::Absent => format!("New {name}"),
            KindState::Hidden if self.icon_disabled(kind, state) => format!("Show {name}: {NO_ROOM}"),
            KindState::Hidden => format!("Show {name} - {} running", self.count(kind)),
            KindState::Shown => format!("Focus {name}"),
            KindState::Focused => format!("Hide {name}"),
        }
    }

    /// The badge's text on the kind's icon.
    pub fn badge(&self, kind: KindId) -> Option<String> {
        kind_strip::badge_label(self.count(kind))
    }

    pub(super) fn entries(&self, window: &Window, cx: &App) -> Vec<Entry> {
        self.kinds
            .all()
            .iter()
            .filter(|_| !self.waits)
            .map(|kind| {
                let state = self.icon_state(kind.id, window, cx);
                Entry {
                    kind: *kind,
                    state,
                    badge: self.badge(kind.id),
                    disabled: self.layout.panels_of(kind.id).len() < 2 && self.icon_disabled(kind.id, state),
                    tooltip: self.tooltip(kind.id, window, cx),
                    focus: self.icon_focus[kind.id.0 as usize].clone(),
                }
            })
            .collect()
    }
}
