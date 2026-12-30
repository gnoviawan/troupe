//! What crew members suggest by themselves, as the crew sees it: whose looks
//! and ideas belong to a member who is on the crew now, the `initiative`
//! scope of the `crew` watch, and the start of an idea, by a person here or by
//! the member itself in `super::act`.

use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;
use troupe_protocol::ws::{PromptOrigin, PromptOriginKind};

use super::model::{CrewMember, CrewState, MemberId};
use super::offers::{rule_offers, RuleOffer};
use super::place::Place;
use super::post::{host_agent, open, send, StartError, Turn};
use super::store::{now_ms, CrewStore};
use super::turns::escape_troupe_tags;
use crate::acp::antigravity_accounts::GEMINI_HOME_ENV;
use crate::acp::antigravity_agent::ANTIGRAVITY_ACP_CONFIG_ID;
use crate::acp::claude_limit::CLAUDE_CONFIG_ID;
use crate::acp::codex_agent::{CODEX_ACP_CONFIG_ID, CODEX_HOME_ENV};
use crate::acp::config::AgentConfig;
use crate::acp::session_persistence::{SessionPersistence, SessionPersistenceError};
use crate::acp::AcpManager;
use crate::automation::initiative::{Hire, Idea, Level, PlanReading, StartOutcome};
use crate::automation::looks::{CrewIdea, MemberInitiative, Paused};
use crate::automation::service::{AutomationService, ServiceResult};
use crate::automation::store::IdeaRefusal;
use crate::web::prompt_turn::{complete_prompt_turn, RunningPrompt, StillWanted, TurnOrigin};
use crate::web::WsRelaySink;

/// The watch scope, next to `""`, `"requests"` and `"routines"`.
pub const INITIATIVE_SCOPE: &str = "initiative";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InitiativeView {
    pub members: Vec<MemberInitiative>,
    /// Newest first.
    pub ideas: Vec<CrewIdea>,
    pub offers: Vec<RuleOffer>,
}

/// `member` as it was hired; `None` for an id no file could hold.
#[must_use]
pub fn hire(member: &CrewMember) -> Option<Hire> {
    Some(Hire {
        member: MemberId::parse(&member.id).ok()?,
        at: i64::try_from(member.created_at).ok()?,
    })
}

/// Every chat an idea of `whose` may have started in: its personal one, where
/// a person starts them and where all of them ran before ideas had a chat, and
/// those for what it begins by itself, also one that takes no new turn. None
/// when a later hire has the id.
pub(super) fn idea_chats(crew: &CrewState, whose: &Hire) -> Vec<String> {
    let member = crew.member(whose.member.as_str());
    let member = member.filter(|member| hire(member).as_ref() == Some(whose));
    let chats = member.map_or_else(Vec::new, |member| crew.chats_of(member));
    let ideas = chats
        .into_iter()
        .filter(|chat| matches!(chat.place, Place::Personal | Place::Initiative));
    ideas.map(|chat| chat.chat_id).collect()
}

/// Whether the host starts nothing for `member` now, and until when.
fn paused(crew: &CrewState, member: &CrewMember) -> Option<Paused> {
    if member.paused {
        return Some(Paused { until: None });
    }
    let until = crew.paused_until.filter(|until| *until > now_ms())?;
    Some(Paused {
        until: i64::try_from(until).ok(),
    })
}

/// The settings and looks of one member who is on the crew.
pub fn member_view(
    service: &AutomationService,
    crew: &CrewState,
    hire: &Hire,
) -> ServiceResult<MemberInitiative> {
    let paused = crew
        .member(hire.member.as_str())
        .and_then(|member| paused(crew, member));
    service.member_initiative(hire, paused)
}

/// What `only`, or everyone on the crew, looks at and suggests, in the crew's
/// member order, and the rules to offer for them. Members who were let go are
/// left out, whatever is left of them. An error means that nobody could be read.
pub fn view(
    service: &AutomationService,
    store: &CrewStore,
    only: Option<&MemberId>,
) -> ServiceResult<InitiativeView> {
    let crew = &store.state();
    let mut members = Vec::new();
    let mut ideas = Vec::new();
    let mut unread = None;
    let hires = crew.members.iter().filter_map(hire);
    for hire in hires.filter(|hire| only.is_none_or(|only| *only == hire.member)) {
        let read = member_view(service, crew, &hire)
            .and_then(|member| Ok((member, service.member_ideas(&hire)?)));
        match read {
            Ok((member, its)) => {
                members.push(member);
                ideas.extend(its);
            }
            Err(error) if only.is_some() => return Err(error),
            // One member that cannot be read hides no other.
            Err(error) => {
                log::warn!("[crew-initiative] {} is left out: {error}", hire.member);
                unread = Some(error);
            }
        }
    }
    if let Some(error) = unread.filter(|_| members.is_empty()) {
        return Err(error);
    }
    ideas.sort_by_key(|idea| std::cmp::Reverse(idea.created_at));
    Ok(InitiativeView {
        members,
        ideas,
        offers: rule_offers(store, only.map(MemberId::as_str)),
    })
}

