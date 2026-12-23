//! What crew members suggest by themselves, as the crew sees it: whose looks
//! and ideas belong to a member who is on the crew now, the `initiative`
//! scope of the `crew` watch, and Start, the one way an idea becomes work.

use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::model::{CrewMember, CrewState, MemberId};
use super::post::{host_agent, start, StartError, Turn};
use super::store::{now_ms, CrewStore};
use super::turns::escape_troupe_tags;
use crate::acp::antigravity_accounts::GEMINI_HOME_ENV;
use crate::acp::antigravity_agent::ANTIGRAVITY_ACP_CONFIG_ID;
use crate::acp::claude_limit::CLAUDE_CONFIG_ID;
use crate::acp::codex_agent::{CODEX_ACP_CONFIG_ID, CODEX_HOME_ENV};
use crate::acp::config::AgentConfig;
use crate::acp::AcpManager;
use crate::automation::initiative::Hire;
use crate::automation::looks::{CrewIdea, MemberInitiative, Paused};
use crate::automation::service::{AutomationService, ServiceResult};
use crate::automation::store::IdeaRefusal;
use crate::web::prompt_turn::{complete_prompt_turn, TurnOrigin};
use crate::web::WsRelaySink;

/// The watch scope, next to `""`, `"requests"` and `"routines"`.
pub const INITIATIVE_SCOPE: &str = "initiative";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InitiativeView {
    pub members: Vec<MemberInitiative>,
    /// Newest first.
    pub ideas: Vec<CrewIdea>,
}

/// `member` as it was hired; `None` for an id no file could hold.
#[must_use]
pub fn hire(member: &CrewMember) -> Option<Hire> {
    Some(Hire {
        member: MemberId::parse(&member.id).ok()?,
        at: i64::try_from(member.created_at).ok()?,
    })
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
/// member order. Members who were let go are left out, whatever is left of
/// them.
pub fn view(
    service: &AutomationService,
    crew: &CrewState,
    only: Option<&MemberId>,
) -> ServiceResult<InitiativeView> {
    let mut members = Vec::new();
    let mut ideas = Vec::new();
    let hires = crew.members.iter().filter_map(hire);
    for hire in hires.filter(|hire| only.is_none_or(|only| *only == hire.member)) {
        members.push(member_view(service, crew, &hire)?);
        ideas.extend(service.member_ideas(&hire)?);
    }
    ideas.sort_by_key(|idea| std::cmp::Reverse(idea.created_at));
    Ok(InitiativeView { members, ideas })
}

/// The state and every delta of the `initiative` scope.
#[must_use]
pub fn watch_value(service: &AutomationService, crew: &CrewState) -> Value {
    let view = view(service, crew, None).unwrap_or_else(|error| {
        log::warn!("[crew-initiative] the watch could not read the ideas: {error}");
        InitiativeView {
            members: Vec::new(),
            ideas: Vec::new(),
        }
    });
    json!(view)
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

/// Sends the idea `id` to its member's home chat, with `text` when the person
/// edited it, and answers the chat once the member's agent accepted it. The
/// turn id is the idea's, so a start that is repeated after a crash finds the
/// turn that already ran. Goes on when the caller stops waiting.
pub async fn start_idea(
    host: IdeaHost,
    id: &str,
    text: Option<String>,
) -> Result<String, IdeaStartError> {
    let idea = host
        .service
        .claim_idea(id, text)
        .map_err(IdeaStartError::Refused)?;
    let started = tokio::spawn(async move {
        let text = idea_text(&idea.body.title, &idea.body.text);
        let turn = Turn {
            content: text.clone(),
            record: text,
            turn_id: format!("idea-{}", idea.id),
            origin: TurnOrigin::User,
            max_wait: host.busy_wait,
        };
        let member = &idea.hire.member;
        let never = CancellationToken::new();
        let started = start(
            &host.acp,
            &host.relay,
            &host.crew,
            member,
            &host_agent,
            turn,
            &never,
        )
        .await;
        let chat = started.as_ref().ok().map(|started| started.chat.0.clone());
        match host.service.end_start(&idea.id, chat) {
            // Not found: let go meanwhile, and its ideas with it.
            Ok(_) | Err(IdeaRefusal::NotFound) => {}
            Err(error) => log::error!(
                "[crew-initiative] the start of idea {} not stored: {error:?}",
                idea.id
            ),
        }
        let started = started?;
        if let Some(running) = started.running {
            let acp = Arc::clone(&host.acp);
            tokio::spawn(async move {
                if complete_prompt_turn(&acp, running).await.is_err() {
                    log::warn!("[crew-initiative] the turn of an idea failed");
                }
            });
        }
        log::info!("[crew-initiative] idea {} went to {member}", idea.id);
        Ok::<_, StartError>(started.chat.0)
    });
    started
        .await
        .unwrap_or(Err(StartError::Unavailable("start_failed")))
        .map_err(IdeaStartError::Chat)
}

/// The fullest plan window of the account `agent` runs on without a project,
/// in percent. `None` when nothing says: another agent, or one that brings a
/// login of its own.
pub async fn plan_used(acp: &AcpManager, agent: &AgentConfig) -> Option<f64> {
    let own_login = |name: &str| {
        agent
            .env
            .get(name)
            .is_some_and(|value| !value.trim().is_empty())
    };
    match agent.config_id.as_deref()? {
        CLAUDE_CONFIG_ID if !own_login("CLAUDE_CONFIG_DIR") => acp.claude_agent().plan_used().await,
        CODEX_ACP_CONFIG_ID if !own_login(CODEX_HOME_ENV) => acp.codex_agent().plan_used().await,
        ANTIGRAVITY_ACP_CONFIG_ID if !own_login(GEMINI_HOME_ENV) => {
            acp.antigravity_agent().plan_used()
        }
        _ => None,
    }
}
