//! Durable automations, runs and steps in a dedicated `automations.sqlite`.
//!
//! `next_run_at` is owned here: every write that can change whether an
//! automation is armed recomputes it, so it is `Some` exactly when the
//! automation is armed and has a schedule with a future slot.

mod events;
mod acts;
mod initiative;
mod origin;
mod pages;
mod readable;
mod runs;
mod secret_names;
mod suggestions;

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use rusqlite::{params, Connection, OptionalExtension};

use super::graph;
use super::model::{wire_name, Automation, AutomationId, Issue, Layout, Purpose, Schedule};
use super::schedule::{compute_next_run, ScheduleError};
use super::scope::CREW_PREFIX;
use readable::{from_i64, read_automation};

pub use events::PollOutcome;
pub(in crate::automation) use pages::PageOutcome;
pub use initiative::{EndedLook, IdeaRefusal, LookFacts, StoredInitiative};
pub use runs::{ParkEnd, RunFilter, ScopedRun, SettleOutcome, HOST_STOPPED_REASON};

pub const DB_FILE_NAME: &str = "automations.sqlite";

/// Each entry upgrades `user_version` N to N+1. Append only.
pub(crate) const MIGRATIONS: &[&str] = &[r#"
CREATE TABLE automation (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL,
    name TEXT NOT NULL,
    revision INTEGER NOT NULL,
    approved_revision INTEGER,
    enabled INTEGER NOT NULL,
    trigger_json TEXT NOT NULL,
    graph_json TEXT NOT NULL,
    isolation TEXT NOT NULL,
    next_run_at INTEGER,
    consecutive_errors INTEGER NOT NULL DEFAULT 0,
    schedule_error_count INTEGER NOT NULL DEFAULT 0,
    unseen_failures INTEGER NOT NULL DEFAULT 0,
    last_run_id TEXT,
    last_run_status TEXT,
    last_run_finished_at INTEGER,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);
CREATE INDEX idx_automation_project ON automation(project_id);
CREATE INDEX idx_automation_due ON automation(next_run_at) WHERE next_run_at IS NOT NULL;
CREATE TABLE automation_run (
    id TEXT PRIMARY KEY,
    automation_id TEXT NOT NULL REFERENCES automation(id),
    revision INTEGER NOT NULL,
    graph_json TEXT NOT NULL,
    trigger TEXT NOT NULL,
    scheduled_for INTEGER NOT NULL,
    status TEXT NOT NULL,
    started_at INTEGER NOT NULL,
    finished_at INTEGER,
    stop_reason TEXT,
    summary TEXT,
    conversation_id TEXT,
    worktree_id TEXT
);
CREATE INDEX idx_run_automation ON automation_run(automation_id, started_at);
CREATE INDEX idx_run_status ON automation_run(status);
CREATE TABLE automation_step (
    run_id TEXT NOT NULL REFERENCES automation_run(id),
    node_id TEXT NOT NULL,
    status TEXT NOT NULL,
    output_json TEXT,
    error TEXT,
    started_at INTEGER,
    finished_at INTEGER,
    PRIMARY KEY (run_id, node_id)
);
"#, r#"
CREATE TABLE automation_secret_name (
    project_id TEXT NOT NULL,
    name TEXT NOT NULL,
    PRIMARY KEY (project_id, name)
);
"#, r#"
CREATE TABLE automation_suggestion_dismissed (
    project_id TEXT NOT NULL,
    fingerprint TEXT NOT NULL,
    dismissed_at INTEGER NOT NULL,
    PRIMARY KEY (project_id, fingerprint)
);
CREATE TABLE automation_suggestion_accepted (
    project_id TEXT NOT NULL,
    fingerprint TEXT NOT NULL,
    accepted_at INTEGER NOT NULL,
    PRIMARY KEY (project_id, fingerprint)
);
"#, r#"
CREATE TABLE automation_step_v4 (
    run_id TEXT NOT NULL REFERENCES automation_run(id),
    node_id TEXT NOT NULL,
    iteration INTEGER NOT NULL DEFAULT -1,
    status TEXT NOT NULL,
    output_json TEXT,
    error TEXT,
    started_at INTEGER,
    finished_at INTEGER,
    wait_until INTEGER,
    PRIMARY KEY (run_id, node_id, iteration)
);
INSERT INTO automation_step_v4 (run_id, node_id, iteration, status, output_json, error, started_at, finished_at)
    SELECT run_id, node_id, -1, status, output_json, error, started_at, finished_at
    FROM automation_step ORDER BY rowid;
DROP TABLE automation_step;
ALTER TABLE automation_step_v4 RENAME TO automation_step;
CREATE INDEX idx_step_waiting ON automation_step(wait_until) WHERE status = 'waiting';
"#, r#"
ALTER TABLE automation ADD COLUMN layout_json TEXT NOT NULL DEFAULT '{}';
"#, r#"
ALTER TABLE automation ADD COLUMN missed TEXT NOT NULL DEFAULT 'run_once';
"#, r#"
ALTER TABLE automation_run ADD COLUMN event_json TEXT;
CREATE TABLE automation_event_state (
    automation_id TEXT PRIMARY KEY,
    generation INTEGER NOT NULL,
    baselined_at INTEGER,
    last_ok_at INTEGER,
    failing INTEGER NOT NULL DEFAULT 0,
    missed INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE automation_event_seen (
    automation_id TEXT NOT NULL,
    source_hash TEXT NOT NULL,
    key_hash TEXT NOT NULL,
    seen_at INTEGER NOT NULL,
    run_id TEXT,
    PRIMARY KEY (automation_id, source_hash, key_hash)
);
"#, r#"
ALTER TABLE automation ADD COLUMN purpose TEXT NOT NULL DEFAULT 'routine';
ALTER TABLE automation_run ADD COLUMN thought_at INTEGER;
CREATE TABLE crew_initiative (
    member_id TEXT NOT NULL,
    hire INTEGER NOT NULL,
    revision INTEGER NOT NULL,
    settings_json TEXT NOT NULL,
    failures INTEGER NOT NULL DEFAULT 0,
    failed_on INTEGER,
    PRIMARY KEY (member_id, hire)
);
CREATE TABLE crew_idea (
    id TEXT PRIMARY KEY,
    member_id TEXT NOT NULL,
    hire INTEGER NOT NULL,
    look_id TEXT NOT NULL,
    run_id TEXT NOT NULL,
    topic TEXT NOT NULL,
    title_hash TEXT NOT NULL,
    state TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    answered_at INTEGER,
    idea_json TEXT NOT NULL
);
CREATE INDEX idx_idea_member ON crew_idea(member_id, hire, created_at);
CREATE INDEX idx_idea_run ON crew_idea(run_id);
CREATE TABLE crew_topic_muted (
    member_id TEXT NOT NULL,
    hire INTEGER NOT NULL,
    topic TEXT NOT NULL,
    PRIMARY KEY (member_id, hire, topic)
);
"#, r#"
ALTER TABLE crew_idea ADD COLUMN acted_at INTEGER;
ALTER TABLE crew_initiative ADD COLUMN act_refusals INTEGER NOT NULL DEFAULT 0;
ALTER TABLE crew_initiative ADD COLUMN dropped_back_at INTEGER;
"#, r#"
ALTER TABLE automation ADD COLUMN suggested_in_json TEXT;
"#, pages::TABLE];

#[derive(Debug)]
pub enum StoreError {
    Sqlite(rusqlite::Error),
    Json(serde_json::Error),
    Poisoned,
    NotFound(String),
    /// The caller's revision is stale; `current` is what the store holds.
    RevisionConflict {
        current: u64,
    },
    HasIssues(Vec<Issue>),
    Corrupt(String),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::Sqlite(e) => write!(f, "automation store: {e}"),
            StoreError::Json(e) => write!(f, "automation store json: {e}"),
            StoreError::Poisoned => f.write_str("automation store lock poisoned"),
            StoreError::NotFound(id) => write!(f, "{id} not found"),
            StoreError::RevisionConflict { current } => {
                write!(
                    f,
                    "revision conflict: the automation is at revision {current}"
                )
            }
            StoreError::HasIssues(issues) => {
                write!(f, "cannot approve with {} open issue(s)", issues.len())
            }
            StoreError::Corrupt(reason) => write!(f, "automation store row is corrupt: {reason}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        StoreError::Sqlite(e)
    }
}

impl From<serde_json::Error> for StoreError {
    fn from(e: serde_json::Error) -> Self {
        StoreError::Json(e)
    }
}

pub type StoreResult<T> = Result<T, StoreError>;

#[derive(Debug, Clone, PartialEq)]
pub enum ClaimOutcome {
    /// This caller owns the slot; `automation` is the row as claimed.
    Claimed {
        automation: Box<Automation>,
        scheduled_for: i64,
    },
    /// Another claimant moved `next_run_at` first, or the row changed.
    Lost,
    /// The schedule could not be evaluated; the slot was not fired.
    ScheduleBroken { disabled: bool },
}

const SCHEDULE_ERROR_LIMIT: u32 = 3;
const SCHEDULE_ERROR_RETRY_MS: i64 = 60_000;

pub struct AutomationStore {
    db: Mutex<Connection>,
    /// Rows this build could not read, so each is logged once per start.
    unreadable: readable::Unreadable,
}

impl AutomationStore {
    pub fn open(path: &Path) -> StoreResult<Self> {
        let db = Connection::open(path)?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        migrate(&db)?;
        log::info!("[Automation] store opened");
        Ok(Self {
            db: Mutex::new(db),
            unreadable: readable::Unreadable::default(),
        })
    }

    pub fn open_in_memory() -> StoreResult<Self> {
        let db = Connection::open_in_memory()?;
        migrate(&db)?;
        Ok(Self {
            db: Mutex::new(db),
            unreadable: readable::Unreadable::default(),
        })
    }

    fn conn(&self) -> StoreResult<MutexGuard<'_, Connection>> {
        self.db.lock().map_err(|_| StoreError::Poisoned)
    }

    /// Whether `error` is about what the row `id` holds and not about the
    /// database. Such a row is left as it is, and logged once per start.
    pub(crate) fn leaves_out(&self, id: &str, error: &StoreError) -> bool {
        self.unreadable.leaves_out(id, error)
    }

    /// Makes every write of `node_id`'s step as `status` fail, the way a full
    /// disk would.
    #[cfg(test)]
    pub(crate) fn fail_step_writes(&self, node_id: &str, status: &str) {
        let when = format!("NEW.node_id = '{node_id}' AND NEW.status = '{status}'");
        self.conn()
            .unwrap()
            .execute_batch(&format!(
                "CREATE TRIGGER fail_insert_{node_id} BEFORE INSERT ON automation_step
                 WHEN {when} BEGIN SELECT RAISE(ABORT, 'disk full'); END;
                 CREATE TRIGGER fail_update_{node_id} BEFORE UPDATE ON automation_step
                 WHEN {when} BEGIN SELECT RAISE(ABORT, 'disk full'); END;"
            ))
            .unwrap();
    }

    /// Runs `sql` on the database, to store what another build would.
    #[cfg(test)]
    pub(crate) fn raw_sql(&self, sql: &str) {
        self.conn().unwrap().execute_batch(sql).unwrap();
    }

    /// Makes deleting `id` fail, the way a full disk would.
    #[cfg(test)]
    pub(crate) fn fail_delete(&self, id: &AutomationId) {
        self.conn()
            .unwrap()
            .execute_batch(&format!(
                "CREATE TRIGGER fail_delete BEFORE UPDATE OF deleted_at ON automation
                 WHEN NEW.id = '{id}' BEGIN SELECT RAISE(ABORT, 'disk full'); END;"
            ))
            .unwrap();
    }

    /// Makes marking the items of a run seen fail, until called with `false`.
    #[cfg(test)]
    pub(crate) fn fail_event_items(&self, fail: bool) {
        let sql = if fail {
            "CREATE TRIGGER fail_event_items BEFORE INSERT ON automation_event_seen
             WHEN NEW.run_id IS NOT NULL BEGIN SELECT RAISE(ABORT, 'disk full'); END;"
        } else {
            "DROP TRIGGER fail_event_items;"
        };
        self.conn().unwrap().execute_batch(sql).unwrap();
    }

    /// How many items `id` remembers, of every source it had.
    #[cfg(test)]
    pub(crate) fn event_items_seen(&self, id: &AutomationId) -> i64 {
        self.conn()
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM automation_event_seen WHERE automation_id = ?1",
                params![id.as_str()],
                |r| r.get(0),
            )
            .unwrap()
    }

    pub fn create(&self, automation: &Automation, now_ms: i64) -> StoreResult<Automation> {
        let db = self.conn()?;
        let tx = db.unchecked_transaction()?;
        let row = create_in(&tx, automation, now_ms)?;
        tx.commit()?;
        Ok(row)
    }

    /// The live (not deleted) automation with this id.
    pub fn get(&self, id: &AutomationId) -> StoreResult<Option<Automation>> {
        get_live(&*self.conn()?, id)
    }

    /// The key of the member or group `id` belongs to, deleted automations
    /// included; `None` for a project's and for one of another purpose.
    pub fn crew_scope_of(
        &self,
        id: &AutomationId,
        purpose: Purpose,
    ) -> StoreResult<Option<String>> {
        Ok(self
            .conn()?
            .query_row(
                "SELECT project_id FROM automation
                 WHERE id = ?1 AND purpose = ?2 AND substr(project_id, 1, ?4) = ?3",
                params![
                    id.as_str(),
                    wire_name(&purpose),
                    CREW_PREFIX,
                    CREW_PREFIX.len() as i64
                ],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// The project of `id`, deleted automations included.
    pub fn project_of(&self, id: &AutomationId) -> StoreResult<Option<String>> {
        Ok(self
            .conn()?
            .query_row(
                "SELECT project_id FROM automation WHERE id = ?1",
                params![id.as_str()],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn list(&self, project_id: Option<&str>) -> StoreResult<Vec<Automation>> {
        let db = self.conn()?;
        let mut stmt = db.prepare(
            "SELECT * FROM automation WHERE deleted_at IS NULL AND (?1 IS NULL OR project_id = ?1)
             ORDER BY created_at, id",
        )?;
        self.unreadable
            .collect(&mut stmt, params![project_id], read_automation)
    }

    /// How many live automations `project_id` has, of `purpose` or of any,
    /// with those this build cannot read.
    pub fn count(&self, project_id: &str, purpose: Option<Purpose>) -> StoreResult<usize> {
        let count: i64 = self.conn()?.query_row(
            "SELECT COUNT(*) FROM automation WHERE deleted_at IS NULL AND project_id = ?1
               AND (?2 IS NULL OR purpose = ?2)",
            params![project_id, purpose.map(|purpose| wire_name(&purpose))],
            |r| r.get(0),
        )?;
        Ok(usize::try_from(count).unwrap_or(0))
    }

    /// Every live routine and look of every member and every group.
    pub fn list_crew_scopes(&self) -> StoreResult<Vec<Automation>> {
        let db = self.conn()?;
        let mut stmt = db.prepare(
            "SELECT * FROM automation
             WHERE deleted_at IS NULL AND substr(project_id, 1, ?2) = ?1
             ORDER BY created_at, id",
        )?;
        self.unreadable.collect(
            &mut stmt,
            params![CREW_PREFIX, CREW_PREFIX.len() as i64],
            read_automation,
        )
    }

    /// Persists the authored fields of `automation` if the stored revision is
    /// still `base_revision`. Counters and run bookkeeping are left alone so a
    /// concurrent settle is never overwritten. The layout is not authored
    /// here: the stored one is kept, pruned to the new graph's nodes, so a
    /// removed node's position goes with it and a concurrent `set_layout`
    /// is never overwritten.
    pub fn save(
        &self,
        automation: &Automation,
        base_revision: u64,
        now_ms: i64,
    ) -> StoreResult<Automation> {
        let db = self.conn()?;
        let current = get_live(&db, &automation.id)?
            .ok_or_else(|| StoreError::NotFound(automation.id.to_string()))?;
        let mut next = current.clone();
        next.name = automation.name.clone();
        next.revision = automation.revision;
        next.trigger = automation.trigger.clone();
        next.graph = automation.graph.clone();
        next.layout.retain_nodes(&next.graph);
        next.isolation = automation.isolation;
        next.updated_at = now_ms;
        next.next_run_at = armed_next_run(&next, now_ms);
        let changed = db.execute(
            "UPDATE automation SET name = ?1, revision = ?2, trigger_json = ?3, graph_json = ?4,
                isolation = ?5, next_run_at = ?6, updated_at = ?7, layout_json = ?10
             WHERE id = ?8 AND revision = ?9 AND deleted_at IS NULL",
            params![
                next.name,
                to_i64(next.revision),
                serde_json::to_string(&next.trigger)?,
                serde_json::to_string(&next.graph)?,
                wire_name(&next.isolation),
                next.next_run_at,
                now_ms,
                next.id.as_str(),
                to_i64(base_revision),
                serde_json::to_string(&next.layout)?,
            ],
        )?;
        if changed == 0 {
            return Err(StoreError::RevisionConflict {
                current: current.revision,
            });
        }
        Ok(next)
    }

    /// [`AutomationStore::save`] and the approval of what it saved, in one
    /// write: a person saving a routine is its approval, so no reader ever
    /// sees the new revision waiting for one.
    ///
    /// `enabled` turns it on or off; `None` keeps what is stored when this
    /// writes, as turning one off does not change its revision. One that no
    /// person approved yet was never on, so `None` leaves it off. Refused
    /// with `schedule_in_past` when it would be on with no slot ahead.
    pub fn save_approved(
        &self,
        automation: &Automation,
        base_revision: u64,
        enabled: Option<bool>,
        now_ms: i64,
    ) -> StoreResult<Automation> {
        let db = self.conn()?;
        let tx = db.unchecked_transaction()?;
        let next = save_approved_in(&tx, automation, base_revision, enabled, now_ms)?;
        tx.commit()?;
        Ok(next)
    }

    /// Replaces the stored layout with `layout` pruned to the stored graph's
    /// nodes. Writes only `layout_json`: the revision, approval, schedule
    /// slot and `updated_at` stay as they are, so it can never overwrite an
    /// authored field a concurrent `save` is writing.
    pub fn set_layout(&self, id: &AutomationId, mut layout: Layout) -> StoreResult<Automation> {
        let db = self.conn()?;
        let mut current = get_live(&db, id)?.ok_or_else(|| StoreError::NotFound(id.to_string()))?;
        layout.retain_nodes(&current.graph);
        db.execute(
            "UPDATE automation SET layout_json = ?1 WHERE id = ?2 AND deleted_at IS NULL",
            params![serde_json::to_string(&layout)?, id.as_str()],
        )?;
        current.layout = layout;
        Ok(current)
    }

    pub fn soft_delete(&self, id: &AutomationId, now_ms: i64) -> StoreResult<bool> {
        let changed = self.conn()?.execute(
            "UPDATE automation SET deleted_at = ?1, enabled = 0, next_run_at = NULL, updated_at = ?1
             WHERE id = ?2 AND deleted_at IS NULL",
            params![now_ms, id.as_str()],
        )?;
        Ok(changed == 1)
    }

    /// [`AutomationStore::soft_delete`], but only while the row is still at
    /// `revision`: the check and the delete are one statement.
    pub fn soft_delete_at(
        &self,
        id: &AutomationId,
        revision: u64,
        now_ms: i64,
    ) -> StoreResult<bool> {
        let db = self.conn()?;
        let changed = db.execute(
            "UPDATE automation SET deleted_at = ?1, enabled = 0, next_run_at = NULL, updated_at = ?1
             WHERE id = ?2 AND revision = ?3 AND deleted_at IS NULL",
            params![now_ms, id.as_str(), to_i64(revision)],
        )?;
        if changed == 1 {
            return Ok(true);
        }
        let current: Option<i64> = db
            .query_row(
                "SELECT revision FROM automation WHERE id = ?1 AND deleted_at IS NULL",
                params![id.as_str()],
                |r| r.get(0),
            )
            .optional()?;
        match current {
            Some(current) => Err(StoreError::RevisionConflict {
                current: from_i64(current),
            }),
            None => Ok(false),
        }
    }

    /// Enabling clears the schedule error count, so an automation the engine
    /// auto-disabled gets a fresh budget.
    pub fn set_enabled(
        &self,
        id: &AutomationId,
        enabled: bool,
        now_ms: i64,
    ) -> StoreResult<Automation> {
        let db = self.conn()?;
        let current = get_live(&db, id)?.ok_or_else(|| StoreError::NotFound(id.to_string()))?;
        let mut a = current.clone();
        a.enabled = enabled;
        if enabled {
            a.schedule_error_count = 0;
        }
        a.updated_at = now_ms;
        let tx = db.unchecked_transaction()?;
        a.next_run_at = events::next_slot(&tx, Some(&current), &a, now_ms)?;
        tx.execute(
            "UPDATE automation SET enabled = ?1, schedule_error_count = ?2, next_run_at = ?3,
                updated_at = ?4 WHERE id = ?5",
            params![
                enabled,
                a.schedule_error_count,
                a.next_run_at,
                now_ms,
                id.as_str()
            ],
        )?;
        tx.commit()?;
        Ok(a)
    }

    /// User approval of exactly `revision`. Refused on a stale revision or
    /// while the pure validator reports issues; the agent-registry check is
    /// the caller's.
    pub fn approve(
        &self,
        id: &AutomationId,
        revision: u64,
        now_ms: i64,
    ) -> StoreResult<Automation> {
        let db = self.conn()?;
        let mut a = get_live(&db, id)?.ok_or_else(|| StoreError::NotFound(id.to_string()))?;
        if a.revision != revision {
            return Err(StoreError::RevisionConflict {
                current: a.revision,
            });
        }
        let issues = graph::validate(&a);
        if !issues.is_empty() {
            return Err(StoreError::HasIssues(issues));
        }
        a.approved_revision = Some(revision);
        a.updated_at = now_ms;
        a.next_run_at = armed_next_run(&a, now_ms);
        db.execute(
            "UPDATE automation SET approved_revision = ?1, next_run_at = ?2, updated_at = ?3
             WHERE id = ?4 AND revision = ?1",
            params![to_i64(revision), a.next_run_at, now_ms, id.as_str()],
        )?;
        log::info!("[Automation] approved {id} at revision {revision}");
        Ok(a)
    }

    /// A due row this build cannot read is left out, so it never stops the
    /// others and stays as it is for a build that can.
    pub fn list_due(&self, now_ms: i64) -> StoreResult<Vec<Automation>> {
        let db = self.conn()?;
        let mut stmt = db.prepare(
            "SELECT * FROM automation
             WHERE next_run_at IS NOT NULL AND next_run_at <= ?1 AND enabled = 1
               AND deleted_at IS NULL AND approved_revision = revision
             ORDER BY next_run_at, id",
        )?;
        self.unreadable
            .collect(&mut stmt, params![now_ms], read_automation)
    }

    /// Compare-and-swap on `next_run_at`: only the caller whose `expected`
    /// value is still stored wins the slot. The new value is the first slot
    /// after `now`, which is what collapses a backlog into one fire. An `at`
    /// schedule has a single slot, so claiming it also disables it.
    pub fn claim_due(
        &self,
        id: &AutomationId,
        expected_next_run_at: i64,
        now_ms: i64,
    ) -> StoreResult<ClaimOutcome> {
        let db = self.conn()?;
        let Some(a) = get_live(&db, id)? else {
            return Ok(ClaimOutcome::Lost);
        };
        let Some(schedule) = a.cadence().filter(|_| a.armed()) else {
            return Ok(ClaimOutcome::Lost);
        };
        match compute_next_run(&schedule, now_ms) {
            Ok(next) => {
                let one_shot = matches!(schedule, Schedule::At { .. });
                let changed = db.execute(
                    "UPDATE automation SET next_run_at = ?1, schedule_error_count = 0,
                        enabled = CASE WHEN ?2 THEN 0 ELSE enabled END
                     WHERE id = ?3 AND next_run_at = ?4",
                    params![next, one_shot, id.as_str(), expected_next_run_at],
                )?;
                if changed == 0 {
                    log::info!("[Automation] claim lost {id}");
                    return Ok(ClaimOutcome::Lost);
                }
                log::info!("[Automation] claimed {id} slot {expected_next_run_at}");
                let mut claimed = a.clone();
                claimed.next_run_at = next;
                claimed.schedule_error_count = 0;
                claimed.enabled = claimed.enabled && !one_shot;
                Ok(ClaimOutcome::Claimed {
                    automation: Box::new(claimed),
                    scheduled_for: expected_next_run_at,
                })
            }
            Err(e) => schedule_broken(&db, &a, expected_next_run_at, now_ms, &e),
        }
    }

    pub fn mark_seen(&self, id: &AutomationId) -> StoreResult<()> {
        self.conn()?.execute(
            "UPDATE automation SET unseen_failures = 0 WHERE id = ?1",
            params![id.as_str()],
        )?;
        Ok(())
    }
}

/// Stores a new automation, inside the caller's transaction.
fn create_in(tx: &Connection, automation: &Automation, now_ms: i64) -> StoreResult<Automation> {
    let mut row = automation.clone();
    row.next_run_at = events::next_slot(tx, None, &row, now_ms)?;
    tx.execute(
        "INSERT INTO automation (id, project_id, name, revision, approved_revision, enabled,
            trigger_json, graph_json, isolation, next_run_at, consecutive_errors,
            schedule_error_count, unseen_failures, last_run_id, last_run_status,
            last_run_finished_at, created_at, updated_at, deleted_at, layout_json, missed, purpose)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22)",
        params![
            row.id.as_str(),
            row.project_id,
            row.name,
            to_i64(row.revision),
            row.approved_revision.map(to_i64),
            row.enabled,
            serde_json::to_string(&row.trigger)?,
            serde_json::to_string(&row.graph)?,
            wire_name(&row.isolation),
            row.next_run_at,
            row.consecutive_errors,
            row.schedule_error_count,
            row.unseen_failures,
            row.last_run.as_ref().map(|l| l.run_id.to_string()),
            row.last_run.as_ref().map(|l| wire_name(&l.status)),
            row.last_run.as_ref().map(|l| l.finished_at),
            row.created_at,
            row.updated_at,
            row.deleted_at,
            serde_json::to_string(&row.layout)?,
            wire_name(&row.missed),
            wire_name(&row.purpose),
        ],
    )?;
    Ok(row)
}

/// [`AutomationStore::save_approved`] inside the caller's transaction, which
/// it must roll back on an error.
fn save_approved_in(
    tx: &Connection,
    automation: &Automation,
    base_revision: u64,
    enabled: Option<bool>,
    now_ms: i64,
) -> StoreResult<Automation> {
    let current = get_live(tx, &automation.id)?
        .ok_or_else(|| StoreError::NotFound(automation.id.to_string()))?;
    if current.revision != base_revision {
        return Err(StoreError::RevisionConflict {
            current: current.revision,
        });
    }
    let mut next = current.clone();
    next.name = automation.name.clone();
    next.revision = automation.revision;
    next.approved_revision = Some(automation.revision);
    next.enabled = enabled.unwrap_or_else(|| current.armed());
    next.trigger = automation.trigger.clone();
    next.graph = automation.graph.clone();
    next.layout.retain_nodes(&next.graph);
    next.missed = automation.missed;
    next.schedule_error_count = 0;
    next.updated_at = now_ms;
    next.next_run_at = events::next_slot(tx, Some(&current), &next, now_ms)?;
    if next.enabled && next.next_run_at.is_none() {
        return Err(StoreError::HasIssues(vec![Issue::schedule_in_past()]));
    }
    let changed = tx.execute(
        "UPDATE automation SET name = ?1, revision = ?2, approved_revision = ?2, enabled = ?3,
            trigger_json = ?4, graph_json = ?5, layout_json = ?6, missed = ?7,
            schedule_error_count = 0, next_run_at = ?8, updated_at = ?9
         WHERE id = ?10 AND revision = ?11 AND deleted_at IS NULL",
        params![
            next.name,
            to_i64(next.revision),
            next.enabled,
            serde_json::to_string(&next.trigger)?,
            serde_json::to_string(&next.graph)?,
            serde_json::to_string(&next.layout)?,
            wire_name(&next.missed),
            next.next_run_at,
            now_ms,
            next.id.as_str(),
            to_i64(base_revision),
        ],
    )?;
    if changed == 0 {
        return Err(StoreError::RevisionConflict {
            current: current.revision,
        });
    }
    Ok(next)
}

fn schedule_broken(
    db: &Connection,
    a: &Automation,
    expected_next_run_at: i64,
    now_ms: i64,
    error: &ScheduleError,
) -> StoreResult<ClaimOutcome> {
    let count = a.schedule_error_count + 1;
    let disabled = count >= SCHEDULE_ERROR_LIMIT;
    let retry_at = (!disabled).then_some(now_ms + SCHEDULE_ERROR_RETRY_MS);
    let changed = db.execute(
        "UPDATE automation SET schedule_error_count = ?1, next_run_at = ?2,
            enabled = CASE WHEN ?3 THEN 0 ELSE enabled END
         WHERE id = ?4 AND next_run_at = ?5",
        params![
            count,
            retry_at,
            disabled,
            a.id.as_str(),
            expected_next_run_at
        ],
    )?;
    if changed == 0 {
        return Ok(ClaimOutcome::Lost);
    }
    log::warn!(
        "[Automation] schedule error {count}/{SCHEDULE_ERROR_LIMIT} for {}: {error}{}",
        a.id,
        if disabled { "; disabled" } else { "" }
    );
    Ok(ClaimOutcome::ScheduleBroken { disabled })
}

/// The `next_run_at` an automation should hold: the first slot after `now`
/// when armed with a schedule, otherwise none. A schedule that cannot be
/// evaluated also yields none; validation keeps those from being approved.
/// When `a` runs next on its schedule; `None` unless it is armed.
pub(crate) fn armed_next_run(a: &Automation, now_ms: i64) -> Option<i64> {
    let schedule = a.cadence().filter(|_| a.armed())?;
    compute_next_run(&schedule, now_ms).ok().flatten()
}

fn migrate(db: &Connection) -> StoreResult<()> {
    let version: usize = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(version) {
        let target = i + 1;
        let tx = db.unchecked_transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", target)?;
        tx.commit()?;
        log::info!("[Automation] store migrated to schema {target}");
    }
    Ok(())
}

fn get_live(db: &Connection, id: &AutomationId) -> StoreResult<Option<Automation>> {
    db.query_row(
        "SELECT * FROM automation WHERE id = ?1 AND deleted_at IS NULL",
        params![id.as_str()],
        read_automation,
    )
    .optional()?
    .transpose()
}

fn to_i64(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}
