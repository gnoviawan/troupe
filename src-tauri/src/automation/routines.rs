//! The crew's routines, over the automation service. A routine is an automation
//! of a member or a group ([`Owner`]) with one fixed graph: the trigger, then
//! one `chat` node. Nothing here keeps state of its own.

use serde::{de::Error as _, Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::events::EventTrigger;
use super::model::{
    Automation, AutomationChanged, AutomationId, Edge, EdgeSource, Graph, Isolation, Issue,
    LastRun, Node, NodeId, NodeSpec, Port, Purpose, Run, RunId, RunStatus, RunTrigger, Schedule,
    Template, Trigger,
};
use super::policy::trigger_summary;
use super::schedule;
use super::scope::{Missed, Owner, Scope, CHAT_DEFAULT_TIMEOUT_MS};
use super::service::{AutomationService, ServiceError, ServiceResult};
use super::store::{RunFilter, ScopedRun};
use crate::crew::model::MemberId;
use troupe_protocol::ws::{CrewNoteFrom, CrewRoutinePage};

/// Of one member, and of one group.
pub const MAX_ROUTINES_PER_OWNER: usize = 32;
pub const MAX_ROUTINE_NAME_CHARS: usize = 80;
pub const MAX_ROUTINE_MESSAGE_BYTES: usize = 8 * 1024;
pub const MAX_RUNS_PAGE: usize = 100;
const UPCOMING_WINDOW_MS: i64 = 7 * 24 * 60 * 60 * 1000;
const MAX_UPCOMING: usize = 20;
const CHAT_NODE: &str = "chat";

/// What starts a routine: a time, something new in an app, or a web page. On
/// the wire it is the inner object of one of them, told apart by `kind`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum RoutineWhen {
    Schedule(Schedule),
    Event(EventTrigger),
}

impl<'de> Deserialize<'de> for RoutineWhen {
    /// Picks by `kind`, so an error names the field that is wrong and not
    /// just that nothing matched.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        if value["kind"] != "app_items" && value["kind"] != "page" {
            return serde_json::from_value(value)
                .map(Self::Schedule)
                .map_err(D::Error::custom);
        }
        let event: EventTrigger =
            serde_json::from_value(value.clone()).map_err(D::Error::custom)?;
        let read = serde_json::to_value(&event).map_err(D::Error::custom)?;
        match unread_field(&value, &read) {
            Some(name) => Err(D::Error::custom(format!("unknown field {name:?}"))),
            None => Ok(Self::Event(event)),
        }
    }
}

/// A field of `sent` that is not in `read`. A misspelled `active_hours` would
/// otherwise have the app checked all day. Only what clients send is this
/// strict: a stored routine with a field this host does not know still loads.
/// A `null` says nothing, so it is let through.
fn unread_field<'a>(sent: &'a Value, read: &Value) -> Option<&'a str> {
    if let (Value::Array(sent), Value::Array(read)) = (sent, read) {
        return sent
            .iter()
            .zip(read)
            .find_map(|(sent, read)| unread_field(sent, read));
    }
    sent.as_object()?
        .iter()
        .filter(|(_, field)| !field.is_null())
        .find_map(|(name, field)| match read.get(name) {
            Some(known) => unread_field(field, known),
            None => Some(name.as_str()),
        })
}

impl From<Schedule> for RoutineWhen {
    fn from(schedule: Schedule) -> Self {
        Self::Schedule(schedule)
    }
}

impl RoutineWhen {
    /// `None` for an automation that only runs by hand.
    fn of(trigger: &Trigger) -> Option<Self> {
        match trigger {
            Trigger::Manual => None,
            Trigger::Schedule { schedule } => Some(Self::Schedule(schedule.clone())),
            Trigger::Event { event } => Some(Self::Event(event.clone())),
        }
    }

    fn into_trigger(self) -> Trigger {
        match self {
            Self::Schedule(schedule) => Trigger::Schedule { schedule },
            Self::Event(event) => Trigger::Event { event },
        }
    }
}

