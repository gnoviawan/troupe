//! Run and step ledger: insert, settle exactly once, reconcile, prune.

use rusqlite::{named_params, params, Connection, OptionalExtension, Row};

use super::events::release;
use super::readable::{from_i64, from_wire, read_automation};
use super::{to_i64, AutomationStore, StoreError, StoreResult};
use crate::automation::model::{
    wire_name, AutomationId, NodeId, NodeKind, Parked, Run, RunId, RunStatus, RunTrigger,
    SettledStatus, Step, StepStatus,
};
use crate::automation::schedule::backoff_ms;
use crate::automation::scope::CREW_PREFIX;

pub const STRANDED_REASON: &str = "stranded";
pub const HOST_STOPPED_REASON: &str = "host_stopped";
pub const CANCELLED_REASON: &str = "cancelled";
const REJECTED_REASON: &str = "rejected";
const APPROVAL_TIMED_OUT_REASON: &str = "approval_timed_out";

/// `iteration` is stored as -1 outside a loop so it can sit in the primary
/// key; only this file sees the sentinel.
const NO_ITERATION: i64 = -1;

fn iteration_column(iteration: Option<u32>) -> i64 {
    iteration.map_or(NO_ITERATION, i64::from)
}

/// Every run column, plus the `waiting` step of a `running` run as
/// `parked_*`. The walk parks a run on one step at a time.
const SELECT_RUN: &str = "SELECT r.*, s.node_id AS parked_node, s.iteration AS parked_iteration,
        s.wait_until AS parked_until
    FROM automation_run r LEFT JOIN automation_step s
        ON s.run_id = r.id AND s.status = 'waiting' AND r.status = 'running'";

/// How a park ends. `WaitDue` and `ApprovalTimedOut` can only claim the
/// step once its `wait_until` passed, a person's decision only before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParkEnd {
    WaitDue,
    ApprovalTimedOut,
    Approved,
    Rejected,
}

impl ParkEnd {
    /// The deadline end of a park on a node of `kind`.
    pub fn due(kind: Option<NodeKind>) -> Self {
        match kind {
            Some(NodeKind::Approval) => Self::ApprovalTimedOut,
            _ => Self::WaitDue,
        }
    }

    fn at_deadline(self) -> bool {
        matches!(self, Self::WaitDue | Self::ApprovalTimedOut)
    }

