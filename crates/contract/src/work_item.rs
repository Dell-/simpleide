//! What the frame asks of an item of the work area.

use std::path::Path;

use gpui_kit::{AnyView, App, FocusHandle, Task, Window};

use crate::{ActionState, Lucide, Notice, Saved, TabLook, TerminalTarget, Unsaved, points};

gpui_kit::actions!(
    contract,
    [
        /// An item's view asks for its own tab to be closed, as by the tab's x: with the questions of that close. It is
        /// dispatched from a focus handle inside the view; the frame takes it for the active item of that panel.
        CloseItem
    ]
);

/// An item of the work area (AR-8): the frame hosts any kind only through this. An item never
/// knows its panel or where it is placed.
pub trait WorkItem {
    /// The tab's title.
    fn title(&self) -> String;
    /// What the panel draws while the item is its active tab.
    fn view(&self) -> AnyView;
    /// What takes the keyboard focus when the item is shown or selected.
    fn focus_handle(&self, cx: &App) -> FocusHandle;
    /// Whether the item still waits for what it is to show. A `Placement::close` of such an item gives the file up: a
    /// hidden panel that was shown for it hides again.
    fn loading(&self, _cx: &App) -> bool {
        false
    }
    /// The item is closed by the user (or the window opens another folder): it ends what it holds.
    fn close(&mut self, _cx: &mut App) {}
    /// Whether the user may name the tab: its menu and a double click offer it then.
    fn can_rename(&self) -> bool {
        false
    }
    /// The name the user gave the tab, one line without spaces round it; empty: the item's own one again.
    fn rename(&mut self, _name: &str) {}
    /// The words and the icon of the item's own row in its tab's menu, read at every draw of it; none: no row.
    fn tab_act(&self, _cx: &App) -> Option<(&'static str, Lucide)> {
        None
    }
    /// The user chose that row. The focus is back where it was before the menu.
    fn use_tab_act(&mut self, _window: &mut Window, _cx: &mut App) {}
    /// The label the window's layout keeps, under which a restored tab comes back (`RestoreItem`). An item whose tab
    /// shows a passing name answers the lasting one.
    fn kept_label(&self, cx: &App) -> String {
        self.tab(cx).label
    }
    /// What one of the kind's panel actions (`PanelAction::id`) does to this item; `folder` is the open folder.
    fn act(&mut self, _action: &'static str, _folder: &Path, _cx: &mut App) -> Result<(), Notice> {
        Ok(())
    }
    /// What the tab shows. Draw rule: a change the item makes to this value reaches the screen by the
    /// frame's next draw; the item calls no frame method to announce it. Default: the title, no mark.
    fn tab(&self, _cx: &App) -> TabLook {
        TabLook {
            label: self.title(),
            description: None,
            mark: None,
            tooltip: (self.title(), None),
            lead: None,
            icon_only: None,
        }
    }
    /// Changes not saved yet; `None` when there are none. Draw rule: read at the draw and at the closing
    /// paths; the item announces nothing.
    fn unsaved(&self, _cx: &App) -> Option<Unsaved> {
        None
    }
    /// Saves; `Refused` when it could not (the item has posted its own toast). Not called while `Unsaved::can_save` is
    /// false.
    fn save(&mut self, _cx: &mut App) -> Task<Saved> {
        Task::ready(Saved::Done)
    }
    /// Whether the item saves the changes `unsaved` tells of without being asked: a close of its tab then calls `save` in place
    /// of a question, which comes only when that is refused.
    fn saves_itself(&self, _cx: &App) -> bool {
        false
    }
    /// The window is about to close or to open another folder: has the changes not saved yet kept where the next item of
    /// the same thing finds them. It answers when that is done or cannot be done soon.
    fn keep(&mut self, _cx: &mut App) -> Task<()> {
        Task::ready(())
    }
    /// Whether the changes `unsaved` tells of, as they are now, are kept: the window then closes without a question.
    fn is_kept(&self, _cx: &App) -> bool {
        false
    }
    /// The user closes the item without its changes: what is kept of them goes too. `close` follows.
    fn give_up(&mut self, _cx: &mut App) {}
    /// Whether the panel action can run now. Draw rule: read at the draw; the item announces nothing.
    fn action_state(&self, _action: &'static str, _cx: &App) -> ActionState {
        ActionState { enabled: true, reason: None }
    }
    /// The terminal the item shows, as `Ports.terminals` names it.
    fn terminal(&self) -> Option<TerminalTarget> {
        None
    }
    /// The same question as a probe that runs off the UI thread. `None`: the item holds no program.
    fn busy_probe(&self, _cx: &App) -> Option<points::BusyProbe> {
        None
    }
}
