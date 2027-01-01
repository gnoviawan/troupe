//! What an event routine has already seen of its app. A generation starts
//! each time the routine is turned on or watches something else, and its
//! first check only takes note of what is there. Marking an item seen and
//! recording the run it starts are one write. An item is known by its key and
//! by where it was listed: two lists may use the same keys.

use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension};

use super::runs::{insert_run_in, settle_in, Cadence};
use super::{armed_next_run, get_live, pages, AutomationStore, StoreResult};
use crate::automation::engine::MISSED_REASON;
use crate::automation::events::{batch, keeps_known, EventTrigger, Found, RunEvent};
use crate::automation::model::{Automation, AutomationId, Run, RunId, RunStatus, SettledStatus};
use crate::automation::schedule::backoff_ms;
use crate::automation::scope::Missed;

/// An item may carry a time a little before it reached the app.
const ARRIVAL_SLACK_MS: i64 = 15 * 60 * 1000;
/// An item that was on no list for this long is forgotten.
const SEEN_RETENTION_MS: i64 = 90 * 24 * 60 * 60 * 1000;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EventState {
    pub generation: i64,
    /// `None` until the first check of this generation succeeded.
    pub baselined_at: Option<i64>,
    /// The last check failed, and its failure is on record.
    pub failing: bool,
    /// Checks were missed since the last one that succeeded.
    pub missed: bool,
}

/// What a check that succeeded led to.
#[derive(Debug, Clone, PartialEq)]
pub enum PollOutcome {
    /// The routine changed while the app was asked; nothing was used.
    Stale,
    Quiet,
    /// The first check: this many items are now seen.
    Baselined(usize),
    /// New items were left out, as the routine wants of missed checks.
    Missed(Box<Run>),
    /// The run is stored as `running` with its items, which are now seen.
    Fired(Box<Run>),
}

impl AutomationStore {
    pub fn event_state(&self, id: &AutomationId) -> StoreResult<EventState> {
        read_state(&*self.conn()?, id)
    }

    /// Notes that checks of `id` are being missed.
    pub fn mark_events_missed(&self, id: &AutomationId) -> StoreResult<()> {
        self.conn()?.execute(
            "UPDATE automation_event_state SET missed = 1 WHERE automation_id = ?1",
            params![id.as_str()],
        )?;
        Ok(())
    }

    /// Runs of `id` that got items since `since` (epoch ms).
    pub fn event_runs_since(&self, id: &AutomationId, since: i64) -> StoreResult<u32> {
        Ok(self.conn()?.query_row(
            "SELECT COUNT(*) FROM automation_run
             WHERE automation_id = ?1 AND event_json IS NOT NULL AND status != 'skipped'
               AND started_at >= ?2",
            params![id.as_str(), since],
            |r| r.get(0),
        )?)
    }