    /// The step's final status and error, and what is merged into its
    /// output.
    fn result(self, now_ms: i64) -> (StepStatus, Option<&'static str>, serde_json::Value) {
        let decided =
            |decision: &str| serde_json::json!({ "decision": decision, "decided_at": now_ms });
        match self {
            Self::WaitDue => (
                StepStatus::Succeeded,
                None,
                serde_json::json!({ "resumed_at": now_ms }),
            ),
            Self::ApprovalTimedOut => (
                StepStatus::Failed,
                Some(APPROVAL_TIMED_OUT_REASON),
                decided("timed_out"),
            ),
            Self::Approved => (StepStatus::Succeeded, None, decided("approved")),
            Self::Rejected => (
                StepStatus::Failed,
                Some(REJECTED_REASON),
                decided("rejected"),
            ),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum SettleOutcome {
    Settled(Box<Run>),
    /// The run was already terminal; nothing changed.
    AlreadySettled,
}

/// A run with what its routine is called and whose it is, which outlive the
/// routine: a deleted routine's runs stay until they are pruned.
#[derive(Debug, Clone, PartialEq)]
pub struct ScopedRun {
    pub project_id: String,
    pub name: String,
    pub run: Run,
}

/// Which runs to list; `None` leaves that side open.
#[derive(Debug, Clone, Default)]
pub struct RunFilter<'a> {
    /// The full scope key, `crew:<memberId>`.
    pub project_id: Option<&'a str>,
    pub automation_id: Option<&'a AutomationId>,
    /// Only runs that started before this (epoch ms).
    pub before: Option<i64>,
    /// With `before`, also the runs that started in that same millisecond
    /// and come after this one in the list.
    pub before_run: Option<&'a RunId>,
}

impl AutomationStore {
    pub fn insert_run(&self, run: &Run) -> StoreResult<()> {
        insert_run_in(&*self.conn()?, run)
    }

    /// `parked` is filled from the run's `waiting` step.
    pub fn get_run(&self, id: &RunId) -> StoreResult<Option<Run>> {
        get_run(&*self.conn()?, id)
    }

    pub fn has_active_run(&self, automation_id: &AutomationId) -> StoreResult<bool> {
        Ok(self.conn()?.query_row(
            "SELECT EXISTS(SELECT 1 FROM automation_run WHERE automation_id = ?1 AND status = 'running')",
            params![automation_id.as_str()],
            |r| r.get(0),
        )?)
    }

    /// The run in flight first, then newest first, so a long park stays on
    /// the page however many overlap runs it skipped.
    pub fn list_runs(&self, automation_id: &AutomationId, limit: usize) -> StoreResult<Vec<Run>> {
        let db = self.conn()?;
        let mut stmt = db.prepare(&format!(
            "{SELECT_RUN} WHERE r.automation_id = :automation
             ORDER BY r.status = 'running' DESC, r.started_at DESC, r.rowid DESC LIMIT :limit"
        ))?;
        self.unreadable.page(
            limit,
            &mut stmt,
            named_params! { ":automation": automation_id.as_str() },
            read_run,
        )
    }

    /// Runs of the routines of members and groups, newest first.
    pub fn list_crew_runs(
        &self,
        filter: &RunFilter<'_>,
        limit: usize,
    ) -> StoreResult<Vec<ScopedRun>> {
        let db = self.conn()?;
        let mut stmt = db.prepare(&format!(
            "SELECT q.*, a.project_id AS scope_key, a.name AS automation_name
             FROM ({SELECT_RUN}) q JOIN automation a ON a.id = q.automation_id
             WHERE substr(a.project_id, 1, :prefix_length) = :prefix AND a.purpose = 'routine'
               AND (:scope IS NULL OR a.project_id = :scope)
               AND (:automation IS NULL OR a.id = :automation)
               AND (:before IS NULL OR q.started_at < :before
                    OR (q.started_at = :before AND q.id < :before_run))
             ORDER BY q.started_at DESC, q.id DESC LIMIT :limit"
        ))?;
        self.unreadable.page(
            limit,
            &mut stmt,
            named_params! {
                ":prefix_length": CREW_PREFIX.len() as i64,
                ":prefix": CREW_PREFIX,
                ":scope": filter.project_id,
                ":automation": filter.automation_id.map(AutomationId::as_str),
                ":before": filter.before,
                ":before_run": filter.before_run.map(RunId::as_str),
            },
            |row| {
                let project_id: String = row.get("scope_key")?;
                let name: String = row.get("automation_name")?;
                Ok(read_run(row)?.map(|run| ScopedRun {
                    project_id,
                    name,
                    run,
                }))
            },
        )
    }

    /// Forgets what the runs of `scope` brought. That they ran stays.
    pub fn forget_summaries(&self, scope: &str) -> StoreResult<()> {
        self.conn()?.execute(
            "UPDATE automation_run SET summary = NULL WHERE summary IS NOT NULL
             AND automation_id IN (SELECT id FROM automation WHERE project_id = ?1)",
            params![scope],
        )?;
        Ok(())
    }

    /// Records the chat a run's turn went to.
    pub fn set_conversation(&self, run_id: &RunId, chat_id: &str) -> StoreResult<()> {
        self.conn()?.execute(
            "UPDATE automation_run SET conversation_id = ?1 WHERE id = ?2",
            params![chat_id, run_id.as_str()],
        )?;
        Ok(())
    }

    /// Moves a `running` run to its terminal status and folds the outcome
    /// into the automation's counters, in one transaction. A second settle of
    /// the same run is a no-op.
    pub fn settle_run(
        &self,
        id: &RunId,
        status: SettledStatus,
        stop_reason: Option<&str>,
        summary: Option<&str>,
        now_ms: i64,
    ) -> StoreResult<SettleOutcome> {
        let db = self.conn()?;
        settle_locked(&db, id, status, stop_reason, summary, now_ms, Cadence::Follow)
    }

    /// Settles a run the host's own shutdown interrupted: `failed`, like a
    /// stranded run, and for the same reason the cadence is left alone.
    pub fn settle_host_stopped(&self, id: &RunId, now_ms: i64) -> StoreResult<SettleOutcome> {
        let db = self.conn()?;
        settle_locked(
            &db,
            id,
            SettledStatus::Failed,
            Some(HOST_STOPPED_REASON),
            None,
            now_ms,
            Cadence::Keep,
        )
    }

    /// Records a step, keyed by node and iteration. Only `running` and
    /// `waiting` rows are ever overwritten, so a replayed engine write cannot
    /// re-run or rewrite a step that finished or was skipped. Returns whether
    /// the row changed.
    pub fn upsert_step(&self, step: &Step) -> StoreResult<bool> {
        let output = step
            .output
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;
        let changed = self.conn()?.execute(
            "INSERT INTO automation_step (run_id, node_id, iteration, status, output_json, error,
                started_at, finished_at, wait_until)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(run_id, node_id, iteration) DO UPDATE SET
                status = excluded.status,
                output_json = excluded.output_json,
                error = excluded.error,
                started_at = COALESCE(automation_step.started_at, excluded.started_at),
                finished_at = excluded.finished_at,
                wait_until = excluded.wait_until
             WHERE automation_step.status IN ('running', 'waiting')",
            params![
                step.run_id.as_str(),
                step.node_id.as_str(),
                iteration_column(step.iteration),
                wire_name(&step.status),
                output,
                step.error,
                step.started_at,
                step.finished_at,
                step.wait_until,
            ],
        )?;
        Ok(changed == 1)
    }

    /// Every parked run with the step it is parked on, soonest first.
    pub fn list_parked(&self) -> StoreResult<Vec<(Run, Parked)>> {
        let db = self.conn()?;
        let mut stmt = db.prepare(&format!(
            "{SELECT_RUN} WHERE s.node_id IS NOT NULL ORDER BY s.wait_until, r.id"
        ))?;
        let runs = self.unreadable.collect(&mut stmt, [], read_run)?;
        Ok(runs
            .into_iter()
            .filter_map(|run| {
                let parked = run.parked.clone()?;
                Some((run, parked))
            })
            .collect())
    }

    /// Compare-and-swap that ends a park, the only way one ends besides a
    /// cancel: the one caller that moves the step off `waiting` resumes the
    /// run. A deadline end only wins once `wait_until` passed, a decision
    /// only before. `end`'s result is merged into the step's output.
    pub fn claim_park(
        &self,
        run_id: &RunId,
        node_id: &NodeId,
        iteration: Option<u32>,
        end: ParkEnd,
        now_ms: i64,
    ) -> StoreResult<bool> {
        let (status, error, output) = end.result(now_ms);
        let changed = self.conn()?.execute(
            "UPDATE automation_step SET status = ?1, error = ?2,
                output_json = json_patch(COALESCE(output_json, '{}'), ?3), finished_at = ?4
             WHERE run_id = ?5 AND node_id = ?6 AND iteration = ?7 AND status = 'waiting'
               AND (wait_until <= ?4) = ?8",
            params![
                wire_name(&status),
                error,
                output.to_string(),
                now_ms,
                run_id.as_str(),
                node_id.as_str(),
                iteration_column(iteration),
                end.at_deadline(),
            ],
        )?;
        Ok(changed == 1)
    }

    /// Cancels a parked run: its waiting step, and a `for_each` still
    /// `running` around it, fail `cancelled` and the run settles
    /// `cancelled`, in one transaction. `None` when the run is not parked (it
    /// finished, or it is executing).
    pub fn cancel_parked(&self, run_id: &RunId, now_ms: i64) -> StoreResult<Option<Run>> {
        let db = self.conn()?;
        let tx = db.unchecked_transaction()?;
        let changed = tx.execute(
            "UPDATE automation_step SET status = 'failed', error = ?1, finished_at = ?2
             WHERE run_id = ?3 AND status = 'waiting'",
            params![CANCELLED_REASON, now_ms, run_id.as_str()],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        tx.execute(
            "UPDATE automation_step SET status = 'failed', error = ?1, finished_at = ?2
             WHERE run_id = ?3 AND status = 'running'",
            params![CANCELLED_REASON, now_ms, run_id.as_str()],
        )?;
        let outcome = settle_in(
            &tx,
            run_id,
            SettledStatus::Cancelled,
            Some(CANCELLED_REASON),
            None,
            now_ms,
            Cadence::Follow,
        )?;
        tx.commit()?;
        Ok(match outcome {
            SettleOutcome::Settled(run) => Some(*run),
            SettleOutcome::AlreadySettled => None,
        })
    }

    /// Fails on a step this build cannot read: a resumed run without it would
    /// do that step again.
    pub fn get_steps(&self, run_id: &RunId) -> StoreResult<Vec<Step>> {
        let db = self.conn()?;
        let mut stmt =
            db.prepare("SELECT * FROM automation_step WHERE run_id = ?1 ORDER BY rowid")?;
        let rows = stmt.query_map(params![run_id.as_str()], read_step)?;
        rows.map(|r| r?).collect()
    }

    /// Boot recovery: runs left `running` by a dead process are settled
    /// `failed` (never re-fired) and their running steps fail with them. A
    /// parked run (one with a `waiting` step) is not stranded: it resumes.
    /// The host died, not the automation, so the cadence is left alone and
    /// the boot catch-up still fires. A run this build cannot read, or one of
    /// an automation it cannot read, stays as it is.
    pub fn reconcile_stranded(&self, now_ms: i64) -> StoreResult<usize> {
        let db = self.conn()?;
        let ids: Vec<RunId> = {
            let mut stmt = db.prepare(
                "SELECT id FROM automation_run r WHERE status = 'running' AND NOT EXISTS (
                    SELECT 1 FROM automation_step s WHERE s.run_id = r.id AND s.status = 'waiting')",
            )?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            rows.map(|r| r.map(RunId::from)).collect::<Result<_, _>>()?
        };
        let mut settled = 0;
        for id in &ids {
            let tx = db.unchecked_transaction()?;
            tx.execute(
                "UPDATE automation_step SET status = 'failed', error = ?1, finished_at = ?2
                 WHERE run_id = ?3 AND status = 'running'",
                params![STRANDED_REASON, now_ms, id.as_str()],
            )?;
            let outcome = automation_reads(&tx, id).and_then(|()| {
                settle_in(
                    &tx,
                    id,
                    SettledStatus::Failed,
                    Some(STRANDED_REASON),
                    None,
                    now_ms,
                    Cadence::Keep,
                )
            });
            match outcome {
                Ok(_) => {
                    tx.commit()?;
                    settled += 1;
                }
                // Dropping the transaction takes its writes back.
                Err(error) if self.unreadable.leaves_out(id.as_str(), &error) => {}
                Err(error) => return Err(error),
            }
        }
        log::info!("[Automation] reconciled {settled} stranded run(s)");
        Ok(settled)
    }

    /// Deletes finished runs (and their steps) that ended before `cutoff_ms`.
    /// A run this build cannot read stays for one that can.
    pub fn prune_runs(&self, cutoff_ms: i64) -> StoreResult<usize> {
        let db = self.conn()?;
        let mut stmt = db.prepare(&format!(
            "{SELECT_RUN} WHERE r.status != 'running' AND r.finished_at < ?1"
        ))?;
        let ended = self
            .unreadable
            .collect(&mut stmt, params![cutoff_ms], read_run)?;
        let tx = db.unchecked_transaction()?;
        for run in &ended {
            let id = run.id.as_str();
            tx.execute("DELETE FROM automation_step WHERE run_id = ?1", params![id])?;
            tx.execute("DELETE FROM automation_run WHERE id = ?1", params![id])?;
        }
        tx.commit()?;
        let removed = ended.len();
        if removed > 0 {
            log::info!("[Automation] pruned {removed} run(s)");
        }
        Ok(removed)
    }
}

/// Writes a new run row, inside the caller's transaction if it has one.
pub(super) fn insert_run_in(db: &Connection, run: &Run) -> StoreResult<()> {
    let event = run.event.as_ref().map(serde_json::to_string).transpose()?;
    db.execute(
        "INSERT INTO automation_run (id, automation_id, revision, graph_json, trigger,
            scheduled_for, status, started_at, finished_at, stop_reason, summary,
            conversation_id, worktree_id, event_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![
            run.id.as_str(),
            run.automation_id.as_str(),
            to_i64(run.revision),
            serde_json::to_string(&run.graph)?,
            wire_name(&run.trigger),
            run.scheduled_for,
            wire_name(&run.status),
            run.started_at,
            run.finished_at,
            run.stop_reason,
            run.summary,
            run.conversation_id,
            run.worktree_id,
            event,
        ],
    )?;
    Ok(())
}

/// Fails when this build cannot read the automation of run `id`.
fn automation_reads(db: &Connection, id: &RunId) -> StoreResult<()> {
    db.query_row(
        "SELECT a.* FROM automation a JOIN automation_run r ON r.automation_id = a.id
         WHERE r.id = ?1",
        params![id.as_str()],
        read_automation,
    )?
    .map(|_| ())
}

pub(super) fn get_run(db: &Connection, id: &RunId) -> StoreResult<Option<Run>> {
    db.query_row(
        &format!("{SELECT_RUN} WHERE r.id = ?1"),
        params![id.as_str()],
        read_run,
    )
    .optional()?
    .transpose()
}

struct Counters {
    consecutive_errors: u32,
    unseen_failures: u32,
    next_run_at: Option<i64>,
}

/// Whether a settle may move `consecutive_errors` and `next_run_at`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Cadence {
    /// Scheduled and catch-up runs do; manual runs never do.
    Follow,
    Keep,
}

