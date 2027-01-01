//! What a routine that watches a web page keeps of it: one row, gone when the
//! routine is deleted or watches something else. It belongs to the generation
//! of [`super::events`]: turned on again, the routine begins anew and knows only
//! which prices a person was asked about. What a look found and the run that
//! tells it are one write.

use rusqlite::{params, Connection, OptionalExtension};

use super::events::{read_state, unchanged};
use super::runs::{insert_run_in, settle_in, Cadence};
use super::{get_live, AutomationStore, StoreResult};
use crate::automation::events::EventTrigger;
use crate::automation::model::{Automation, AutomationId, Run, SettledStatus};
use crate::automation::page::{Judged, Next, PageState, PageWatch, Verdict};
use crate::automation::schedule::compute_next_run;

/// Every way to delete an automation sets `deleted_at`, so the text of its page
/// goes with it here.
pub(super) const TABLE: &str = "
CREATE TABLE automation_page (
    automation_id TEXT PRIMARY KEY,
    generation INTEGER NOT NULL,
    state_json TEXT NOT NULL
);
CREATE TRIGGER automation_page_deleted AFTER UPDATE OF deleted_at ON automation
WHEN NEW.deleted_at IS NOT NULL BEGIN
    DELETE FROM automation_page WHERE automation_id = NEW.id;
END;
";

/// What storing a look led to.
pub(in crate::automation) enum PageOutcome {
    /// The routine changed, or another look was faster; nothing was used.
    Stale,
    Quiet,
    /// The run is stored as `running`, with what changed.
    Fired(Box<Run>),
    /// The failure is on record as a run.
    Failed,
}

impl AutomationStore {
    /// The generation of `id` and what is known of its page in it.
    pub(in crate::automation) fn page_state(
        &self,
        id: &AutomationId,
    ) -> StoreResult<(i64, PageState)> {
        read_page(&*self.conn()?, id)
    }

    /// Stores what a look at the page of `automation` in `generation` led to.
    /// `run` is the one to record when there is something to tell.
    pub(in crate::automation) fn commit_page(
        &self,
        automation: &Automation,
        generation: i64,
        judged: Judged,
        mut run: Run,
        now_ms: i64,
    ) -> StoreResult<PageOutcome> {
        let id = &automation.id;
        let Judged {
            mut state,
            verdict,
            next,
        } = judged;
        let db = self.conn()?;
        let tx = db.unchecked_transaction()?;
        let Some(before) = unchanged(&tx, automation, generation)? else {
            return Ok(PageOutcome::Stale);
        };
        if read_page(&tx, id)?.1.serial + 1 != state.serial {
            return Ok(PageOutcome::Stale);
        }
        let outcome = match verdict {
            Verdict::Quiet => PageOutcome::Quiet,
            Verdict::Tell(event) => {
                run.event = Some(event);
                insert_run_in(&tx, &run)?;
                state.told_by(run.id.as_str());
                PageOutcome::Fired(Box::new(run))
            }
            Verdict::Fail(problem) => {
                insert_run_in(&tx, &run)?;
                let reason = crate::automation::model::wire_name(&problem);
                settle_in(
                    &tx,
                    &run.id,
                    SettledStatus::Failed,
                    Some(&reason),
                    None,
                    now_ms,
                    Cadence::Keep,
                )?;
                PageOutcome::Failed
            }
        };
        write_page(&tx, id, generation, &state)?;
        let failing = state.is_failing();
        tx.execute(
            "UPDATE automation_event_state SET failing = ?1,
                baselined_at = COALESCE(baselined_at, ?2), last_ok_at = COALESCE(?2, last_ok_at)
             WHERE automation_id = ?3",
            params![failing, (!failing).then_some(now_ms), id.as_str()],
        )?;
        if before.failing && !failing {
            tx.execute(
                "UPDATE automation SET consecutive_errors = 0 WHERE id = ?1",
                params![id.as_str()],
            )?;
        }
        match next {
            Next::AsPlanned => {}
            Next::At(at) => plan(&tx, id, at)?,
            Next::NotBefore(at) => {
                tx.execute(
                    "UPDATE automation SET next_run_at = ?1
                     WHERE id = ?2 AND enabled = 1 AND next_run_at < ?1",
                    params![at, id.as_str()],
                )?;
            }
            Next::Never => {
                tx.execute(
                    "UPDATE automation SET enabled = 0, next_run_at = NULL WHERE id = ?1",
                    params![id.as_str()],
                )?;
            }
        }
        tx.commit()?;
        Ok(outcome)
    }