    /// Takes what a check of `automation` in `generation` found. `run` is the
    /// run to record if something is new; it gets the items here.
    pub fn commit_poll(
        &self,
        automation: &Automation,
        generation: i64,
        found: &[Found],
        mut run: Run,
        now_ms: i64,
    ) -> StoreResult<PollOutcome> {
        let Some(EventTrigger::AppItems(source)) = automation.event() else {
            return Ok(PollOutcome::Stale);
        };
        let source = source.list_hash();
        let id = &automation.id;
        let db = self.conn()?;
        let tx = db.unchecked_transaction()?;
        let Some(state) = unchanged(&tx, automation, generation)? else {
            return Ok(PollOutcome::Stale);
        };
        let mark =
            |items: &[&Found], run: Option<&RunId>| mark_seen(&tx, id, &source, items, run, now_ms);
        let mut listed = HashSet::new();
        let mut unseen: Vec<&Found> = Vec::new();
        for item in found {
            if !listed.insert(item.key_hash.as_str()) {
                continue;
            }
            // What is still listed is remembered for longer.
            let known = tx.execute(
                "UPDATE automation_event_seen SET seen_at = ?1
                 WHERE automation_id = ?2 AND source_hash = ?3 AND key_hash = ?4",
                params![now_ms, id.as_str(), source, item.key_hash],
            )?;
            if known == 0 {
                unseen.push(item);
            }
        }
        let mut baselined_at = state.baselined_at;
        let outcome = if let Some(since) = state.baselined_at {
            // An older item that only now fits on the app's list is not new.
            let (mut new, old): (Vec<&Found>, Vec<&Found>) = unseen
                .into_iter()
                .partition(|f| f.at.is_none_or(|at| at >= since - ARRIVAL_SLACK_MS));
            mark(&old, None)?;
            // What waited longest goes first, then what has no time; those
            // stay in the app's order.
            new.sort_by_key(|f| (f.at.is_none(), f.at));
            if new.is_empty() {
                PollOutcome::Quiet
            } else if state.missed && automation.missed == Missed::Skip {
                mark(&new, None)?;
                baselined_at = Some(now_ms);
                run.status = RunStatus::Skipped;
                run.finished_at = Some(now_ms);
                run.stop_reason = Some(MISSED_REASON.to_string());
                run.event = Some(RunEvent {
                    count: u32::try_from(new.len()).unwrap_or(u32::MAX),
                    items: Vec::new(),
                    page: None,
                    notice: None,
                });
                insert_run_in(&tx, &run)?;
                PollOutcome::Missed(Box::new(run))
            } else {
                let (event, taken) = batch(&new);
                run.event = Some(event);
                insert_run_in(&tx, &run)?;
                mark(&new[..taken], Some(&run.id))?;
                PollOutcome::Fired(Box::new(run))
            }
        } else {
            mark(&unseen, None)?;
            baselined_at = Some(now_ms);
            PollOutcome::Baselined(unseen.len())
        };
        tx.execute(
            "INSERT INTO automation_event_state
                (automation_id, generation, baselined_at, last_ok_at, failing, missed)
             VALUES (?1, ?2, ?3, ?4, 0, 0)
             ON CONFLICT(automation_id) DO UPDATE SET baselined_at = excluded.baselined_at,
                last_ok_at = excluded.last_ok_at, failing = 0, missed = 0",
            params![id.as_str(), generation, baselined_at, now_ms],
        )?;
        if state.failing || state.baselined_at.is_none() {
            tx.execute(
                "UPDATE automation SET consecutive_errors = 0 WHERE id = ?1",
                params![id.as_str()],
            )?;
        }
        tx.commit()?;
        Ok(outcome)
    }

    /// Records that a check failed. The first failure after a check that
    /// worked is a `failed` run; the next ones only space the checks out.
    /// Answers whether it recorded a run.
    pub fn fail_poll(
        &self,
        automation: &Automation,
        generation: i64,
        run: &Run,
        reason: &str,
        now_ms: i64,
    ) -> StoreResult<bool> {
        let id = &automation.id;
        let db = self.conn()?;
        let tx = db.unchecked_transaction()?;
        let Some(state) = unchanged(&tx, automation, generation)? else {
            return Ok(false);
        };
        if state.failing {
            let errors: u32 = tx.query_row(
                "SELECT consecutive_errors FROM automation WHERE id = ?1",
                params![id.as_str()],
                |r| r.get(0),
            )?;
            let errors = errors.saturating_add(1);
            tx.execute(
                "UPDATE automation SET consecutive_errors = ?1,
                    next_run_at = MAX(next_run_at, ?2) WHERE id = ?3",
                params![
                    errors,
                    now_ms + backoff_ms(errors).unwrap_or(0),
                    id.as_str()
                ],
            )?;
        } else {
            insert_run_in(&tx, run)?;
            settle_in(
                &tx,
                &run.id,
                SettledStatus::Failed,
                Some(reason),
                None,
                now_ms,
                Cadence::Follow,
            )?;
            tx.execute(
                "INSERT INTO automation_event_state (automation_id, generation, failing)
                 VALUES (?1, ?2, 1)
                 ON CONFLICT(automation_id) DO UPDATE SET failing = 1",
                params![id.as_str(), generation],
            )?;
        }
        tx.commit()?;
        Ok(!state.failing)
    }

