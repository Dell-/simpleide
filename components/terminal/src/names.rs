//! What a terminal's tab is called.

pub(crate) struct Names {
    /// No other terminal of the window has it: "bash 1". It stays taken under the other two.
    pub(crate) own: String,
    pub(crate) given: Option<String>,
    /// Of the Claude Code session that runs in the terminal.
    pub(crate) session: Option<String>,
}

impl Names {
    pub(crate) fn new(own: String) -> Self {
        Self { own, given: None, session: None }
    }

    pub(crate) fn shown(&self) -> &str {
        self.given.as_ref().or(self.session.as_ref()).unwrap_or(&self.own)
    }

    /// Without the session's name: it ends with the session, and a tab that comes back would hold it as a given one.
    pub(crate) fn kept(&self) -> &str {
        self.given.as_ref().unwrap_or(&self.own)
    }

    /// Tells the tab from another one of the same name.
    pub(crate) fn full(&self) -> String {
        let shown = self.shown();
        if self.given.is_none() && self.session.is_none() { shown.into() } else { format!("{shown} ({})", self.own) }
    }
}
