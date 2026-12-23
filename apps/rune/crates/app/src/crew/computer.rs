//! Which computer this window's Crew state belongs to. `active_host_id` alone cannot say: a
//! switch through Troupe Connect replaces the link and leaves that id as it was.

use std::collections::BTreeSet;

use ui::overlay::ToastKind;

use crate::State;

impl State {
    /// The computer the link is made for, else the one the window shows (a page's own server and
    /// this desktop's have no id in their link).
    pub(crate) fn crew_computer(&self) -> String {
        let asked = self.session.host.as_ref().and_then(|host| host.config().expected_host_id.clone());
        asked.unwrap_or_else(|| self.host_switcher.active_host_id.clone())
    }

    /// Troupe Connect opens `host_id` in this window. Pairing again with the same computer goes
    /// this way too, and keeps what was typed for it.
    pub(crate) fn crew_opens_computer(&mut self, host_id: &str) {
        if self.session.remote_host.as_ref().is_some_and(|host| host.id == host_id) {
            return;
        }
        self.crew.host = None;
        if self.first_run.crew.host.is_some() {
            self.first_run.crew = Default::default();
        }
    }

    /// The computer opened as `was` told its id. It is the same one, so what was typed stays.
    pub(crate) fn crew_host_named(&mut self, was: &str, id: &str) {
        for host in [&mut self.crew.host, &mut self.first_run.crew.host] {
            if host.as_deref() == Some(was) {
                *host = Some(id.to_owned());
            }
        }
    }

    /// Whose job has text the host has not confirmed: typed, waiting, or on the wire.
    pub(crate) fn unsaved_jobs(&self) -> BTreeSet<String> {
        let role = &self.crew_ui.role;
        let typed = role.member.iter().filter(|_| role.edit.text != role.opened);
        typed
            .chain(role.drafts.iter().filter(|(_, draft)| draft.changed()).map(|(id, _)| id))
            .chain(role.queued.keys())
            .chain(role.sending.iter().map(|(id, _)| id))
            .map(|id| self.job_of(id))
            .collect()
    }

    /// Another computer's members can have the same ids, so these texts are not sent to it.
    pub(crate) fn warn_jobs_left_behind(&mut self, jobs: &BTreeSet<String>) {
        let what = match jobs.len() {
            0 => return,
            1 => jobs.iter().next().cloned().unwrap_or_default(),
            n => format!("{n} jobs"),
        };
        log::warn!("[crew.about] another computer opened with {} unsaved ROLE.md text(s)", jobs.len());
        self.toasts.push(
            self.now,
            ToastKind::Warning,
            format!("{what} may not be saved"),
            Some("You opened another computer first. Check it when you come back to this one."),
        );
    }
}
