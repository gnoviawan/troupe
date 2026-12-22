//! Crew members' routines, over the automation service. A routine is an
//! automation in a member's scope with one fixed graph: the trigger, then one
//! `chat` node. Nothing here keeps state of its own.

use serde::Serialize;

use super::model::{
    Automation, AutomationId, Edge, EdgeSource, Graph, LastRun, Node, NodeId, NodeSpec, Port, Run,
    RunId, RunStatus, RunTrigger, Schedule, Template, Trigger,
};
use super::policy::trigger_summary;
use super::schedule;
use super::scope::{Missed, Scope, CHAT_DEFAULT_TIMEOUT_MS};
use super::service::{AutomationService, ServiceError, ServiceResult};
use super::store::{RunFilter, ScopedRun};
use crate::crew::model::MemberId;

pub const MAX_ROUTINES_PER_MEMBER: usize = 32;
pub const MAX_ROUTINE_NAME_CHARS: usize = 80;
pub const MAX_ROUTINE_MESSAGE_BYTES: usize = 8 * 1024;
pub const MAX_RUNS_PAGE: usize = 100;
const UPCOMING_WINDOW_MS: i64 = 7 * 24 * 60 * 60 * 1000;
const MAX_UPCOMING: usize = 20;
const CHAT_NODE: &str = "chat";

/// What a person or a member writes when making or changing a routine.
#[derive(Debug, Clone)]
pub struct RoutineDraft {
    pub name: String,
    pub message: String,
    pub when: Schedule,
    pub missed: Missed,
}

/// Which routine a save changes, and the revision the editor read.
#[derive(Debug, Clone)]
pub struct RoutineRef {
    pub id: AutomationId,
    pub base_revision: u64,
}

/// A routine as Crew clients read it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CrewRoutine {
    pub id: AutomationId,
    pub member_id: String,
    pub name: String,
    /// What the member gets each time.
    pub message: String,
    pub when: Schedule,
    pub when_label: String,
    pub missed: Missed,
    pub enabled: bool,
    pub armed: bool,
    /// Waiting for a person to approve this revision.
    pub proposed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proposed_by: Option<String>,
    pub revision: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approved_revision: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_run_at: Option<i64>,
    /// The slots of the next 7 days, at most 20; empty while disabled. A
    /// proposed routine shows the slots it would get.
    pub upcoming: Vec<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_run: Option<RoutineLastRun>,
    pub consecutive_errors: u32,
    pub unseen_failures: u32,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutineLastRun {
    pub run_id: RunId,
    pub status: RunStatus,
    pub finished_at: i64,
}

impl From<LastRun> for RoutineLastRun {
    fn from(run: LastRun) -> Self {
        Self {
            run_id: run.run_id,
            status: run.status,
            finished_at: run.finished_at,
        }
    }
}

impl CrewRoutine {
    /// `None` for an automation that is no routine: a project's, or one
    /// without the fixed graph. `member_name` signs a proposal.
    pub fn of(automation: &Automation, member_name: Option<&str>, now_ms: i64) -> Option<Self> {
        let member = Scope::member(&automation.project_id)?;
        let when = automation.schedule()?.clone();
        let message = automation.graph.nodes.iter().find_map(|n| match &n.spec {
            NodeSpec::Chat { message, .. } => Some(message.as_str().to_string()),
            _ => None,
        })?;
        let proposed = automation.approved_revision != Some(automation.revision);
        let upcoming = if automation.enabled {
            upcoming(&when, now_ms)
        } else {
            Vec::new()
        };
        Some(Self {
            id: automation.id.clone(),
            member_id: member.to_string(),
            name: automation.name.clone(),
            message,
            when_label: trigger_summary(&automation.trigger),
            when,
            missed: automation.missed,
            enabled: automation.enabled,
            armed: automation.armed(),
            proposed,
            // Only the member itself proposes: a person's save approves.
            proposed_by: member_name.filter(|_| proposed).map(str::to_string),
            revision: automation.revision,
            approved_revision: automation.approved_revision,
            next_run_at: automation.next_run_at,
            upcoming,
            last_run: automation.last_run.clone().map(RoutineLastRun::from),
            consecutive_errors: automation.consecutive_errors,
            unseen_failures: automation.unseen_failures,
            created_at: automation.created_at,
            updated_at: automation.updated_at,
        })
    }
}

/// The slots of `when` within the next 7 days.
pub fn upcoming(when: &Schedule, now_ms: i64) -> Vec<i64> {
    let mut slots = schedule::next_runs(when, now_ms, MAX_UPCOMING).unwrap_or_default();
    slots.retain(|slot| *slot <= now_ms + UPCOMING_WINDOW_MS);
    slots
}