    /// Takes the look a person had when they turned `id` on as its first one,
    /// unless the engine had one meanwhile.
    pub(in crate::automation) fn seed_page(
        &self,
        id: &AutomationId,
        watch: &PageWatch,
        judged: &Judged,
    ) -> StoreResult<()> {
        let db = self.conn()?;
        let tx = db.unchecked_transaction()?;
        let (generation, known) = read_page(&tx, id)?;
        let is_of = |live: &Automation| match live.event() {
            Some(EventTrigger::Page(now)) => live.armed() && now.same_source(watch),
            Some(EventTrigger::AppItems(_)) | None => false,
        };
        if !get_live(&tx, id)?.as_ref().is_some_and(is_of) || known.serial > 0 {
            return Ok(());
        }
        let mut state = judged.state.clone();
        state.recall(&known);
        write_page(&tx, id, generation, &state)?;
        if let Next::At(at) = judged.next {
            plan(&tx, id, at)?;
        }
        tx.commit()?;
        Ok(())
    }

    #[cfg(test)]
    pub(in crate::automation) fn pages_kept(&self) -> i64 {
        let db = self.conn().unwrap();
        db.query_row("SELECT COUNT(*) FROM automation_page", [], |r| r.get(0))
            .unwrap()
    }
}

/// Moves the next look to `at`.
fn plan(db: &Connection, id: &AutomationId, at: i64) -> StoreResult<()> {
    db.execute(
        "UPDATE automation SET next_run_at = ?1 WHERE id = ?2 AND enabled = 1",
        params![at, id.as_str()],
    )?;
    Ok(())
}

fn read_page(db: &Connection, id: &AutomationId) -> StoreResult<(i64, PageState)> {
    let generation = read_state(db, id)?.generation;
    let stored: Option<(String, i64)> = db
        .query_row(
            "SELECT state_json, generation FROM automation_page WHERE automation_id = ?1",
            params![id.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((stored, of)) = stored else {
        return Ok((generation, PageState::default()));
    };
    let state = serde_json::from_str(&stored).unwrap_or_else(|_| {
        log::warn!("[Automation] what {id} knew of its page cannot be read; it begins anew");
        PageState::default()
    });
    // From before it was turned on again.
    let state = if of == generation {
        state
    } else {
        state.begun_anew()
    };
    Ok((generation, state))
}

fn write_page(
    db: &Connection,
    id: &AutomationId,
    generation: i64,
    state: &PageState,
) -> StoreResult<()> {
    db.execute(
        "INSERT OR REPLACE INTO automation_page (automation_id, generation, state_json)
         VALUES (?1, ?2, ?3)",
        params![id.as_str(), generation, serde_json::to_string(state)?],
    )?;
    Ok(())
}

/// Whether a person has to pick the price of `routine` again.
pub(super) fn waits_for_pick(db: &Connection, routine: &Automation) -> bool {
    matches!(routine.event(), Some(EventTrigger::Page(_)))
        && read_page(db, &routine.id).is_ok_and(|(_, state)| state.waits_for_pick())
}

/// The routine watches something else now, or nothing.
pub(super) fn forget(db: &Connection, id: &AutomationId) -> StoreResult<()> {
    db.execute(
        "DELETE FROM automation_page WHERE automation_id = ?1",
        params![id.as_str()],
    )?;
    Ok(())
}

/// `run` never reached its chat: what it was to tell is new again, and a price
/// watch that ended with it goes on.
pub(super) fn take_back(db: &Connection, run: &Run) -> StoreResult<()> {
    let id = &run.automation_id;
    let (generation, mut state) = read_page(db, id)?;
    let was_over = state.over.is_some();
    if !state.take_back(run.id.as_str()) {
        return Ok(());
    }
    write_page(db, id, generation, &state)?;
    log::info!(
        "[Automation] run {} did not reach its chat; what changed on the page is new again",
        run.id
    );
    let Some(live) = get_live(db, id)?.filter(|_| was_over) else {
        return Ok(());
    };
    let next = live
        .cadence()
        .and_then(|cadence| compute_next_run(&cadence, run.started_at).ok().flatten());
    db.execute(
        "UPDATE automation SET enabled = 1, next_run_at = ?1
         WHERE id = ?2 AND enabled = 0 AND revision = ?3 AND approved_revision = revision",
        params![next, id.as_str(), super::to_i64(run.revision)],
    )?;
    Ok(())
}