    /// Forgets items that were on no list for long, also those of a list the
    /// routine no longer watches, and all of deleted routines. While a
    /// routine is on, the time counts to its last check that worked, so a
    /// host that was off does not forget what it saw.
    pub fn prune_events(&self, now_ms: i64) -> StoreResult<()> {
        let db = self.conn()?;
        db.execute(
            "DELETE FROM automation_event_seen WHERE seen_at < ?1 - ?2 AND NOT EXISTS (
                SELECT 1 FROM automation_event_state s
                JOIN automation a ON a.id = s.automation_id
                WHERE s.automation_id = automation_event_seen.automation_id
                  AND a.enabled = 1 AND a.approved_revision = a.revision
                  AND automation_event_seen.seen_at >= s.last_ok_at - ?2)",
            params![now_ms, SEEN_RETENTION_MS],
        )?;
        db.execute(
            "DELETE FROM automation_event_seen WHERE automation_id IN (
                SELECT id FROM automation WHERE deleted_at IS NOT NULL)",
            [],
        )?;
        db.execute(
            "DELETE FROM automation_event_state WHERE automation_id IN (
                SELECT id FROM automation WHERE deleted_at IS NOT NULL)",
            [],
        )?;
        Ok(())
    }
}

/// When `next` runs next. An event routine that was just turned on, or now
/// watches something else, starts over: a check is due at once, and it only
/// takes note of what is there. Any other change keeps what was seen.
pub(super) fn next_slot(
    db: &Connection,
    current: Option<&Automation>,
    next: &Automation,
    now_ms: i64,
) -> StoreResult<Option<i64>> {
    let slot = armed_next_run(next, now_ms);
    let before = current.and_then(Automation::event);
    let after = next.event();
    if before.is_some_and(|before| after.is_none_or(|after| !keeps_known(before, after))) {
        pages::forget(db, &next.id)?;
    }
    if after.is_none() && before.is_some() {
        // It checks nothing any more, so what it saw may age.
        db.execute(
            "DELETE FROM automation_event_state WHERE automation_id = ?1",
            params![next.id.as_str()],
        )?;
    }
    let Some(watched) = after.filter(|_| next.armed()) else {
        return Ok(slot);
    };
    let watching = current.filter(|current| {
        current.armed()
            && !pages::waits_for_pick(db, current)
            && current
                .event()
                .is_some_and(|before| before.same_source(watched))
    });
    if let Some(current) = watching {
        // A check that is due stays due.
        return Ok(current.next_run_at.filter(|at| *at <= now_ms).or(slot));
    }
    db.execute(
        "INSERT INTO automation_event_state (automation_id, generation) VALUES (?1, 1)
         ON CONFLICT(automation_id) DO UPDATE SET
            generation = automation_event_state.generation + 1,
            baselined_at = NULL, failing = 0, missed = 0",
        params![next.id.as_str()],
    )?;
    Ok(Some(now_ms))
}

/// The items of a run whose turn never started are new again, and so is what
/// changed on a page.
pub(super) fn release(db: &Connection, run: &Run) -> StoreResult<()> {
    pages::take_back(db, run)?;
    let released = db.execute(
        "DELETE FROM automation_event_seen WHERE automation_id = ?1 AND run_id = ?2",
        params![run.automation_id.as_str(), run.id.as_str()],
    )?;
    if released > 0 {
        log::info!(
            "[Automation] run {} did not reach its chat; {released} item(s) are new again",
            run.id
        );
    }
    Ok(())
}

/// The state of `automation` while it is still what the check started from.
pub(super) fn unchanged(
    db: &Connection,
    automation: &Automation,
    generation: i64,
) -> StoreResult<Option<EventState>> {
    let live = get_live(db, &automation.id)?
        .is_some_and(|live| live.armed() && live.revision == automation.revision);
    let state = read_state(db, &automation.id)?;
    Ok((live && state.generation == generation).then_some(state))
}

pub(super) fn read_state(db: &Connection, id: &AutomationId) -> StoreResult<EventState> {
    Ok(db
        .query_row(
            "SELECT generation, baselined_at, failing, missed FROM automation_event_state
             WHERE automation_id = ?1",
            params![id.as_str()],
            |r| {
                Ok(EventState {
                    generation: r.get(0)?,
                    baselined_at: r.get(1)?,
                    failing: r.get(2)?,
                    missed: r.get(3)?,
                })
            },
        )
        .optional()?
        .unwrap_or_default())
}

fn mark_seen(
    db: &Connection,
    id: &AutomationId,
    source: &str,
    items: &[&Found],
    run: Option<&RunId>,
    now_ms: i64,
) -> StoreResult<()> {
    for item in items {
        db.execute(
            "INSERT OR REPLACE INTO automation_event_seen
                (automation_id, source_hash, key_hash, seen_at, run_id)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                id.as_str(),
                source,
                item.key_hash,
                now_ms,
                run.map(RunId::as_str)
            ],
        )?;
    }
    Ok(())
}
