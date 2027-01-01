//! Looks at the page a routine watches. A look never starts a run while one of
//! the routine is active or outside its hours. Logs carry ids, counts, times and
//! reasons, never the address, the text or a price.

use std::sync::Arc;
use std::time::Instant;

use troupe_protocol::ws::{CrewPageProblem, CrewPageTried};

use super::{new_run, Engine};
use crate::automation::events::EventTrigger;
use crate::automation::model::{wire_name, Automation, AutomationId, RunTrigger};
use crate::automation::page::{Looked, PageState, PageWatch, Refusal, Verdict};
use crate::automation::scope::Scope;
use crate::automation::store::{ClaimOutcome, PageOutcome, StoreResult};

/// A person who presses again sooner gets what the last look brought.
const LOOKED_JUST_NOW_MS: i64 = 60 * 1000;

impl Engine {
    /// Looks at `automation`'s page in the background; `scheduled_for` is the
    /// slot that was claimed.
    pub(super) fn start_page_look(self: &Arc<Self>, automation: Automation, scheduled_for: i64) {
        let engine = Arc::clone(self);
        self.tasks.spawn(async move {
            engine.look_and_tell(&automation, scheduled_for).await;
        });
    }

    /// Looks at the page of the routine `id` for a person who asks for it now.
    /// Nothing happens when it is off, or was looked at a moment ago.
    pub(in crate::automation) async fn look_now(
        self: &Arc<Self>,
        id: &AutomationId,
    ) -> StoreResult<()> {
        let now = self.now_ms();
        let watches = |it: &Automation| matches!(it.event(), Some(EventTrigger::Page(_)));
        let Some(routine) = self.store.get(id)?.filter(watches) else {
            return Ok(());
        };
        let tried_at = self.store.page_state(id)?.1.tried_at;
        let just_now = tried_at.is_some_and(|at| (0..LOOKED_JUST_NOW_MS).contains(&(now - at)));
        let Some(slot) = routine.next_run_at.filter(|_| !just_now) else {
            return Ok(());
        };
        // Of two that ask at once, or of this and the engine, one looks.
        if let ClaimOutcome::Claimed { automation, .. } = self.store.claim_due(id, slot, now)? {
            self.look_and_tell(&automation, now).await;
        }
        Ok(())
    }

    async fn look_and_tell(self: &Arc<Self>, automation: &Automation, scheduled_for: i64) {
        if let Err(error) = self.watch_page(automation, scheduled_for).await {
            log::error!("[Automation] look of {} failed: {error}", automation.id);
        }
        // The next look moved, whatever this one found.
        self.notify(&automation.project_id, Some(&automation.id));
    }

    async fn watch_page(
        self: &Arc<Self>,
        automation: &Automation,
        scheduled_for: i64,
    ) -> StoreResult<()> {
        let id = &automation.id;
        let Some(EventTrigger::Page(watch)) = automation.event() else {
            return Ok(());
        };
        let now = self.now_ms();
        let paused = Scope::member(&automation.project_id).is_none_or(|member| {
            let chats = self.member_chats.as_ref();
            chats.is_some_and(|chats| chats.paused(&member))
        });
        if paused {
            log::debug!("[Automation] look of {id} left out: paused");
            return Ok(());
        }
        let (generation, state) = self.store.page_state(id)?;
        // The first looks start nothing, so they do not wait for the hours.
        if !state.is_new() && !self.may_tell(automation, watch, now)? {
            return Ok(());
        }
        let started = Instant::now();
        let looked = tokio::select! {
            looked = self.pages.look(watch, &state, now) => looked,
            () = self.shutdown.cancelled() => return Ok(()),
        };
        log::info!(
            "[Automation] looked at the page of {id}: {} in {} ms",
            match &looked {
                Ok(Looked::Same) => "as before".to_string(),
                Ok(Looked::Read(_)) => "read".to_string(),
                Err(refusal) => wire_name(&refusal.problem),
            },
            started.elapsed().as_millis()
        );
        self.tell(
            automation,
            watch,
            (generation, &state),
            looked,
            scheduled_for,
        )
    }

    fn may_tell(&self, automation: &Automation, watch: &PageWatch, now: i64) -> StoreResult<bool> {
        let id = &automation.id;
        let waits = if !watch.active_at(now) {
            "outside its hours"
        } else if self.active.lock().contains_key(id) || self.store.has_active_run(id)? {
            "a run is active"
        } else {
            return Ok(true);
        };
        log::debug!("[Automation] look of {id} left out: {waits}");
        Ok(false)
    }

    /// Stores what `looked` brought and starts a run when there is something to
    /// tell.
    fn tell(
        self: &Arc<Self>,
        automation: &Automation,
        watch: &PageWatch,
        (generation, state): (i64, &PageState),
        looked: Result<Looked, Refusal>,
        scheduled_for: i64,
    ) -> StoreResult<()> {
        let id = &automation.id;
        // Held until the run is known, so a manual run cannot start between.
        let active = self.active.lock();
        if self.shutdown.is_cancelled() {
            return Ok(());
        }
        let now = self.now_ms();
        let judged = state.judge(watch, looked, now);
        if matches!(judged.verdict, Verdict::Tell(_)) {
            // The hours may have ended while the page loaded. What was found is
            // not stored, so the next look finds it again.
            let busy = active.contains_key(id) || self.store.has_active_run(id)?;
            if busy || !watch.active_at(now) {
                return Ok(());
            }
        }
        let run = new_run(automation, RunTrigger::Event, scheduled_for, now);
        match self
            .store
            .commit_page(automation, generation, judged, run, now)?
        {
            PageOutcome::Fired(run) => {
                let changes = run.event.as_ref().map_or(0, |event| event.count);
                log::info!("[Automation] {changes} change(s) for {id}");
                self.begin(active, automation, &run);
            }
            PageOutcome::Failed => {
                log::warn!("[Automation] the page of {id} cannot be read; its person is told");
            }
            PageOutcome::Stale => log::info!("[Automation] {id} changed during its look"),
            PageOutcome::Quiet => {}
        }
        Ok(())
    }

    /// The first look at the page of `watch`, before a person turns it on.
    pub(in crate::automation) async fn look_before(
        &self,
        watch: &PageWatch,
    ) -> Result<Looked, Refusal> {
        let looked = self
            .pages
            .look(watch, &PageState::default(), self.now_ms())
            .await?;
        match &looked {
            Looked::Same => Err(CrewPageProblem::NoAnswer.into()),
            Looked::Read(reading) => match PageState::refusal(watch, reading) {
                Some(problem) => Err(problem.into()),
                None => Ok(looked),
            },
        }
    }

    /// What a routine could watch at `address`.
    pub(in crate::automation) async fn try_page(
        &self,
        address: &str,
    ) -> Result<CrewPageTried, Refusal> {
        self.pages.try_out(address, self.now_ms()).await
    }

    /// Whether nothing runs in the background.
    #[cfg(test)]
    pub(in crate::automation) fn is_idle(&self) -> bool {
        self.tasks.is_empty()
    }
}
