//! What crew members suggest by themselves, over `/ws`: settings, looks and
//! ideas (`crate::automation::looks`, `crate::crew::initiative`). Changes
//! reach watchers through the `initiative` scope of the `crew` watch.

use futures::future::BoxFuture;
use serde::Deserializer;

use super::crew_routines::{on_crew, unavailable, Refusal};
use super::dispatch::approve_capability_refusal;
use super::*;
use crate::automation::events::{AppItems, EventTrigger};
use crate::automation::initiative::{
    hides_something, Answer, Hire, Hours, Idea, IdeaState, Level, SettingsChange,
    MAX_EDITED_TEXT_BYTES,
};
use crate::automation::looks::CrewIdea;
use crate::automation::model::AutomationId;
use crate::automation::routines::{RoutineRef, RoutineWhen};
use crate::automation::service::{AutomationService, ServiceError};
use crate::automation::store::{IdeaRefusal, StoredInitiative};
use crate::crew::initiative::{hire, member_view, start_idea, view, IdeaHost, IdeaStartError};
use crate::crew::post::StartError;
use crate::crew::routine_chat::ASK_BUSY_WAIT;
use crate::crew::{CrewError, CrewStore, MemberId};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReadPayload {
    member_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SetPayload {
    member_id: String,
    base_revision: u64,
    level: Option<Level>,
    every_ms: Option<u64>,
    hours: Option<Hours>,
    stop_at_percent: Option<u8>,
    max_looks_per_day: Option<u32>,
    max_acts_per_day: Option<u32>,
    /// `null` is the agent's default; left out keeps what is stored.
    #[serde(default, deserialize_with = "sent")]
    model: Option<Option<String>>,
}

impl SetPayload {
    fn may_let_act(&self) -> bool {
        self.level == Some(Level::Act) || self.max_acts_per_day.is_some() || self.hours.is_some()
    }

    /// Whether the member could do more by itself than with `stored`.
    fn raises(&self, stored: &StoredInitiative) -> bool {
        let before = &stored.settings;
        let acts = self.level == Some(Level::Act) && before.level != Level::Act;
        let more = self
            .max_acts_per_day
            .is_some_and(|most| most > before.max_acts_per_day);
        // The day it counts for would begin again in another zone.
        let hours = self.hours.as_ref();
        let moves_day = hours.is_some_and(|hours| hours.timezone != before.hours.timezone)
            && self.level.unwrap_or(before.level) == Level::Act;
        acts || more || moves_day
    }
}

/// Tells a field that was sent as `null` from one that was left out.
fn sent<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Option<String>>, D::Error> {
    Option::deserialize(deserializer).map(Some)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SaveLookPayload {
    member_id: String,
    look_id: Option<String>,
    base_revision: Option<u64>,
    enabled: Option<bool>,
    source: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DeleteLookPayload {
    look_id: String,
    revision: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StartPayload {
    idea_id: String,
    text: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AnswerPayload {
    idea_id: String,
    answer: Answer,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TopicPayload {
    member_id: String,
    topic: String,
}

fn refusal(error: ServiceError) -> Refusal {
    match error {
        ServiceError::RevisionConflict { current } => {
            let mut refusal = Refusal::new(
                "REVISION_CONFLICT",
                format!("this changed since it was read: it is at revision {current}"),
            );
            refusal.details = Some(json!({ "currentRevision": current }));
            refusal
        }
        error @ (ServiceError::Secret(_) | ServiceError::Internal(_)) => failed(&error),
        error => Refusal::from(error),
    }
}

fn failed(error: &dyn std::fmt::Display) -> Refusal {
    log::error!("[crew-initiative] a request failed: {error}");
    Refusal::new(
        "CREW_INITIATIVE_FAILED",
        "what the member suggests could not be read or saved",
    )
}

fn unknown_idea() -> Refusal {
    Refusal::new("not_found", "idea not found")
}

fn idea_refusal(error: IdeaRefusal) -> Refusal {
    match error {
        IdeaRefusal::NotFound => unknown_idea(),
        IdeaRefusal::Closed(state) => {
            let mut refusal = Refusal::new(
                "CREW_IDEA_CLOSED",
                match state {
                    IdeaState::Starting => "this idea is being started",
                    IdeaState::Expired => "this idea is too old",
                    _ => "this idea was already answered",
                },
            );
            refusal.details = Some(json!({ "state": state }));
            refusal
        }
        IdeaRefusal::Store(error) => failed(&error),
    }
}

fn parse<T: serde::de::DeserializeOwned>(payload: &Value) -> Result<T, Refusal> {
    // The error may quote what was sent, so it goes back and is not logged.
    serde_json::from_value(payload.clone())
        .map_err(|error| Refusal::invalid(format!("malformed initiative request: {error}")))
}

/// The hire of a member who is on the crew now.
fn hired(crew: &CrewStore, member: &MemberId) -> Result<Hire, Refusal> {
    crew.state()
        .member(member.as_str())
        .and_then(hire)
        .ok_or_else(|| Refusal::unknown_member(member.as_str()))
}

/// The idea `id` of a member who is on the crew now, as it was hired.
fn known_idea(service: &AutomationService, crew: &CrewStore, id: &str) -> Result<Idea, Refusal> {
    let idea = service
        .engine()
        .store()
        .idea(id)
        .map_err(|error| failed(&error))?
        .ok_or_else(unknown_idea)?;
    match hired(crew, &idea.hire.member) {
        Ok(hire) if hire == idea.hire => Ok(idea),
        _ => Err(unknown_idea()),
    }
}

/// Boxed for the same reason as the routine requests: `crew_idea_start` waits
/// for a chat.
pub(super) fn handle_crew_initiative<'a>(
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
    let answered = match request {
        "crew_initiative" => read(payload, &service, &crew),
        "crew_initiative_set" => set(payload, env, &service, &crew),
        "crew_look_save" => save_look(payload, &service, &crew).await,
        "crew_look_delete" => delete_look(payload, &service),
        "crew_idea_start" => start(payload, env, &service, &crew).await,
        "crew_idea_answer" => answer(payload, &service, &crew),
        "crew_topic_unmute" => unmute(payload, &service, &crew),
        other => Err(Refusal::invalid(format!(
            "unknown initiative request {other}"
        ))),
    };
    match answered {
        Ok(payload) => WsReply::ok(id, Some(payload)),
        Err(refusal) => {
            info!("[crew-initiative] {request} refused ({})", refusal.code);
            refusal.reply(id)
        }
    }
}

fn read(payload: &Value, service: &AutomationService, crew: &CrewStore) -> Result<Value, Refusal> {
    let ReadPayload { member_id } = parse(payload)?;
    let member = member_id
        .as_deref()
        .map(|id| on_crew(crew, id))
        .transpose()?;
    let view = view(service, crew, member.as_ref()).map_err(refusal)?;
    Ok(json!(view))
}

fn stored(service: &AutomationService, hire: &Hire) -> Result<StoredInitiative, Refusal> {
    let stored = service.engine().store().initiative(hire);
    stored.map_err(|error| failed(&error))
}

/// Whether the settings in `payload` need the approving right. What is not
/// valid, or is over another revision, saves nothing: the handler says so.
pub(super) fn lets_act(payload: &Value) -> bool {
    let asked = parse::<SetPayload>(payload).ok();
    let Some(asked) = asked.filter(SetPayload::may_let_act) else {
        return false;
    };
    let installed = (
        crate::automation::service::installed(),
        crate::crew::installed(),
    );
    let (Some(service), Some(crew)) = installed else {
        return false;
    };
    MemberId::parse(&asked.member_id)
        .ok()
        .and_then(|member| hired(&crew, &member).ok())
        .and_then(|hire| stored(&service, &hire).ok())
        .is_some_and(|stored| stored.revision == asked.base_revision && asked.raises(&stored))
}

fn set(
    payload: &Value,
    env: &HandlerEnv,
    service: &AutomationService,
    crew: &CrewStore,
) -> Result<Value, Refusal> {
    let asked: SetPayload = parse(payload)?;
    let hire = hired(crew, &on_crew(crew, &asked.member_id)?)?;
    if asked.may_let_act() {
        let stored = stored(service, &hire)?;
        // The save checks it again, so it is made over what this looked at.
        if stored.revision != asked.base_revision {
            return Err(refusal(ServiceError::RevisionConflict {
                current: stored.revision,
            }));
        }
        if asked.raises(&stored) && approve_capability_refusal("", env).is_some() {
            let refused = CrewError::ApproveNotAllowed;
            return Err(Refusal::new(refused.code(), refused.to_string()));
        }
    }
    let change = SettingsChange {
        level: asked.level,
        every_ms: asked.every_ms,
        hours: asked.hours,
        stop_at_percent: asked.stop_at_percent,
        max_looks_per_day: asked.max_looks_per_day,
        max_acts_per_day: asked.max_acts_per_day,
        model: asked.model,
    };
    service
        .set_initiative(&hire, asked.base_revision, change)
        .map_err(refusal)?;
    still_hired(service, crew, &hire)?;
    member(service, crew, &hire)
}

fn member(service: &AutomationService, crew: &CrewStore, hire: &Hire) -> Result<Value, Refusal> {
    let member = member_view(service, &crew.state(), hire).map_err(refusal)?;
    Ok(json!({ "member": member }))
}

/// Let go while this saved: that cleanup may have missed what was saved.
fn still_hired(service: &AutomationService, crew: &CrewStore, hire: &Hire) -> Result<(), Refusal> {
    if hired(crew, &hire.member).is_ok_and(|now| now == *hire) {
        return Ok(());
    }
    let ended = u64::try_from(hire.at).unwrap_or(0) + 1;
    service
        .delete_member_routines(&hire.member, ended)
        .map_err(refusal)?;
    Err(Refusal::unknown_member(hire.member.as_str()))
}

/// `source` as the trigger it becomes. How often and when come from the
/// member's settings, so a client that sends either is told.
fn source_of(mut source: Value) -> Result<AppItems, Refusal> {
    let Some(fields) = source.as_object_mut() else {
        return Err(Refusal::invalid("source must be an app_items object"));
    };
    if let Some(name) = ["every_ms", "active_hours"]
        .into_iter()
        .find(|name| fields.contains_key(*name))
    {
        return Err(Refusal::invalid(format!(
            "source has no {name}: it is one of the member's settings"
        )));
    }
    // The store writes the member's own over it.
    fields.insert(
        "every_ms".to_string(),
        json!(crate::automation::events::MAX_EVERY_MS),
    );
    match parse::<RoutineWhen>(&source)? {
        RoutineWhen::Event(EventTrigger::AppItems(source)) => Ok(source),
        RoutineWhen::Schedule(_) | RoutineWhen::Event(EventTrigger::Page(_)) => {
            Err(Refusal::invalid("source must be an app_items object"))
        }
    }
}

async fn save_look(
    payload: &Value,
    service: &AutomationService,
    crew: &CrewStore,
) -> Result<Value, Refusal> {
    let asked: SaveLookPayload = parse(payload)?;
    let hire = hired(crew, &on_crew(crew, &asked.member_id)?)?;
    let change = match (asked.look_id, asked.base_revision) {
        (None, _) => None,
        (Some(id), Some(base_revision)) => Some(RoutineRef {
            id: AutomationId::from(id),
            base_revision,
        }),
        (Some(_), None) => {
            return Err(Refusal::invalid(
                "baseRevision is required to change a look",
            ))
        }
    };
    let saved = service
        .save_look(&hire, change, asked.enabled, source_of(asked.source)?)
        .await
        .map_err(refusal)?;
    if let Err(gone) = still_hired(service, crew, &hire) {
        // Made after the hire it is for, so the cleanup by time left it.
        service
            .delete_look(&saved.id, saved.revision)
            .map_err(refusal)?;
        return Err(gone);
    }
    let look = service.look_view(&hire, &saved).map_err(refusal)?;
    Ok(json!({ "look": look }))
}

fn delete_look(payload: &Value, service: &AutomationService) -> Result<Value, Refusal> {
    let asked: DeleteLookPayload = parse(payload)?;
    service
        .delete_look(&AutomationId::from(asked.look_id), asked.revision)
        .map_err(refusal)?;
    Ok(json!({}))
}

/// The text a person wrote over an idea's own. What does not show is refused
/// and not taken out: what runs is what the person saw.
fn edited_text(text: &str) -> Result<String, Refusal> {
    let text = text.replace("\r\n", "\n").trim().to_string();
    if text.is_empty() || text.len() > MAX_EDITED_TEXT_BYTES {
        return Err(Refusal::invalid(format!(
            "text must contain 1 to {MAX_EDITED_TEXT_BYTES} bytes"
        )));
    }
    let breaks_text = |c: char| {
        c.is_control() && !matches!(c, '\n' | '\t') || matches!(c, '\u{2028}' | '\u{2029}')
    };
    if hides_something(&text) || text.contains(breaks_text) {
        return Err(Refusal::invalid("the text has characters that do not show"));
    }
    Ok(text)
}

async fn start(
    payload: &Value,
    env: &HandlerEnv,
    service: &Arc<AutomationService>,
    crew: &Arc<CrewStore>,
) -> Result<Value, Refusal> {
    let asked: StartPayload = parse(payload)?;
    let text = asked.text.as_deref().map(edited_text).transpose()?;
    let idea = known_idea(service, crew, &asked.idea_id)?;
    let host = IdeaHost {
        acp: Arc::clone(&env.acp),
        relay: Arc::clone(&env.relay),
        crew: Arc::clone(crew),
        service: Arc::clone(service),
        busy_wait: ASK_BUSY_WAIT,
    };
    let chat = start_idea(host, &idea.id, text)
        .await
        .map_err(|error| match error {
            IdeaStartError::Refused(refused) => idea_refusal(refused),
            IdeaStartError::Chat(StartError::Busy | StartError::KeepsApp | StartError::NoRoom) => {
                Refusal::new(
                    "CREW_MEMBER_BUSY",
                    "the member is still working; try again in a moment",
                )
            }
            IdeaStartError::Chat(StartError::MemberGone) => {
                Refusal::unknown_member(idea.hire.member.as_str())
            }
            IdeaStartError::Chat(StartError::CannotAsk(refusal)) => Refusal::cannot_ask(&refusal),
            IdeaStartError::Chat(StartError::Unavailable(reason)) => {
                Refusal::new("CREW_CHAT_FAILED", reason)
            }
            IdeaStartError::Chat(StartError::Cancelled) => Refusal::stopped(),
            IdeaStartError::Chat(StartError::Paused) => {
                Refusal::new("CREW_CHAT_FAILED", "the member could not take the idea now")
            }
        })?;
    Ok(json!({ "chatId": chat }))
}

fn answer(
    payload: &Value,
    service: &AutomationService,
    crew: &CrewStore,
) -> Result<Value, Refusal> {
    let asked: AnswerPayload = parse(payload)?;
    let idea = known_idea(service, crew, &asked.idea_id)?;
    let idea = service
        .answer_idea(&idea.id, asked.answer)
        .map_err(idea_refusal)?;
    Ok(json!({ "idea": CrewIdea::from(idea) }))
}

fn unmute(
    payload: &Value,
    service: &AutomationService,
    crew: &CrewStore,
) -> Result<Value, Refusal> {
    let asked: TopicPayload = parse(payload)?;
    let hire = hired(crew, &on_crew(crew, &asked.member_id)?)?;
    service.unmute_topic(&hire, &asked.topic).map_err(refusal)?;
    member(service, crew, &hire)
}

#[cfg(test)]
#[path = "crew_initiative_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "crew_initiative_start_tests.rs"]
mod start_tests;