/// One run of a routine, as Crew clients read it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutineRun {
    pub run_id: RunId,
    pub routine_id: AutomationId,
    pub member_id: String,
    pub routine_name: String,
    pub trigger: RunTrigger,
    pub scheduled_for: i64,
    pub started_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<i64>,
    pub status: RunStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat_id: Option<String>,
}

impl RoutineRun {
    fn of(project_id: &str, name: String, run: Run) -> Option<Self> {
        Some(Self {
            member_id: Scope::member(project_id)?.to_string(),
            routine_name: name,
            run_id: run.id,
            routine_id: run.automation_id,
            trigger: run.trigger,
            scheduled_for: run.scheduled_for,
            started_at: run.started_at,
            finished_at: run.finished_at,
            status: run.status,
            stop_reason: run.stop_reason,
            summary: run.summary,
            chat_id: run.conversation_id,
        })
    }
}

fn routine_graph(message: &str) -> ServiceResult<Graph> {
    let id = NodeId::parse(CHAT_NODE).map_err(|error| ServiceError::Internal(error.to_string()))?;
    Ok(Graph {
        nodes: vec![Node {
            id: id.clone(),
            label: "Message".to_string(),
            spec: NodeSpec::Chat {
                message: Template(message.to_string()),
                timeout_ms: CHAT_DEFAULT_TIMEOUT_MS,
            },
        }],
        edges: vec![Edge {
            from: EdgeSource::Trigger,
            port: Port::Out,
            to: id,
        }],
    })
}

/// `draft` with its texts trimmed and inside their limits.
fn checked(draft: RoutineDraft) -> ServiceResult<RoutineDraft> {
    let name = draft.name.trim().to_string();
    let message = draft.message.trim().to_string();
    let refuse = |detail: String| Err(ServiceError::InvalidInput(detail));
    // The name is the first line of what the chat shows.
    if name.is_empty()
        || name.chars().count() > MAX_ROUTINE_NAME_CHARS
        || name.chars().any(char::is_control)
    {
        return refuse(format!(
            "name must be one line of 1 to {MAX_ROUTINE_NAME_CHARS} characters"
        ));
    }
    if message.is_empty() || message.len() > MAX_ROUTINE_MESSAGE_BYTES {
        return refuse(format!(
            "message must contain 1 to {MAX_ROUTINE_MESSAGE_BYTES} bytes"
        ));
    }
    Ok(RoutineDraft {
        name,
        message,
        ..draft
    })
}

impl AutomationService {
    /// The routines of every member, oldest first.
    pub fn routines(&self) -> ServiceResult<Vec<Automation>> {
        Ok(self.engine().store().list_member_scopes()?)
    }

    /// The routine `id`; `not_found` for a project's automation.
    pub fn routine(&self, id: &AutomationId) -> ServiceResult<Automation> {
        self.engine()
            .store()
            .get(id)?
            .filter(|automation| Scope::member(&automation.project_id).is_some())
            .ok_or_else(|| ServiceError::NotFound(format!("routine {id}")))
    }

    /// Makes a routine of `member` that waits for a person's approval: the
    /// only way an automation enters a member's scope. The caller checks
    /// that the member is on the crew.
    pub fn create_routine(
        &self,
        member: &MemberId,
        draft: RoutineDraft,
    ) -> ServiceResult<Automation> {
        self.insert_routine(member, draft, None)
    }

    /// Makes or changes a routine the way a person's save does: the saved
    /// revision is approved.
    pub fn save_routine(
        &self,
        member: &MemberId,
        change: Option<RoutineRef>,
        draft: RoutineDraft,
        enabled: bool,
    ) -> ServiceResult<Automation> {
        let Some(RoutineRef { id, base_revision }) = change else {
            return self.insert_routine(member, draft, Some(enabled));
        };
        let mut next = self.routine(&id)?;
        if next.project_id != Scope::member_key(member) {
            return Err(ServiceError::NotFound(format!("routine {id}")));
        }
        if next.revision != base_revision {
            return Err(ServiceError::RevisionConflict {
                current: next.revision,
            });
        }
        next.revision = base_revision + 1;
        next.enabled = enabled;
        self.fill_routine(&mut next, checked(draft)?)?;
        let saved =
            self.engine()
                .store()
                .save_approved(&next, base_revision, self.engine().now_ms())?;
        log::info!(
            "[Automation] routine {id} saved at revision {}",
            saved.revision
        );
        self.changed(&saved);
        Ok(saved)
    }