/// The state and every delta of the `initiative` scope.
pub fn watch_value(service: &AutomationService, crew: &CrewStore) -> ServiceResult<Value> {
    Ok(json!(view(service, crew, None)?))
}

/// Stops the looks of every member who is paused now.
pub(super) fn stop_paused(service: &AutomationService, crew: &CrewState) {
    let paused = crew
        .members
        .iter()
        .filter(|member| paused(crew, member).is_some());
    for hire in paused.filter_map(hire) {
        if let Err(error) = service.stop_looks(&hire) {
            log::warn!(
                "[crew-initiative] the looks of {} not stopped: {error}",
                hire.member
            );
        }
    }
}

/// Which of `chats` holds the turn `turn_id`. The host records a turn when the
/// agent accepts it, so one that a crash cut short is found too. While one of
/// them cannot be read and no other has the turn, nobody can tell.
pub(crate) async fn find_turn(
    history: Option<Arc<SessionPersistence>>,
    chats: impl IntoIterator<Item = String>,
    turn_id: String,
) -> StartOutcome {
    let Some(history) = history else {
        return StartOutcome::NotSent;
    };
    let chats: Vec<String> = chats.into_iter().collect();
    let mut outcome = StartOutcome::NotSent;
    for chat in chats {
        match turn_in(&history, chat, &turn_id).await {
            found @ StartOutcome::Found(_) => return found,
            StartOutcome::Unknown => outcome = StartOutcome::Unknown,
            _ => {}
        }
    }
    outcome
}

async fn turn_in(history: &Arc<SessionPersistence>, chat: String, turn_id: &str) -> StartOutcome {
    match history.replay_after_async(chat.clone(), 0).await {
        Ok(records) => {
            let held = records
                .iter()
                .any(|record| record.type_ == "user_prompt" && record.payload["turnId"] == turn_id);
            if held {
                StartOutcome::Found(chat)
            } else {
                StartOutcome::NotSent
            }
        }
        Err(SessionPersistenceError::SessionNotFound) => StartOutcome::NotSent,
        Err(_) => {
            log::warn!("[crew-initiative] the chat of an unfinished start cannot be read");
            StartOutcome::Unknown
        }
    }
}

/// What the member gets, and the transcript shows, when a person starts an
/// idea. The first line is the marker clients draw.
#[must_use]
pub fn idea_text(title: &str, text: &str) -> String {
    format!(
        "Idea · {}\n\n{}",
        escape_troupe_tags(title),
        escape_troupe_tags(text)
    )
}

/// Why an idea did not start.
#[derive(Debug)]
pub enum IdeaStartError {
    Refused(IdeaRefusal),
    /// It waits again.
    Chat(StartError),
}

/// What a start reaches.
#[derive(Clone)]
pub struct IdeaHost {
    pub acp: Arc<AcpManager>,
    pub relay: Arc<WsRelaySink>,
    pub crew: Arc<CrewStore>,
    pub service: Arc<AutomationService>,
    /// How long a busy chat is tried again.
    pub busy_wait: Duration,
}

/// Whether an earlier start of `idea`, whose end nobody knows, got its turn
/// into one of the member's chats. A turn that was cut short is in the log
/// without its end, and the chat would take it again.
async fn earlier_start(host: &IdeaHost, idea: &Idea) -> StartOutcome {
    if idea.body.maybe_sent.is_none() {
        return StartOutcome::NotSent;
    }
    let chats = idea_chats(&host.crew.state(), &idea.hire);
    find_turn(host.acp.persistence(), chats, idea.turn_id()).await
}

/// Sends the claimed `idea` to its member and ends its start:
/// answers the chat and, unless that held the turn already, the turn that runs.
/// The turn id is the idea's, so a start that is repeated after a crash finds
/// the turn that already ran (see [`Idea::turn_id`]).
pub(crate) async fn send_idea(
    host: &IdeaHost,
    mut idea: Idea,
    origin: TurnOrigin,
) -> Result<(String, Option<RunningPrompt>), StartError> {
    let started = reach_chat(host, &mut idea, origin).await;
    let outcome = match &started {
        Ok((chat, Some(_))) => StartOutcome::Sent(chat.clone()),
        Ok((chat, None)) => StartOutcome::Found(chat.clone()),
        // Nothing else cancels it.
        Err(StartError::Cancelled) => StartOutcome::Stopped,
        Err(_) => StartOutcome::NotSent,
    };
    match host.service.end_start(&idea.id, outcome) {
        // Not found: let go meanwhile, and its ideas with it.
        Ok(_) | Err(IdeaRefusal::NotFound) => {}
        Err(error) => log::error!(
            "[crew-initiative] the start of idea {} not stored: {error:?}",
            idea.id
        ),
    }
    if started.is_ok() {
        log::info!(
            "[crew-initiative] idea {} went to {} ({origin:?})",
            idea.id,
            idea.hire.member
        );
    }
    started
}

