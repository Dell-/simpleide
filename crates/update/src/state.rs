use crate::{Build, Release, Scan, ScanProblem, Version};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateState {
    Current,
    Waiting(Build),
    RestartWaiting(Version),
    /// A newer release that the user has to install by hand.
    Released(Release),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub state_changed: bool,
    /// Unreadable manifests not reported by the previous scan (each is shown once).
    pub newly_unreadable: Vec<ScanProblem>,
}

/// The per-window model: the own version, the state and the unreadable manifests already reported.
pub struct Updates {
    own: Version,
    state: UpdateState,
    reported: Vec<ScanProblem>,
}

impl Updates {
    pub fn new(own: Version) -> Updates {
        Updates { own, state: UpdateState::Current, reported: Vec::new() }
    }

    pub fn take(&mut self, scan: Scan) -> Change {
        let state = state_for(self.own, &scan);
        let unreadable: Vec<ScanProblem> =
            scan.problems.into_iter().filter(|problem| matches!(problem, ScanProblem::Unreadable { .. })).collect();
        let newly_unreadable = unreadable.iter().filter(|p| !self.reported.contains(p)).cloned().collect();
        self.reported = unreadable;
        let state_changed = state != self.state;
        self.state = state;
        Change { state_changed, newly_unreadable }
    }

    /// What `latest_release` found, where this copy installs nothing. Returns whether the state changed.
    pub fn released(&mut self, release: Release) -> bool {
        let state = if release.version > self.own { UpdateState::Released(release) } else { UpdateState::Current };
        let changed = state != self.state;
        self.state = state;
        changed
    }

    pub fn state(&self) -> &UpdateState {
        &self.state
    }
}

/// A build counts only above both the own and the installed version: never a downgrade.
fn state_for(own: Version, scan: &Scan) -> UpdateState {
    if let Some(build) = &scan.newest
        && build.version > own
        && Some(build.version) > scan.installed
    {
        return UpdateState::Waiting(build.clone());
    }
    match scan.installed {
        Some(installed) if installed > own => UpdateState::RestartWaiting(installed),
        _ => UpdateState::Current,
    }
}