    /// `approved`: `None` leaves the routine a proposal, `Some(enabled)`
    /// approves it.
    fn insert_routine(
        &self,
        member: &MemberId,
        draft: RoutineDraft,
        approved: Option<bool>,
    ) -> ServiceResult<Automation> {
        let draft = checked(draft)?;
        let scope = Scope::member_key(member);
        let store = self.engine().store();
        if store.list(Some(&scope))?.len() >= MAX_ROUTINES_PER_MEMBER {
            return Err(ServiceError::InvalidInput(format!(
                "a member can have at most {MAX_ROUTINES_PER_MEMBER} routines"
            )));
        }
        let now = self.engine().now_ms();
        let mut routine = Automation::new(scope, draft.name.clone(), now);
        if let Some(enabled) = approved {
            routine.enabled = enabled;
            routine.approved_revision = Some(routine.revision);
        }
        self.fill_routine(&mut routine, draft)?;
        let created = store.create(&routine, now)?;
        log::info!(
            "[Automation] created routine {} of member {member} (approved: {})",
            created.id,
            approved.is_some()
        );
        self.changed(&created);
        Ok(created)
    }

    /// Writes `draft` into `routine`; a draft the validator refuses is never
    /// stored.
    fn fill_routine(&self, routine: &mut Automation, draft: RoutineDraft) -> ServiceResult<()> {
        routine.graph = routine_graph(&draft.message)?;
        routine.name = draft.name;
        routine.trigger = Trigger::Schedule {
            schedule: draft.when,
        };
        routine.missed = draft.missed;
        let issues = super::graph::validate(routine);
        if issues.is_empty() {
            Ok(())
        } else {
            Err(ServiceError::HasIssues(issues))
        }
    }

    /// A person approves a proposed routine, on or off.
    pub fn approve_routine(
        &self,
        id: &AutomationId,
        revision: u64,
        enabled: bool,
    ) -> ServiceResult<Automation> {
        let mut next = self.routine(id)?;
        if next.revision != revision {
            return Err(ServiceError::RevisionConflict {
                current: next.revision,
            });
        }
        let issues = super::graph::validate(&next);
        if !issues.is_empty() {
            return Err(ServiceError::HasIssues(issues));
        }
        next.enabled = enabled;
        let saved = self
            .engine()
            .store()
            .save_approved(&next, revision, self.engine().now_ms())?;
        log::info!(
            "[Automation] routine {id} approved at revision {revision} (enabled: {enabled})"
        );
        self.changed(&saved);
        Ok(saved)
    }

    /// Runs of members' routines, newest first, deleted routines included.
    pub fn routine_runs(
        &self,
        member: Option<&MemberId>,
        routine: Option<&AutomationId>,
        before: Option<i64>,
        limit: usize,
    ) -> ServiceResult<Vec<RoutineRun>> {
        let scope = member.map(Scope::member_key);
        let runs = self.engine().store().list_member_runs(
            &RunFilter {
                project_id: scope.as_deref(),
                automation_id: routine,
                before,
            },
            limit.min(MAX_RUNS_PAGE),
        )?;
        Ok(runs
            .into_iter()
            .filter_map(
                |ScopedRun {
                     project_id,
                     name,
                     run,
                 }| { RoutineRun::of(&project_id, name, run) },
            )
            .collect())
    }

    /// Starts `id` now, and answers the run as clients read it.
    pub fn run_routine_now(&self, id: &AutomationId) -> ServiceResult<RoutineRun> {
        let routine = self.routine(id)?;
        let run = self.run_now(id)?;
        RoutineRun::of(&routine.project_id, routine.name, run)
            .ok_or_else(|| ServiceError::NotFound(format!("routine {id}")))
    }

    /// Cancels a run of a routine; `not_found` for a project's run.
    pub fn cancel_routine_run(&self, run_id: &RunId) -> ServiceResult<bool> {
        let not_found = || ServiceError::NotFound(format!("run {run_id}"));
        let store = self.engine().store();
        let run = store.get_run(run_id)?.ok_or_else(not_found)?;
        store
            .project_of(&run.automation_id)?
            .filter(|scope| Scope::member(scope).is_some())
            .ok_or_else(not_found)?;
        self.cancel_run(run_id)
    }

    /// Deletes a routine and cancels its run. One already deleted answers
    /// like the first time; a project's automation is `not_found`.
    pub fn delete_routine(&self, id: &AutomationId) -> ServiceResult<()> {
        self.engine()
            .store()
            .project_of(id)?
            .filter(|scope| Scope::member(scope).is_some())
            .ok_or_else(|| ServiceError::NotFound(format!("routine {id}")))?;
        match self.delete(id) {
            Err(ServiceError::NotFound(_)) => Ok(()),
            result => result,
        }
    }

    /// The member was let go: every routine stops and is deleted. Answers
    /// how many there were.
    pub fn delete_member_routines(&self, member: &MemberId) -> ServiceResult<usize> {
        let routines = self
            .engine()
            .store()
            .list(Some(&Scope::member_key(member)))?;
        for routine in &routines {
            self.delete(&routine.id)?;
        }
        if !routines.is_empty() {
            log::info!(
                "[Automation] deleted {} routine(s) of a member who was let go",
                routines.len()
            );
        }
        Ok(routines.len())
    }
}