/// Whether the member of `idea` may still act: a person can lower its level
/// while its chat gets ready.
fn still_acts(host: &IdeaHost, idea: &Idea) -> StillWanted {
    let (service, hire) = (host.service.clone(), idea.hire.clone());
    Arc::new(move || {
        let stored = service.engine().store().initiative(&hire);
        stored.is_ok_and(|stored| stored.settings.level == Level::Act)
    })
}

async fn reach_chat(
    host: &IdeaHost,
    idea: &mut Idea,
    origin: TurnOrigin,
) -> Result<(String, Option<RunningPrompt>), StartError> {
    match earlier_start(host, idea).await {
        StartOutcome::Found(chat) => return Ok((chat, None)),
        // Sending it could run it twice.
        StartOutcome::Unknown => return Err(StartError::Unavailable("chat_unavailable")),
        _ => {}
    }
    if origin == TurnOrigin::User && idea.body.by_member {
        *idea = host.service.take_over_start(&idea.id).map_err(|error| {
            log::error!(
                "[crew-initiative] idea {} not taken over: {error:?}",
                idea.id
            );
            StartError::Unavailable("start_failed")
        })?;
    }
    // What a person starts or takes over goes on where that person can answer.
    let place = match origin {
        TurnOrigin::User => Place::Personal,
        TurnOrigin::Host => Place::Initiative,
    };
    let text = idea_text(&idea.body.title, &idea.body.text);
    let turn = Turn {
        content: text.clone(),
        pictures: Vec::new(),
        record: text,
        turn_id: idea.turn_id(),
        origin,
        sent_for: Some(PromptOrigin {
            kind: PromptOriginKind::Idea,
            id: idea.id.clone(),
        }),
        said: None,
        max_wait: host.busy_wait,
        still_wanted: idea.body.by_member.then(|| still_acts(host, idea)),
        from_phone: None,
        on_taken: None,
    };
    let never = CancellationToken::new();
    let member = &idea.hire.member;
    let opened = open(
        &host.acp,
        &host.crew,
        member,
        &place,
        &host_agent,
        origin,
        None,
    )
    .await?;
    let started = send(
        &host.acp,
        &host.relay,
        &host.crew,
        member,
        opened,
        turn,
        &never,
    )
    .await?;
    Ok((started.chat.0, started.running))
}

/// Sends the idea `id` to its member's personal chat for a person, with `text`
/// when the person edited it, and answers the chat once the member's agent
/// accepted it. Goes on when the caller stops waiting.
pub async fn start_idea(
    host: IdeaHost,
    id: &str,
    text: Option<String>,
) -> Result<String, IdeaStartError> {
    let idea = host
        .service
        .claim_idea(id, text)
        .map_err(IdeaStartError::Refused)?;
    let service = Arc::clone(&host.service);
    let started = tokio::spawn(async move {
        let (chat, running) = send_idea(&host, idea, TurnOrigin::User).await?;
        if let Some(running) = running {
            let acp = Arc::clone(&host.acp);
            tokio::spawn(async move {
                if complete_prompt_turn(&acp, running).await.is_err() {
                    log::warn!("[crew-initiative] the turn of an idea failed");
                }
            });
        }
        Ok::<_, StartError>(chat)
    });
    let started = started.await.unwrap_or_else(|_| {
        // It panicked, and nothing else would end the start before a restart.
        if let Err(error) = service.end_start(id, StartOutcome::Unknown) {
            log::error!("[crew-initiative] the start of idea {id} not ended: {error:?}");
        }
        Err(StartError::Unavailable("start_failed"))
    });
    started.map_err(IdeaStartError::Chat)
}

/// The fullest plan window of the account `agent` runs on without a project,
/// with when it was read. `None` when nothing says: another agent, or one that
/// brings a login of its own.
pub async fn plan_used(acp: &AcpManager, agent: &AgentConfig) -> Option<PlanReading> {
    let own_login = |name: &str| {
        agent
            .env
            .get(name)
            .is_some_and(|value| !value.trim().is_empty())
    };
    let (percent, at) = match agent.config_id.as_deref()? {
        CLAUDE_CONFIG_ID if !own_login("CLAUDE_CONFIG_DIR") => acp.claude_agent().plan_used().await,
        CODEX_ACP_CONFIG_ID if !own_login(CODEX_HOME_ENV) => acp.codex_agent().plan_used().await,
        ANTIGRAVITY_ACP_CONFIG_ID if !own_login(GEMINI_HOME_ENV) => {
            acp.antigravity_agent().plan_used()
        }
        _ => None,
    }?;
    Some(PlanReading { percent, at })
}