/// What a person or a member writes when making or changing a routine.
#[derive(Debug, Clone)]
pub struct RoutineDraft {
    pub name: String,
    pub message: String,
    pub when: RoutineWhen,
    pub missed: Missed,
    /// The member who answers in a group; `None` when the group decides, and
    /// for a member's routine. The caller checks that the member is in it.
    pub answers: Option<String>,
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
    /// `memberId` or `groupId`.
    #[serde(flatten)]
    pub owner: Owner,
    /// The member who answers in the group, when one was picked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answers: Option<String>,
    pub name: String,
    /// What the member gets each time, or the group reads.
    pub message: String,
    pub when: RoutineWhen,
    pub when_label: String,
    pub missed: Missed,
    pub enabled: bool,
    /// Enabled, approved and with a slot ahead.
    pub armed: bool,
    /// Waiting for a person to approve this revision.
    pub proposed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proposed_by: Option<String>,
    /// The answer in which the member proposed it, also once it is approved.
    /// `None` for one a person made.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<CrewNoteFrom>,
    pub revision: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approved_revision: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_run_at: Option<i64>,
    /// The slots of the next 7 days, at most 20; empty while disabled. A
    /// proposed routine shows the slots it would get. Always empty for an
    /// event routine: nobody knows when something arrives.
    pub upcoming: Vec<i64>,
    /// Event routines only: the runs that got items since midnight.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub events_today: Option<u32>,
    /// Event routines only: the last check of the app failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failing: Option<bool>,
    /// Page routines only: how the page stands.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<CrewRoutinePage>,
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
    /// `None` for an automation that is no routine (see [`is_routine`]).
    /// `member_name`, of the member who made it, signs a proposal.
    pub fn of(automation: &Automation, member_name: Option<&str>, now_ms: i64) -> Option<Self> {
        if !is_routine(automation) {
            return None;
        }
        let owner = Owner::of(&automation.project_id)?;
        let when = RoutineWhen::of(&automation.trigger)?;
        let message = fixed_message(&automation.graph)?.as_str().to_string();
        let proposed = automation.approved_revision != Some(automation.revision);
        let upcoming = match &when {
            RoutineWhen::Schedule(schedule) if automation.enabled => upcoming(schedule, now_ms),
            RoutineWhen::Schedule(_) | RoutineWhen::Event(_) => Vec::new(),
        };
        Some(Self {
            id: automation.id.clone(),
            owner,
            answers: answers_of(automation).map(str::to_string),
            name: automation.name.clone(),
            message,
            when_label: trigger_summary(&automation.trigger),
            when,
            missed: automation.missed,
            enabled: automation.enabled,
            armed: automation.armed() && automation.next_run_at.is_some(),
            proposed,
            // Only the member itself proposes: a person's save approves.
            proposed_by: member_name.filter(|_| proposed).map(str::to_string),
            from: automation.suggested_in.clone(),
            revision: automation.revision,
            approved_revision: automation.approved_revision,
            next_run_at: automation.next_run_at,
            upcoming,
            events_today: None,
            failing: None,
            page: None,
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
    /// `memberId` or `groupId`.
    #[serde(flatten)]
    pub owner: Owner,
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
    /// Event runs only: how many new items it was about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event_count: Option<u32>,
}

impl RoutineRun {
    fn of(project_id: &str, name: String, run: Run) -> Option<Self> {
        Some(Self {
            owner: Owner::of(project_id)?,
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
            event_count: run
                .event
                .filter(|event| event.notice.is_none())
                .map(|event| event.count),
        })
    }
}

fn routine_graph(message: &str, answers: Option<String>) -> ServiceResult<Graph> {
    let id = NodeId::parse(CHAT_NODE).map_err(|error| ServiceError::Internal(error.to_string()))?;
    Ok(Graph {
        nodes: vec![Node {
            id: id.clone(),
            label: "Message".to_string(),
            spec: NodeSpec::Chat {
                message: Template(message.to_string()),
                timeout_ms: CHAT_DEFAULT_TIMEOUT_MS,
                answers,
            },
        }],
        edges: vec![Edge {
            from: EdgeSource::Trigger,
            port: Port::Out,
            to: id,
        }],
    })
}

/// The message of a graph that is the trigger and one `chat` node, which is
/// all that Crew shows of a routine; `None` for any other graph.
pub(super) fn fixed_message(graph: &Graph) -> Option<&Template> {
    let ([node], [edge]) = (graph.nodes.as_slice(), graph.edges.as_slice()) else {
        return None;
    };
    let NodeSpec::Chat { message, .. } = &node.spec else {
        return None;
    };
    (edge.from == EdgeSource::Trigger && edge.port == Port::Out && edge.to == node.id)
        .then_some(message)
}

/// The member who was picked to answer in a group.
#[must_use]
pub fn answers_of(automation: &Automation) -> Option<&str> {
    automation
        .graph
        .nodes
        .iter()
        .find_map(|node| match &node.spec {
            NodeSpec::Chat { answers, .. } => answers.as_deref(),
            _ => None,
        })
}

/// What the member gets each time. `None` when `automation` is no routine.
#[must_use]
pub fn message_of(automation: &Automation) -> Option<&str> {
    fixed_message(&automation.graph).map(Template::as_str)
}

/// Whether what Crew shows of `automation` is all that it does: a member's or a
/// group's, on a schedule or an app's events, in no worktree, with the fixed
/// graph.
fn is_routine(automation: &Automation) -> bool {
    Owner::of(&automation.project_id).is_some()
        && automation.purpose == Purpose::Routine
        && RoutineWhen::of(&automation.trigger).is_some()
        && automation.isolation == Isolation::SharedInRoot
        && fixed_message(&automation.graph).is_some()
}

/// Refuses to turn on, or propose, a schedule with no slot ahead: a one-time
/// routine whose time passed would look on and never run.
fn has_a_slot(when: &Schedule, now_ms: i64) -> ServiceResult<()> {
    match schedule::compute_next_run(when, now_ms) {
        Ok(None) => Err(ServiceError::HasIssues(vec![Issue::schedule_in_past()])),
        // The validator reports a schedule that cannot be read.
        Ok(Some(_)) | Err(_) => Ok(()),
    }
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
    /// The routines of every member and every group, oldest first.
    pub fn routines(&self) -> ServiceResult<Vec<Automation>> {
        let mut all = self.engine().store().list_crew_scopes()?;
        all.retain(|automation| automation.purpose == Purpose::Routine);
        Ok(all)
    }

    /// Refuses the id of a routine of the crew as not found: the project calls
    /// must not reach one, deleted ones included.
    pub(super) fn refuse_routine(&self, id: &AutomationId) -> ServiceResult<()> {
        match self.engine().store().project_of(id)? {
            Some(scope) if Scope::is_crews(&scope) => Err(ServiceError::NotFound(id.to_string())),
            _ => Ok(()),
        }
    }

    /// The run `id` of a project's automation; a routine's is not found.
    pub(super) fn project_run(&self, id: &RunId) -> ServiceResult<Run> {
        let store = self.engine().store();
        let not_found = || ServiceError::NotFound(id.to_string());
        let run = store.get_run(id)?.ok_or_else(not_found)?;
        match store.project_of(&run.automation_id)? {
            Some(scope) if Scope::is_crews(&scope) => Err(not_found()),
            _ => Ok(run),
        }
    }

    /// The routine `id`; `not_found` for anything else (see [`is_routine`]).
    pub fn routine(&self, id: &AutomationId) -> ServiceResult<Automation> {
        self.engine()
            .store()
            .get(id)?
            .filter(is_routine)
            .ok_or_else(|| ServiceError::NotFound(format!("routine {id}")))
    }

    /// Makes a routine of `owner` that waits for a person's approval. The
    /// caller checks that the member is on the crew, or that the group is there.
    pub fn create_routine(
        &self,
        owner: impl Into<Owner>,
        draft: RoutineDraft,
    ) -> ServiceResult<Automation> {
        self.insert_routine(&owner.into(), draft, None)
    }

    /// A routine of `owner` that says the same as `draft` and still waits
    /// for approval: one it proposed before, or that an earlier try left.
    pub fn waiting_routine(
        &self,
        owner: impl Into<Owner>,
        draft: &RoutineDraft,
    ) -> ServiceResult<Option<Automation>> {
        let trigger = draft.when.clone().into_trigger();
        let same = |routine: &Automation| {
            routine.approved_revision.is_none()
                && is_routine(routine)
                && routine.name == draft.name.trim()
                && routine.trigger == trigger
                && routine.missed == draft.missed
                && answers_of(routine) == draft.answers.as_deref()
                && fixed_message(&routine.graph)
                    .is_some_and(|message| message.as_str() == draft.message.trim())
        };
        let scope = owner.into().key();
        let routines = self.engine().store().list(Some(&scope))?;
        Ok(routines.into_iter().find(same))
    }

    /// The answer in which `routine` was proposed, or proposed again: the
    /// newest one says that it waits there.
    pub fn suggested_in(
        &self,
        routine: &AutomationId,
        from: &CrewNoteFrom,
    ) -> ServiceResult<Automation> {
        let linked = self.engine().store().set_suggested_in(routine, from)?;
        self.changed(&linked);
        Ok(linked)
    }

    /// Tells the user's open screens that `by` proposed `routine`.
    pub fn announce_proposal(&self, routine: &Automation, by: String) {
        self.engine().announce(AutomationChanged {
            project_id: routine.project_id.clone(),
            automation_id: Some(routine.id.clone()),
            proposed: true,
            proposed_by: Some(by),
        });
    }

    /// Makes or changes a routine the way a person's save does: the saved
    /// revision is approved. Without `enabled` a new routine is on, and a
    /// changed one stays on or off as it is stored; a proposal stays off.
    pub fn save_routine(
        &self,
        owner: impl Into<Owner>,
        change: Option<RoutineRef>,
        draft: RoutineDraft,
        enabled: Option<bool>,
    ) -> ServiceResult<Automation> {
        let owner = owner.into();
        let Some(RoutineRef { id, base_revision }) = change else {
            return self.insert_routine(&owner, draft, Some(enabled.unwrap_or(true)));
        };
        let mut next = self.routine(&id)?;
        if next.project_id != owner.key() {
            return Err(ServiceError::NotFound(format!("routine {id}")));
        }
        if next.revision != base_revision {
            return Err(ServiceError::RevisionConflict {
                current: next.revision,
            });
        }
        next.revision = base_revision + 1;
        // The store knows whether it ends up on, and then needs a slot ahead.
        self.fill_routine(&mut next, checked(draft)?, false)?;
        let saved = self.engine().store().save_approved(
            &next,
            base_revision,
            enabled,
            self.engine().now_ms(),
        )?;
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
        owner: &Owner,
        draft: RoutineDraft,
        approved: Option<bool>,
    ) -> ServiceResult<Automation> {
        let draft = checked(draft)?;
        let scope = owner.key();
        let store = self.engine().store();
        if store.count(&scope, Some(Purpose::Routine))? >= MAX_ROUTINES_PER_OWNER {
            let who = match owner {
                Owner::Member(_) => "member",
                Owner::Group(_) => "group",
            };
            return Err(ServiceError::InvalidInput(format!(
                "a {who} can have at most {MAX_ROUTINES_PER_OWNER} routines"
            )));
        }
        let now = self.engine().now_ms();
        let mut routine = Automation::new(scope, draft.name.clone(), now);
        if let Some(enabled) = approved {
            routine.enabled = enabled;
            routine.approved_revision = Some(routine.revision);
        }
        self.fill_routine(&mut routine, draft, approved != Some(false))?;
        let created = store.create(&routine, now)?;
        log::info!(
            "[Automation] created routine {} of {} (approved: {})",
            created.id,
            owner.key(),
            approved.is_some()
        );
        self.changed(&created);
        Ok(created)
    }

    /// Writes `draft` into `routine`; a draft the validator refuses is never
    /// stored. One that `must_run` needs a slot ahead.
    fn fill_routine(
        &self,
        routine: &mut Automation,
        draft: RoutineDraft,
        must_run: bool,
    ) -> ServiceResult<()> {
        routine.graph = routine_graph(&draft.message, draft.answers)?;
        routine.name = draft.name;
        routine.trigger = draft.when.into_trigger();
        routine.missed = draft.missed;
        let issues = super::graph::validate(routine);
        if !issues.is_empty() {
            return Err(ServiceError::HasIssues(issues));
        }
        if let Some(when) = routine.schedule().filter(|_| must_run) {
            has_a_slot(when, self.engine().now_ms())?;
        }
        Ok(())
    }

    /// Turns `routine` on or off. On needs a slot ahead.
    pub fn enable_routine(&self, id: &AutomationId, enabled: bool) -> ServiceResult<Automation> {
        let routine = self.routine(id)?;
        if let Some(when) = routine.schedule().filter(|_| enabled) {
            has_a_slot(when, self.engine().now_ms())?;
        }
        self.store_enabled(id, enabled)
    }

    /// The user saw the routine's failed runs.
    pub fn routine_seen(&self, id: &AutomationId) -> ServiceResult<Automation> {
        self.routine(id)?;
        self.engine().store().mark_seen(id)?;
        let seen = self.routine(id)?;
        self.changed(&seen);
        Ok(seen)
    }

    /// A person approves a proposed routine, on or off. On needs a slot
    /// ahead. Approving raises the revision, so a write or a delete from
    /// someone who still sees the proposal is a conflict. One already
    /// approved is only turned on or off and keeps its revision.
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
        if next.approved_revision != Some(revision) {
            next.revision = revision + 1;
        }
        let issues = super::graph::validate(&next);
        if !issues.is_empty() {
            return Err(ServiceError::HasIssues(issues));
        }
        let saved = self.engine().store().save_approved(
            &next,
            revision,
            Some(enabled),
            self.engine().now_ms(),
        )?;
        log::info!(
            "[Automation] routine {id} approved at revision {} (enabled: {enabled})",
            saved.revision
        );
        self.changed(&saved);
        Ok(saved)
    }

    /// Runs of the crew's routines, or of those of `owner`, newest first,
    /// deleted routines included.
    /// `before` is the last run of the page before: when it started and,
    /// when known, its id.
    pub fn routine_runs(
        &self,
        owner: Option<&Owner>,
        routine: Option<&AutomationId>,
        before: Option<(i64, Option<&RunId>)>,
        limit: usize,
    ) -> ServiceResult<Vec<RoutineRun>> {
        let scope = owner.map(Owner::key);
        let runs = self.engine().store().list_crew_runs(
            &RunFilter {
                project_id: scope.as_deref(),
                automation_id: routine,
                before: before.map(|(started_at, _)| started_at),
                before_run: before.and_then(|(_, run)| run),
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

    /// Starts `id` now, and answers the run as clients read it. With a
    /// `revision`, only while the routine is still at it: an edit the caller
    /// has not seen does not run. An event routine gets its message alone.
    pub fn run_routine_now(
        &self,
        id: &AutomationId,
        revision: Option<u64>,
    ) -> ServiceResult<RoutineRun> {
        let routine = self.routine(id)?;
        if revision.is_some_and(|read| read != routine.revision) {
            return Err(ServiceError::RevisionConflict {
                current: routine.revision,
            });
        }
        let run = self.run_loaded(&routine)?;
        RoutineRun::of(&routine.project_id, routine.name, run)
            .ok_or_else(|| ServiceError::NotFound(format!("routine {id}")))
    }

    /// Cancels a run of a routine; `not_found` for a project's run.
    pub fn cancel_routine_run(&self, run_id: &RunId) -> ServiceResult<bool> {
        let not_found = || ServiceError::NotFound(format!("run {run_id}"));
        let store = self.engine().store();
        let run = store.get_run(run_id)?.ok_or_else(not_found)?;
        store
            .crew_scope_of(&run.automation_id, Purpose::Routine)?
            .ok_or_else(not_found)?;
        Ok(self.engine().cancel_run(run_id))
    }

    /// Deletes a routine and cancels its run. One already deleted answers
    /// like the first time; a project's automation is `not_found`. With a
    /// `revision`, only while the routine is still at it: one a person changed
    /// or approved since the caller read it stays.
    pub fn delete_routine(&self, id: &AutomationId, revision: Option<u64>) -> ServiceResult<()> {
        let store = self.engine().store();
        store
            .crew_scope_of(id, Purpose::Routine)?
            .ok_or_else(|| ServiceError::NotFound(format!("routine {id}")))?;
        let Some(routine) = store.get(id)? else {
            return Ok(());
        };
        match self.delete_loaded(&routine, revision) {
            Err(ServiceError::NotFound(_)) => Ok(()),
            result => result,
        }
    }

    /// The member was let go: every routine and look made before `made_before`
    /// (epoch ms) stops and is deleted, and so are the settings, ideas and
    /// muted topics of earlier hires. A later one is of another hire with the
    /// same id. See [`Self::delete_routines_of`].
    pub fn delete_member_routines(
        &self,
        member: &MemberId,
        made_before: u64,
    ) -> ServiceResult<usize> {
        let deleted = self.delete_routines_of(&member.into(), made_before);
        // Last, so no look that is still there can leave another idea.
        if let Err(error) = self.engine().store().delete_initiative(member, made_before) {
            log::error!("[Automation] ideas of a let-go member not deleted: {error}");
            return deleted.and(Err(error.into()));
        }
        deleted
    }

    /// `owner` is gone: every routine and look it had before `made_before`
    /// (epoch ms) stops and is deleted. One that cannot be deleted does not keep
    /// the rest; the first error is answered at the end. Otherwise answers how
    /// many were deleted.
    pub fn delete_routines_of(&self, owner: &Owner, made_before: u64) -> ServiceResult<usize> {
        let (store, scope) = (self.engine().store(), owner.key());
        let live = store.count(&scope, None)?;
        let routines = store.list(Some(&scope))?;
        let unreadable = live.saturating_sub(routines.len());
        if unreadable > 0 {
            log::warn!(
                "[Automation] {unreadable} automation(s) of {scope}, who is gone, cannot be read \
                 by this build and stay stored; they do not run"
            );
        }
        let mut deleted = 0;
        let mut failed = None;
        // What was said in a group goes with it: a later one may have its id.
        if matches!(owner, Owner::Group(_)) {
            if let Err(error) = store.forget_summaries(&scope) {
                log::error!("[Automation] the words of {scope}, who is gone, are kept: {error}");
                failed = Some(error.into());
            }
        }
        let ended = |routine: &&Automation| {
            u64::try_from(routine.created_at).is_ok_and(|made| made < made_before)
        };
        for routine in routines.iter().filter(ended) {
            match self.delete_loaded(routine, None) {
                Ok(()) => deleted += 1,
                // Deleted since the list was read.
                Err(ServiceError::NotFound(_)) => {}
                Err(error) => {
                    log::error!(
                        "[Automation] automation {} of {scope}, who is gone, not deleted: {error}",
                        routine.id
                    );
                    failed = failed.or(Some(error));
                }
            }
        }
        if deleted > 0 {
            log::info!("[Automation] deleted {deleted} automation(s) of {scope}, who is gone");
        }
        failed.map_or(Ok(deleted), Err)
    }
}
