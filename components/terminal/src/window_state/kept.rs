//! The other window's sessions that wait for a tab.

use std::path::Path;

use gpui_kit::App;
use terminal::TerminalNames;

use super::{TerminalWindow, shell};
use crate::handover::KeptSession;

/// What the label of a terminal that comes back is to the window's own names.
pub(crate) enum KeptName {
    Claimed,
    /// An own name that an open terminal has.
    Taken,
    UserGiven,
}

impl TerminalWindow {
    pub(crate) fn claim_own_name(&self, label: &str, cx: &App) -> KeptName {
        if !TerminalNames::is_own(label, &shell(cx)) {
            KeptName::UserGiven
        } else if self.names.borrow_mut().claim(label) {
            KeptName::Claimed
        } else {
            KeptName::Taken
        }
    }

    /// The host of `kept` has ended: the tabs that ask for these sessions are told so, and no host is reached.
    pub(crate) fn keep_of_gone_host(&self, kept: Vec<KeptSession>) {
        self.kept.replace(kept);
        self.host.host_gone();
    }

    /// The other window's sessions that no tab has asked for; they are the caller's to give tabs from now on.
    pub(crate) fn take_unasked(&self) -> Vec<KeptSession> {
        self.kept.take()
    }

    /// The state line is as old as the restart, and the user has worked in the other window since: they may have made
    /// an agent's terminal their own there. So all that came from it are theirs, until they give one to the agents.
    pub(crate) fn kept_are_the_users(&self, cx: &mut App) {
        for session in self.kept.borrow_mut().iter_mut() {
            session.agent.clear();
            session.given = false;
        }
        for (tab, _) in self.tabs_and_openers() {
            tab.update(cx, |tab, cx| tab.is_the_users(cx));
        }
    }

    /// The host was taken after the time the other window waited for it.
    pub(crate) fn is_taken_late(&self) -> bool {
        self.host.is_taken_late()
    }

    /// Another window's terminals belong to the folder they were handed over in: another one does not get them. A
    /// take that is already written still moves them here, so their sessions stay, to get tabs of their own.
    pub(crate) fn folder_opened(&self, folder: &Path) {
        let before = self.folder.replace(Some(folder.into()));
        if before.is_some_and(|before| before != folder) {
            self.other_folder.set(true);
            self.other.take();
            self.look.take();
        }
    }

    /// The session a kept tab of `label` comes back to; each is given once.
    pub(crate) fn claim_session(&self, label: &str) -> Option<KeptSession> {
        if self.other_folder.get() {
            return None;
        }
        let mut kept = self.kept.borrow_mut();
        let at = kept.iter().position(|session| session.label == label)?;
        Some(kept.remove(at))
    }
}
