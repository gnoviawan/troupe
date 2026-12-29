//! How often each approval rule was used, kept without a file write per use.
//!
//! A use changes only the counts in memory. They are saved with the next
//! change of the crew, or else at most every [`SAVE_EVERY`], at shutdown and
//! before the server restarts itself, and nobody is told: `crew_rules` answers
//! the counts of this moment, the `crew` view those of its last announced
//! change. A crash loses the uses since the last save. The ledger entry of
//! each decision is not part of this: it is written before the agent gets its
//! answer.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use tokio::runtime::Handle;

use super::store::{now_ms, persist, CrewStore, Durability};

/// How long a use may stay in memory only.
pub(super) const SAVE_EVERY: Duration = Duration::from_secs(30);

/// Save the counts of `store` on `handle` for as long as the store lives. The
/// words of notes and skills a person removed a day ago go at the same time.
pub fn save_regularly(store: &Arc<CrewStore>, handle: &Handle) {
    let store = Arc::downgrade(store);
    handle.spawn(async move {
        loop {
            tokio::time::sleep(SAVE_EVERY).await;
            let Some(store) = store.upgrade() else { return };
            let now = now_ms();
            store.known.drop_gone(now);
            if !store.unsaved_uses.load(Ordering::Acquire)
                && !store.remembered.has_past(now)
                && !store.skills.has_past(now)
                && !store.known.is_unsaved()
            {
                continue;
            }
            let saved = tokio::task::spawn_blocking(move || {
                store.save_rule_uses();
                store.drop_past(now);
                store.drop_past_skills(now);
            });
            if saved.await.is_err() {
                log::warn!("[crew-approvals] saving the rule counts did not finish");
            }
        }
    });
}

impl CrewStore {
    /// Count one use of the rule `id`, in memory. Call with the writer lock
    /// held, so a change being saved never drops it.
    pub(super) fn count_rule_use(&self, id: &str) {
        let mut state = self.state.lock();
        let Some(rule) = state.rules.iter_mut().find(|rule| rule.id == id) else {
            return;
        };
        rule.uses = rule.uses.saturating_add(1);
        rule.last_used_at = Some(now_ms());
        self.unsaved_uses.store(true, Ordering::Release);
    }

    /// Save the counts and the known addresses that are in memory only. What
    /// cannot be saved stays for the next try.
    pub fn save_rule_uses(&self) {
        self.known.save();
        let _writer = self.writer.lock();
        if !self.unsaved_uses.load(Ordering::Acquire) || self.writable().is_err() {
            return;
        }
        match persist(&self.path, &self.state()) {
            Ok(Durability::Durable) => self.unsaved_uses.store(false, Ordering::Release),
            Ok(Durability::VisibleNotDurable(_)) | Err(_) => {
                log::warn!("[crew-approvals] the rule counts could not be saved yet");
            }
        }
    }
}
