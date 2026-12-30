//! The project switch's "Switching project…" indicator and its failure (React
//! `ProjectSwitchIndicator.tsx`, `project-switch/status-store.ts` and `coordinator.ts`).
//!
//! A pick selects the project at once. Its workspace record is read the first time it is
//! shown (`sync::show_active_project`), and that read is the only step that waits: while it is
//! out the switch is pending. A pending switch that lasts [`DELAY`] shows the pill; one that
//! lands sooner shows nothing. If the read fails while another project's tree is on screen,
//! the switch is rolled back to that project and an error toast says so (`rollBack`); on first
//! boot there is nothing to go back to, so the project opens on a fresh tree as in React.
//!
//! Neither step touches a terminal: live PTY sessions belong to the host and the parked
//! trees keep their tabs, so a switch, and its rollback, only choose which tree is shown.

use crate::State;

/// A switch that lands within this time shows nothing (`SWITCH_INDICATOR_DELAY_MS`), seconds.
pub const DELAY: f64 = 0.15;
/// The pill's key.
pub const INDICATOR: &str = "project-switch-indicator";
/// The failure toast's title.
pub const FAILED: &str = "Could not switch project. Try again.";

/// The indicator's clock: which switch it is timing and whether its pill shows.
#[derive(Default)]
pub struct SwitchUi {
    /// The project the pill is timing, with the clock time it became pending.
    pending: Option<(String, f64)>,
    /// The pill shows (the pending switch outlasted [`DELAY`]).
    pub visible: bool,
}

impl State {
    /// The project a switch is loading: it is selected, and its tree is not the one shown.
    pub(crate) fn project_switch_pending(&self) -> Option<&str> {
        let active = self.active_project()?;
        (self.session.workspace.project() != Some(active.id.as_str())).then_some(active.id.as_str())
    }

    /// Each poll: start timing a newly pending switch (a newer pick restarts the delay), show
    /// the pill once the delay passed and hide it when the switch settles. Returns whether the
    /// frame changed and when the pill is next due.
    pub(crate) fn project_switch_tick(&mut self, now: f64) -> (bool, Option<f64>) {
        let pending = self.project_switch_pending().map(str::to_owned);
        let ui = &mut self.project_switch;
        let mut changed = false;
        if pending.as_deref() != ui.pending.as_ref().map(|(id, _)| id.as_str()) {
            changed = std::mem::replace(&mut ui.visible, false);
            ui.pending = pending.map(|id| (id, now));
            if ui.pending.is_some() {
                log::info!("[project-switch] a switch is loading");
            }
        }
        let Some((_, since)) = ui.pending.as_ref() else { return (changed, None) };
        if ui.visible {
            return (changed, None);
        }
        let due = since + DELAY;
        if now >= due {
            ui.visible = true;
            log::info!("[project-switch] the switch is slow; showing the indicator");
            return (true, None);
        }
        (changed, Some(due))
    }

    /// `rollBack`: the workspace record of `project_id` could not be read. With another
    /// project's tree on screen the pick is undone and the user is told; returns true when it
    /// was. Without one (first boot), or when a newer pick superseded this one, returns false
    /// and the caller opens a fresh tree or ignores the answer.
    pub(crate) fn project_switch_failed(&mut self, project_id: &str) -> bool {
        let still_picked = self.active_project().map(|p| p.id.as_str()) == Some(project_id);
        let Some(committed) = self.session.workspace.project().map(str::to_owned).filter(|c| c != project_id) else {
            return false;
        };
        if !still_picked {
            return false;
        }
        log::warn!("[project-switch] switch to a project failed; going back to the shown project");
        self.session.sync.reading = None;
        self.toast_error(FAILED, "");
        self.projects_step(model::projects::Event::SelectProject(committed));
        true
    }
}

#[cfg(test)]
#[path = "project_switch_tests.rs"]
mod tests;