fn settle_locked(
    db: &Connection,
    id: &RunId,
    status: SettledStatus,
    stop_reason: Option<&str>,
    summary: Option<&str>,
    now_ms: i64,
    cadence: Cadence,
) -> StoreResult<SettleOutcome> {
    let tx = db.unchecked_transaction()?;
    let outcome = settle_in(&tx, id, status, stop_reason, summary, now_ms, cadence)?;
    tx.commit()?;
    Ok(outcome)
}

/// The settle itself, inside the caller's transaction. Runs that leave the
/// cadence alone still show in `last_run` and the failure badge.
pub(super) fn settle_in(
    tx: &Connection,
    id: &RunId,
    status: SettledStatus,
    stop_reason: Option<&str>,
    summary: Option<&str>,
    now_ms: i64,
    cadence: Cadence,
) -> StoreResult<SettleOutcome> {
    let changed = tx.execute(
        "UPDATE automation_run SET status = ?1, finished_at = ?2, stop_reason = ?3, summary = ?4
         WHERE id = ?5 AND status = 'running'",
        params![
            wire_name(&RunStatus::from(status)),
            now_ms,
            stop_reason,
            summary,
            id.as_str()
        ],
    )?;
    if changed == 0 {
        return match get_run(tx, id)? {
            Some(_) => Ok(SettleOutcome::AlreadySettled),
            None => Err(StoreError::NotFound(id.to_string())),
        };
    }
    let run = get_run(tx, id)?.ok_or_else(|| StoreError::NotFound(id.to_string()))?;
    let never_started = run.conversation_id.is_none()
        && matches!(status, SettledStatus::Failed | SettledStatus::Skipped);
    if run.trigger == RunTrigger::Event && never_started {
        release(tx, &run)?;
    }
    if status != SettledStatus::Skipped {
        let mut c = tx.query_row(
            "SELECT consecutive_errors, unseen_failures, next_run_at FROM automation WHERE id = ?1",
            params![run.automation_id.as_str()],
            |r| {
                Ok(Counters {
                    consecutive_errors: r.get(0)?,
                    unseen_failures: r.get(1)?,
                    next_run_at: r.get(2)?,
                })
            },
        )?;
        let cadence = cadence == Cadence::Follow && run.trigger != RunTrigger::Manual;
        match status {
            SettledStatus::Succeeded if cadence => c.consecutive_errors = 0,
            SettledStatus::Failed => {
                c.unseen_failures += 1;
                if cadence {
                    c.consecutive_errors += 1;
                    let delay = backoff_ms(c.consecutive_errors).unwrap_or(0);
                    c.next_run_at = c.next_run_at.map(|n| n.max(now_ms + delay));
                }
            }
            _ => {}
        }
        tx.execute(
            "UPDATE automation SET consecutive_errors = ?1, unseen_failures = ?2, next_run_at = ?3,
                last_run_id = ?4, last_run_status = ?5, last_run_finished_at = ?6
             WHERE id = ?7",
            params![
                c.consecutive_errors,
                c.unseen_failures,
                c.next_run_at,
                id.as_str(),
                wire_name(&run.status),
                now_ms,
                run.automation_id.as_str(),
            ],
        )?;
    }
    log::info!(
        "[Automation] settled run {id} of {} as {}",
        run.automation_id,
        wire_name(&run.status)
    );
    Ok(SettleOutcome::Settled(Box::new(run)))
}

