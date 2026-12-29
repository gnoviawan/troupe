//! When this device's project prefs are saved (`createPrefsSaver` and `mergeRecoveredPrefs` in
//! `use-project-registry.ts`): never over prefs that could not be read, and again after a save
//! that failed.

use model::prefs::{Record, SecretName};
use model::projects::Event as ProjectEvent;

use crate::State;

/// `PREFS_SAVE_RETRY_MS`, in seconds. After the last one the next change or link tries again.
const RETRY_WAITS: [f64; 3] = [1.0, 5.0, 30.0];

#[derive(Default)]
pub(crate) struct PrefsSave {
    /// The newest state has not reached the host.
    owed: bool,
    failures: usize,
    due: Option<f64>,
    /// The save that starts now is a retry, not a change of the user's.
    retrying: bool,
    /// The newest save stopped at a secret the user was told about: no timer tries it again.
    refused: bool,
}

impl State {
    /// Saves `record`, or holds the save while the prefs on the host are unread: this device
    /// would write over what it never saw, and delete the secrets it doesn't know of.
    pub(crate) fn prefs_save(&mut self, record: Record, signature: String, drops: Vec<SecretName>) {
        if self.session.sidebar.prefs_unread {
            log::warn!("[project-prefs] the saved prefs are unread; the change waits for them");
            self.session.prefs_save.owed = true;
            // A form that was just saved stays as edited.
            self.session.secrets.refused = true;
            return self.projects_step(ProjectEvent::PrefsWriteFailed(signature));
        }
        let save = &mut self.session.prefs_save;
        let failures = if save.retrying { save.failures } else { 0 };
        *save = PrefsSave { failures, ..PrefsSave::default() };
        self.commit_project_prefs(record, signature, drops);
    }

    /// The host answered a save. A success says nothing of a newer save that failed meanwhile,
    /// so the retry of that one stays.
    pub(crate) fn prefs_saved(&mut self, ok: bool) {
        let now = self.now;
        let save = &mut self.session.prefs_save;
        if ok {
            // An older save: the tries of the newer one still count.
            if !save.owed {
                save.failures = 0;
            }
            return;
        }
        save.owed = true;
        if save.refused {
            return;
        }
        let Some(wait) = RETRY_WAITS.get(save.failures) else {
            return log::error!("[project-prefs] saving failed {} times; the next change or link tries again", save.failures + 1);
        };
        save.failures += 1;
        save.due = Some(save.due.map_or(now + wait, |due| due.min(now + wait)));
    }

    /// A secret could not be stored, so the prefs were not saved and the user was told: the next
    /// change or link tries again, not a timer that tells it again.
    pub(crate) fn prefs_save_refused(&mut self) {
        let save = &mut self.session.prefs_save;
        (save.owed, save.refused) = (true, true);
    }

    /// A save waits for the prefs to be read.
    pub(crate) fn prefs_save_held(&self) -> bool {
        self.session.prefs_save.owed && self.session.sidebar.prefs_unread
    }

    /// Saves what a failed or held save left, now that the host can take it.
    pub(crate) fn prefs_save_owed(&mut self) {
        let save = &mut self.session.prefs_save;
        if save.owed {
            save.failures = 0;
            self.prefs_save_again();
        }
    }

    fn prefs_save_again(&mut self) {
        if self.session.sidebar.prefs_unread {
            return;
        }
        log::info!("[project-prefs] saving again");
        let save = &mut self.session.prefs_save;
        (save.owed, save.due, save.retrying) = (false, None, true);
        self.projects_step(ProjectEvent::PersistProjectPrefs);
        self.session.prefs_save.retrying = false;
    }

    /// Tries a failed save again on a live link. Returns when to wake next.
    pub(crate) fn prefs_save_tick(&mut self, now: f64) -> Option<f64> {
        // Unread prefs hold every save; reading them wakes this one.
        let ready = self.session.status == client::link::Status::Live && !self.session.sidebar.prefs_unread;
        let due = self.session.prefs_save.due.filter(|_| ready)?;
        if due > now {
            return Some(due);
        }
        self.prefs_save_again();
        self.session.prefs_save.due
    }

    /// The prefs are read after all: each open project takes the saved fields it has no value
    /// for. One that was set meanwhile stays.
    pub(crate) fn prefs_fill_projects(&mut self, record: Option<&Record>) {
        for project in &mut self.session.projects.store.projects {
            let saved = record.and_then(|record| record.projects.iter().find(|(id, _)| **id == project.id));
            if let Some((_, saved)) = saved {
                project.client.fill(saved);
            }
        }
    }
}
