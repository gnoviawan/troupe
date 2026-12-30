//! The routines of the crew's members and groups over `/ws`: a crew-shaped surface over the
//! automation service (`crate::automation::routines`). Every id that belongs
//! to a project's automation answers `not_found`. Changes reach watchers
//! through the `routines` scope of the `crew` watch.

use futures::future::BoxFuture;

use super::*;
use crate::automation::events::EventTrigger;
use crate::automation::model::{Automation, AutomationId, RunId, Trigger};
use crate::automation::routine_events::FirstLook;
use crate::automation::routines::{
    message_of, RoutineDraft, RoutineRef, RoutineWhen, MAX_RUNS_PAGE,
};
use crate::automation::scope::{Missed, Owner, Scope};
use crate::automation::service::{AutomationService, ServiceError, ServiceResult};
use crate::crew::asking::CannotAsk;
use crate::crew::model::validate_slug;
use crate::crew::post::{host_agent, StartError};
use crate::crew::routine_chat;
use crate::crew::routine_watch::{group_routines, routine_view, routines, without_private_words};
use crate::crew::{CrewGroup, CrewStore, MemberId};
use crate::web::prompt_turn::PromptTurnError;

const DEFAULT_RUNS: usize = 20;
const MAX_ASK_BYTES: usize = 2 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ListPayload {
    member_id: Option<String>,
    group_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RunsPayload {
    member_id: Option<String>,
    group_id: Option<String>,
    routine_id: Option<String>,
    limit: Option<usize>,
    before: Option<i64>,
    before_run_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SavePayload {
    /// Whose routine it is: one of these two.
    member_id: Option<String>,
    group_id: Option<String>,
    /// The member who answers in the group, when it is not up to the group.
    answers: Option<String>,
    routine_id: Option<String>,
    base_revision: Option<u64>,
    name: String,
    message: String,
    when: RoutineWhen,
    missed: Option<Missed>,
    enabled: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ApprovePayload {
    routine_id: String,
    revision: u64,
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EnablePayload {
    routine_id: String,
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RoutinePayload {
    routine_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RoutineAtPayload {
    routine_id: String,
    revision: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RunPayload {
    run_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AskPayload {
    /// Who sets it up.
    member_id: String,
    text: String,
    /// The group that the routine is meant for.
    for_group: Option<String>,
}

/// A refused request: the code, the message and what else the client needs.
#[derive(Debug)]
pub(super) struct Refusal {
    pub(super) code: &'static str,
    message: String,
    pub(super) details: Option<Value>,
}

impl Refusal {
    pub(super) fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            details: None,
        }
    }

    pub(super) fn invalid(message: impl Into<String>) -> Self {
        Self::new("VALIDATION_ERROR", message)
    }

    pub(super) fn unknown_member(id: &str) -> Self {
        Self::new("not_found", format!("no crew member is named {id}"))
    }

    fn unknown_group(id: &str) -> Self {
        Self::new("not_found", format!("no group has the id {id}"))
    }

    /// The message says what helps, and the person reads it.
    pub(super) fn cannot_ask(refusal: &CannotAsk) -> Self {
        Self::new(CannotAsk::CODE, refusal.to_string())
    }

    /// The person's own Stop came first.
    pub(super) fn stopped() -> Self {
        Self::new(
            PromptTurnError::STOPPED_CODE,
            PromptTurnError::STOPPED_MESSAGE,
        )
    }

    /// Why no turn started in the chat of `member`.
    pub(super) fn not_started(error: &StartError, member: &str) -> Self {
        match error {
            StartError::Busy | StartError::KeepsApp | StartError::NoRoom => Self::new(
                "CREW_MEMBER_BUSY",
                "the member is still working; try again in a moment",
            ),
            StartError::MemberGone => Self::unknown_member(member),
            StartError::Paused => Self::new("CREW_PAUSED", "the member is paused"),
            StartError::CannotAsk(refusal) => Self::cannot_ask(refusal),
            StartError::Unavailable(reason) => Self::new("CREW_CHAT_FAILED", *reason),
            StartError::Cancelled => Self::stopped(),
        }
    }

    pub(super) fn reply(self, id: String) -> WsReply {
        let mut reply = WsReply::err_with_code(id, self.code, self.message);
        if let Some(error) = reply.err.as_mut() {
            error.details = self.details;
        }
        reply
    }
}

impl From<ServiceError> for Refusal {
    fn from(error: ServiceError) -> Self {
        match error {
            ServiceError::NotFound(what) => Self::new("not_found", format!("{what} not found")),
            ServiceError::RevisionConflict { current } => Self {
                details: Some(json!({ "currentRevision": current })),
                ..Self::new(
                    "REVISION_CONFLICT",
                    format!("the routine changed since it was read: it is at revision {current}"),
                )
            },
            ServiceError::HasIssues(issues) => {
                let messages: Vec<&str> = issues.iter().map(|i| i.message.as_str()).collect();
                Self {
                    details: Some(json!({ "issues": issues })),
                    ..Self::invalid(messages.join("; "))
                }
            }
            ServiceError::InvalidInput(message) => Self::invalid(message),
            ServiceError::InvalidOps(error) => Self::invalid(error.to_string()),
            ServiceError::NotApproved => Self::new(
                "CREW_ROUTINE_NOT_APPROVED",
                "approve the routine before running it",
            ),
            error @ (ServiceError::Secret(_) | ServiceError::Internal(_)) => {
                log::error!("[crew-routines] a request failed: {error}");
                Self::new(
                    "CREW_ROUTINES_FAILED",
                    "the routines could not be read or saved",
                )
            }
        }
    }
}

/// No automation service runs on this host.
pub(super) fn unavailable(id: String) -> WsReply {
    WsReply::err_with_code(
        id,
        "CREW_ROUTINES_UNAVAILABLE",
        "routines are not available on this host",
    )
}

pub(super) fn parse<T: serde::de::DeserializeOwned>(payload: &Value) -> Result<T, Refusal> {
    // The error may quote what was sent, so it goes back and is not logged.
    serde_json::from_value(payload.clone())
        .map_err(|error| Refusal::invalid(format!("malformed routine request: {error}")))
}

fn member_id(id: &str) -> Result<MemberId, Refusal> {
    MemberId::parse(id).map_err(|_| Refusal::unknown_member(id))
}

/// `id` as a member who is on the crew now.
pub(super) fn on_crew(crew: &CrewStore, id: &str) -> Result<MemberId, Refusal> {
    let member = member_id(id)?;
    if crew.state().member(id).is_none() {
        return Err(Refusal::unknown_member(id));
    }
    Ok(member)
}

/// `id` as a group the crew has now.
fn group_there(crew: &CrewStore, id: &str) -> Result<Owner, Refusal> {
    match crew.state().group(id) {
        Some(group) => Ok(Owner::Group(group.id.clone())),
        None => Err(Refusal::unknown_group(id)),
    }
}

/// The member or the group a list is for, when it is for one. `find` says who
/// can be asked for.
fn of_one(
    member: Option<&str>,
    group: Option<&str>,
    find: impl Fn(&str) -> Result<MemberId, Refusal>,
) -> Result<Option<Owner>, Refusal> {
    match (member, group) {
        (None, None) => Ok(None),
        (Some(id), None) => Ok(Some(Owner::Member(find(id)?))),
        // One that was deleted keeps a readable history, as a member does.
        (None, Some(id)) => validate_slug("group", id)
            .map(|()| Some(Owner::Group(id.to_string())))
            .map_err(|_| Refusal::unknown_group(id)),
        (Some(_), Some(_)) => Err(Refusal::invalid("give memberId or groupId, not both")),
    }
}

/// Whose routine a save is for. `answers` has to be somebody of the group.
fn saved_for(asked: &SavePayload, crew: &CrewStore) -> Result<Owner, Refusal> {
    match (&asked.member_id, &asked.group_id) {
        (Some(member), None) if asked.answers.is_none() => {
            Ok(Owner::Member(on_crew(crew, member)?))
        }
        (Some(_), None) => Err(Refusal::invalid("answers needs groupId")),
        (None, Some(group)) => {
            let owner = group_there(crew, group)?;
            let is_in_it = |id: &String| {
                let state = crew.state();
                let group = state.group(group);
                group.is_some_and(|group| group.members.contains(id))
            };
            if asked.answers.as_ref().is_some_and(|id| !is_in_it(id)) {
                return Err(Refusal::invalid("who answers has to be in the group"));
            }
            Ok(owner)
        }
        _ => Err(Refusal::invalid("give memberId or groupId, one of them")),
    }
}

/// Boxed: `crew_routine_ask` opens a chat and waits for a turn, and every
/// dispatch arm would otherwise hold that whole future in the frame of
/// `route_request`.
pub(super) fn handle_crew_routines<'a>(
    id: String,
    request: &'a str,
    payload: &'a Value,
    env: &'a HandlerEnv,
) -> BoxFuture<'a, WsReply> {
    Box::pin(reply_to(id, request, payload, env))
}

async fn reply_to(id: String, request: &str, payload: &Value, env: &HandlerEnv) -> WsReply {
    let Some(service) = crate::automation::service::installed() else {
        return unavailable(id);
    };
    let Some(crew) = crate::crew::installed() else {
        return WsReply::err(
            id,
            WsErrorCode::Unsupported,
            "Crew is not available on this host",
        );
    };
    let answered = if request == "crew_routine_ask" {
        ask(payload, env, &crew).await
    } else {
        match check_event(request, payload, &service, &crew).await {
            Ok(first) => answer(request, payload, &service, &crew, first.as_ref()),
            Err(refusal) => Err(refusal),
        }
    };
    match answered {
        Ok(payload) => WsReply::ok(id, Some(payload)),
        Err(refusal) => {
            info!("[crew-routines] {request} refused ({})", refusal.code);
            refusal.reply(id)
        }
    }
}

/// Before a request turns an event routine on, asks its app whether it can
/// be checked, or looks at its page. One that is on and keeps watching the same
/// is not asked again, so an app that is down does not block an edit of the
/// message. A price that was to be picked again is looked at again.
async fn check_event(
    request: &str,
    payload: &Value,
    service: &AutomationService,
    crew: &CrewStore,
) -> Result<Option<FirstLook>, Refusal> {
    let (member, event, watching) = match request {
        "crew_routine_save" => {
            let asked: SavePayload = parse(payload)?;
            let RoutineWhen::Event(event) = asked.when else {
                return Ok(None);
            };
            let current = asked
                .routine_id
                .map(|id| service.routine(&AutomationId::from(id)))
                .transpose()?;
            let stays = current.as_ref().is_none_or(Automation::armed);
            if !asked.enabled.unwrap_or(stays) {
                return Ok(None);
            }
            let watching = current.filter(Automation::armed);
            // Only a member has apps. The save refuses it for a group.
            let Some(member) = &asked.member_id else {
                return Ok(None);
            };
            (on_crew(crew, member)?, event, watching)
        }
        "crew_routine_approve" | "crew_routine_set_enabled" => {
            let (id, enabled) = if request == "crew_routine_approve" {
                let asked: ApprovePayload = parse(payload)?;
                (asked.routine_id, asked.enabled)
            } else {
                let asked: EnablePayload = parse(payload)?;
                (asked.routine_id, asked.enabled)
            };
            if !enabled {
                return Ok(None);
            }
            let routine = service.routine(&AutomationId::from(id))?;
            let Trigger::Event { event } = routine.trigger.clone() else {
                return Ok(None);
            };
            let Some(member) = Scope::member(&routine.project_id) else {
                return Ok(None);
            };
            (member, event, Some(routine).filter(Automation::armed))
        }
        _ => return Ok(None),
    };
    let same = watching.is_some_and(|routine| {
        !service.waits_for_pick(&routine)
            && routine
                .event()
                .is_some_and(|before| before.same_source(&event))
    });
    if same {
        return Ok(None);
    }
    match &event {
        EventTrigger::AppItems(source) => service.check_app(&member, source).await?,
        EventTrigger::Page(watch) => return Ok(Some(service.check_page(watch).await?)),
    }
    Ok(None)
}

fn answer(
    request: &str,
    payload: &Value,
    service: &AutomationService,
    crew: &CrewStore,
    first: Option<&FirstLook>,
) -> Result<Value, Refusal> {
    let routine = |saved: ServiceResult<Automation>| -> Result<Value, Refusal> {
        let mut saved = saved?;
        if let Some(first) = first {
            service.saw_page(&saved.id, first)?;
            saved = service.routine(&saved.id)?;
        }
        let view = routine_view(service, &crew.state(), &saved)
            .ok_or_else(|| Refusal::new("not_found", "routine not found"))?;
        Ok(json!({ "routine": view }))
    };
    match request {
        "crew_routines" => {
            let ListPayload {
                member_id: member,
                group_id: group,
            } = parse(payload)?;
            let one = of_one(member.as_deref(), group.as_deref(), |id| on_crew(crew, id))?;
            let state = crew.state();
            let (members, groups) = match &one {
                None => (
                    routines(service, &state, None)?,
                    group_routines(service, &state, None)?,
                ),
                Some(Owner::Member(member)) => {
                    (routines(service, &state, Some(member))?, Vec::new())
                }
                Some(Owner::Group(group)) => {
                    group_there(crew, group)?;
                    (Vec::new(), group_routines(service, &state, Some(group))?)
                }
            };
            Ok(json!({ "watchesPages": true, "routines": members, "groupRoutines": groups }))
        }
        "crew_routine_runs" => {
            let asked: RunsPayload = parse(payload)?;
            // A member who was let go keeps a readable history.
            let one = of_one(
                asked.member_id.as_deref(),
                asked.group_id.as_deref(),
                member_id,
            )?;
            let before_run = asked.before_run_id.map(RunId::from);
            if before_run.is_some() && asked.before.is_none() {
                return Err(Refusal::invalid("beforeRunId needs before"));
            }
            let runs = service.routine_runs(
                one.as_ref(),
                asked.routine_id.map(AutomationId::from).as_ref(),
                asked.before.map(|at| (at, before_run.as_ref())),
                asked.limit.unwrap_or(DEFAULT_RUNS).clamp(1, MAX_RUNS_PAGE),
            )?;
            Ok(json!({ "runs": without_private_words(&crew.state(), runs) }))
        }
        "crew_routine_save" => routine(save(parse(payload)?, service, crew)?),
        "crew_routine_approve" => {
            let asked: ApprovePayload = parse(payload)?;
            routine(service.approve_routine(
                &AutomationId::from(asked.routine_id),
                asked.revision,
                asked.enabled,
            ))
        }
        "crew_routine_set_enabled" => {
            let asked: EnablePayload = parse(payload)?;
            routine(service.enable_routine(&AutomationId::from(asked.routine_id), asked.enabled))
        }
        "crew_routine_seen" => {
            let asked: RoutinePayload = parse(payload)?;
            routine(service.routine_seen(&AutomationId::from(asked.routine_id)))
        }
        "crew_routine_run_now" => {
            let asked: RoutineAtPayload = parse(payload)?;
            let run =
                service.run_routine_now(&AutomationId::from(asked.routine_id), asked.revision)?;
            Ok(json!({ "run": run }))
        }
        "crew_routine_cancel_run" => {
            let asked: RunPayload = parse(payload)?;
            let cancelled = service.cancel_routine_run(&RunId::from(asked.run_id))?;
            Ok(json!({ "cancelled": cancelled }))
        }
        "crew_routine_delete" => {
            let asked: RoutineAtPayload = parse(payload)?;
            service.delete_routine(&AutomationId::from(asked.routine_id), asked.revision)?;
            Ok(json!({}))
        }
        other => Err(Refusal::invalid(format!("unknown routine request {other}"))),
    }
}

/// A person's save: the outer error is a refusal of the request, the inner
/// one the service's.
fn save(
    asked: SavePayload,
    service: &AutomationService,
    crew: &CrewStore,
) -> Result<ServiceResult<Automation>, Refusal> {
    let owner = saved_for(&asked, crew)?;
    let change = match (asked.routine_id, asked.base_revision) {
        (None, _) => None,
        (Some(id), Some(base_revision)) => Some(RoutineRef {
            id: AutomationId::from(id),
            base_revision,
        }),
        (Some(_), None) => {
            return Err(Refusal::invalid(
                "baseRevision is required to change a routine",
            ))
        }
    };
    let old = change
        .as_ref()
        .and_then(|old| service.routine(&old.id).ok());
    // To give a proposal to somebody else is to save a new routine with its
    // words, and nothing says which one it was.
    let routines = service.routines()?;
    let is_proposal = |one: &&Automation| one.approved_revision != Some(one.revision);
    let proposals = routines.iter().filter(is_proposal);
    let before = old.iter().chain(proposals).filter_map(message_of);
    let before = before.collect::<Vec<_>>().join("\n");
    let group = asked.group_id.as_deref();
    crew.user_wrote(group, &asked.message, &before);
    // An editor that does not know `missed` leaves it as it is.
    let missed = match (asked.missed, &change) {
        (Some(missed), _) => missed,
        (None, Some(change)) => service.routine(&change.id)?.missed,
        (None, None) => Missed::default(),
    };
    let draft = RoutineDraft {
        name: asked.name,
        message: asked.message,
        when: asked.when,
        missed,
        answers: asked.answers,
    };
    let saved = match service.save_routine(owner.clone(), change, draft, asked.enabled) {
        Ok(saved) => saved,
        Err(error) => return Ok(Err(error)),
    };
    // Gone while this saved: that cleanup may have missed the routine.
    let state = crew.state();
    let gone = match &owner {
        Owner::Member(id) if state.member(id.as_str()).is_none() => {
            Refusal::unknown_member(id.as_str())
        }
        Owner::Group(id) if state.group(id).is_none() => Refusal::unknown_group(id),
        Owner::Member(_) | Owner::Group(_) => return Ok(Ok(saved)),
    };
    service.delete_routine(&saved.id, None)?;
    Err(gone)
}

/// The group `id`, when `member` can set up a routine for it. The sentence goes
/// to the member's own chat, and what is said there is known everywhere.
fn set_up_by(crew: &CrewStore, member: &str, id: &str) -> Result<CrewGroup, Refusal> {
    let state = crew.state();
    let group = state.group(id).ok_or_else(|| Refusal::unknown_group(id))?;
    if !group.members.iter().any(|one| one == member) {
        return Err(Refusal::invalid("who sets it up has to be in the group"));
    }
    if group.keeps_to_itself {
        return Err(Refusal::invalid(
            "the group keeps to itself: save its routine with crew_routine_save",
        ));
    }
    Ok(group.clone())
}

async fn ask(payload: &Value, env: &HandlerEnv, crew: &Arc<CrewStore>) -> Result<Value, Refusal> {
    let asked: AskPayload = parse(payload)?;
    let member = on_crew(crew, &asked.member_id)?;
    if asked.text.trim().is_empty() || asked.text.len() > MAX_ASK_BYTES {
        return Err(Refusal::invalid(format!(
            "text must contain 1 to {MAX_ASK_BYTES} bytes"
        )));
    }
    let group = asked.for_group.as_deref();
    let group = group
        .map(|group| set_up_by(crew, &asked.member_id, group))
        .transpose()?;
    let sentence = routine_chat::Asked {
        sentence: &asked.text,
        group: group.as_ref(),
    };
    let chat = routine_chat::ask(
        &env.acp,
        &env.relay,
        crew,
        &member,
        &host_agent,
        sentence,
        routine_chat::ASK_BUSY_WAIT,
    )
    .await
    .map_err(|error| Refusal::not_started(&error, &asked.member_id))?;
    Ok(json!({ "chatId": chat }))
}

#[cfg(test)]
#[path = "crew_routines_tests.rs"]
mod tests;