fn read_run(row: &Row<'_>) -> rusqlite::Result<StoreResult<Run>> {
    let id: String = row.get("id")?;
    let automation_id: String = row.get("automation_id")?;
    let revision: i64 = row.get("revision")?;
    let graph: String = row.get("graph_json")?;
    let trigger: String = row.get("trigger")?;
    let status: String = row.get("status")?;
    let scheduled_for: i64 = row.get("scheduled_for")?;
    let started_at: i64 = row.get("started_at")?;
    let finished_at: Option<i64> = row.get("finished_at")?;
    let stop_reason: Option<String> = row.get("stop_reason")?;
    let summary: Option<String> = row.get("summary")?;
    let conversation_id: Option<String> = row.get("conversation_id")?;
    let worktree_id: Option<String> = row.get("worktree_id")?;
    let event: Option<String> = row.get("event_json")?;
    let parked_node: Option<String> = row.get("parked_node")?;
    let parked_iteration: Option<i64> = row.get("parked_iteration")?;
    let parked_until: Option<i64> = row.get("parked_until")?;
    Ok((|| {
        let parked = parked_node
            .map(|node| -> StoreResult<Parked> {
                Ok(Parked {
                    node_id: NodeId::parse(node).map_err(|e| StoreError::Corrupt(e.to_string()))?,
                    iteration: parked_iteration.and_then(read_iteration),
                    until: parked_until.unwrap_or(0),
                })
            })
            .transpose()?;
        Ok(Run {
            id: id.into(),
            automation_id: automation_id.into(),
            revision: from_i64(revision),
            graph: serde_json::from_str(&graph)?,
            trigger: from_wire(trigger)?,
            scheduled_for,
            status: from_wire(status)?,
            started_at,
            finished_at,
            stop_reason,
            summary,
            conversation_id,
            worktree_id,
            parked,
            event: event.as_deref().map(serde_json::from_str).transpose()?,
        })
    })())
}

fn read_iteration(column: i64) -> Option<u32> {
    u32::try_from(column).ok()
}

fn read_step(row: &Row<'_>) -> rusqlite::Result<StoreResult<Step>> {
    let run_id: String = row.get("run_id")?;
    let node_id: String = row.get("node_id")?;
    let iteration: i64 = row.get("iteration")?;
    let wait_until: Option<i64> = row.get("wait_until")?;
    let status: String = row.get("status")?;
    let output: Option<String> = row.get("output_json")?;
    let error: Option<String> = row.get("error")?;
    let started_at: Option<i64> = row.get("started_at")?;
    let finished_at: Option<i64> = row.get("finished_at")?;
    Ok((|| {
        Ok(Step {
            run_id: run_id.into(),
            node_id: NodeId::parse(node_id).map_err(|e| StoreError::Corrupt(e.to_string()))?,
            iteration: read_iteration(iteration),
            status: from_wire(status)?,
            output: output.as_deref().map(serde_json::from_str).transpose()?,
            error,
            started_at,
            finished_at,
            wait_until,
        })
    })())
}
