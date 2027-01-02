//! What a person chooses for a member counts in every chat of it from the next
//! turn on, also in one that is open.
//!
//! [`before_turn`] runs right before each turn in a member's chat, with the
//! turn claimed, so nothing changes in the middle of an answer:
//!
//! - **Apps.** An agent reads the apps of a session when it opens it. When the
//!   member has others now, the session is opened again with them before the
//!   turn; an agent that cannot do that in place is closed, and the turn is
//!   answered [`PromptTurnError::NotOwned`], as for any chat whose agent
//!   stopped, so that whoever sent it opens the chat again. While the agent
//!   still works on something it is left alone. The turn then waits if an app
//!   was taken away, and goes on if one was only added. In the personal chat it
//!   is a person who waits, and is told why.
//! - **Model and options.** Only what the member's record changed since the
//!   chat was given it ([`super::given`]). What a person picked in the chat
//!   stays until the member's own choice for that option changes afterwards.
//! - **Sign-in.** The one a person picks in the personal chat, which is where
//!   the page of a member picks it. The host moves a chat at its limit by
//!   itself; that says nothing about the others, so it is not noted.
//!
//! The mode is not decided here but in [`super::asking`], which runs after
//! this and sees every change made here. An option that decides when the agent
//! asks is only made stricter while the chat has to ask.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::given::{Given, SignIn};
use super::model::CrewMember;
use super::place::Place;
use super::rooms::model::RanOn;
use super::store::CrewStore;
use crate::acp::antigravity_agent::AntigravityLaunchAuth;
use crate::acp::approval_reach::{
    is_approval_option, is_mode_option, registry_id, surely_asks_more, value_text,
};
use crate::acp::claude_agent::ClaudeLaunchAuth;
use crate::acp::codex_agent::CodexLaunchAuth;
use crate::acp::config::{AgentId, SessionId};
use crate::acp::limit_runtime::{release, scrub};
use crate::acp::manager::{is_unanswered, AppsNow, ConfigOptionValue, NoAskRules};
use crate::acp::session_payload::SessionControls;
use crate::acp::worker_chats::Provider;
use crate::acp::AcpManager;
use crate::logging::redact_session_id;
use crate::web::agent_reaper::close_if_idle;
use crate::web::prompt_turn::{PromptTurnError, TurnOrigin};

/// How long an agent may take to change one option before the turn goes on
/// without it.
const SET_LIMIT: Duration = Duration::from_secs(10);

/// Gives `chat` what a person chose for its member since its last turn. Call it
/// with the turn claimed, before [`super::asking::before_turn`]. A chat that is
/// no member's costs one index lookup.
pub(crate) async fn before_turn(
    acp: &AcpManager,
    agent: &AgentId,
    chat: &SessionId,
    turn: Option<&str>,
    origin: TurnOrigin,
) -> Result<(), PromptTurnError> {
    let Some(store) = super::installed() else {
        return Ok(());
    };
    let Some(member) = store.member_working_in(&chat.0) else {
        return Ok(());
    };
    give_sign_in(acp, &store, &member, agent, chat).await?;
    give_apps(acp, &member, agent, chat, origin).await?;
    // A chat that runs on another AI has other models and options.
    let runs_on = acp.agent_config_id(agent);
    let runs_on = runs_on.as_deref().unwrap_or(&member.brain.agent_id);
    if registry_id(runs_on) == registry_id(&member.brain.agent_id) {
        let must_ask = store.asking_chat_reach(&chat.0).is_some()
            || super::rooms::turn_asks_for(&chat.0, turn, origin).is_some();
        give_options(acp, &store, &member, agent, chat, must_ask).await;
    }
    Ok(())
}

/// The record of `member` was saved: its chats are saved with its apps.
pub(crate) async fn member_changed(acp: &Arc<AcpManager>, store: &CrewStore, member: &CrewMember) {
    for chat in store.state().chats_of(member) {
        if !chat.ended {
            super::chat::save_member_apps(acp, member, &chat.chat_id).await;
            close_for_apps(acp, &chat.chat_id);
        }
    }
}

/// Closes the agents that `chat` would have to leave at its next turn for the
/// member's apps, if they do nothing. Then the chat opens again before anybody
/// waits for an answer. Call it also when a turn in `chat` ended.
pub(crate) fn close_for_apps(acp: &Arc<AcpManager>, chat: &str) {
    if !is_used(acp, chat) {
        return;
    }
    let chat = SessionId(chat.to_string());
    for agent in acp.agents_to_close_for_apps(&chat) {
        let (acp, chat) = (Arc::clone(acp), chat.clone());
        tokio::spawn(async move {
            // It may hold other chats, and this one no more.
            if acp.owns_session(&agent, chat.clone()).await != Ok(true) {
                return;
            }
            let chat = redact_session_id(&chat.0);
            if close_if_idle(&acp, &agent, Instant::now(), Duration::ZERO).await {
                log::info!("[crew-picks] closed the agent of chat {chat} for other apps");
            }
        });
    }
}

/// `chat` was just opened for `member`, with everything the member has.
pub(super) fn opened(
    store: &CrewStore,
    member: &CrewMember,
    place: &Place,
    chat: &SessionId,
    usual_model: Option<String>,
) {
    let mut given = Given::all_of(member);
    given.usual_model = usual_model;
    // It shares the sign-in of the personal chat, or is that one.
    if let Some(sign_in) = store.given.sign_in(member).filter(|_| !place.is_personal()) {
        given.sign_in = sign_in.number;
    }
    store.given.put(&chat.0, given);
}

/// Someone is about to pick a model, or a value for an option, in a chat.
pub(crate) enum Pick<'a> {
    Model(&'a str),
    Option(&'a str, &'a ConfigOptionValue),
}

/// What a person picked in a chat of a member. It is the chat's, also when the
/// member's record was changed before it: [`Self::note`] it once the agent took
/// it, and only a later change of the record is given to the chat.
pub(crate) struct PickedInChat {
    store: Arc<CrewStore>,
    chat: SessionId,
    /// `None` for the model.
    option: Option<String>,
}

impl PickedInChat {
    /// `None` when `chat` is no member's, or has the value already: a client
    /// sets what a chat had again when it opens it, and nobody picked that.
    pub(crate) async fn of(acp: &AcpManager, chat: &SessionId, pick: Pick<'_>) -> Option<Self> {
        let store = super::installed()?;
        store.member_working_in(&chat.0)?;
        let recorded = acp.controls_of(chat).await.ok().flatten();
        let (options, models) = recorded.map_or((None, None), |controls| {
            (controls.config_options, controls.models)
        });
        let options = options.as_ref().and_then(Value::as_array);
        let mut options = options.into_iter().flatten();
        let (option, has) = match pick {
            Pick::Model(model) => {
                let has = match options.find(|option| is_model_option(option)) {
                    Some(option) => option["currentValue"] == model,
                    // An agent may tell its models apart from its options.
                    None => models.is_some_and(|models| models["currentModelId"] == model),
                };
                (None, has)
            }
            Pick::Option(id, value) => {
                let option = options.find(|option| option["id"] == id);
                let has = option.is_some_and(|now| now["currentValue"] == value.to_json());
                let is_model = option.is_some_and(is_model_option);
                ((!is_model).then(|| id.to_string()), has)
            }
        };
        if has {
            return None;
        }
        Some(Self {
            store,
            chat: chat.clone(),
            option,
        })
    }

    pub(crate) fn note(self) {
        let Some(member) = self.store.member_working_in(&self.chat.0) else {
            return;
        };
        let mut given = given_to(&self.store, &member, &self.chat);
        let mut now = Given::all_of(&member);
        match self.option {
            None => given.model = now.model,
            Some(id) => {
                if let Some(value) = now.options.remove(&id) {
                    given.options.insert(id, value);
                }
            }
        }
        self.store.given.put(&self.chat.0, given);
    }
}

/// A person picked the sign-in `account` of `provider` in `chat`. In the
/// personal chat of a member that is the one for all its chats.
pub(crate) fn picked_sign_in(chat: &str, provider: Provider, account: Option<&str>) {
    let Some(store) = super::installed() else {
        return;
    };
    let member = store.member_working_in(chat);
    if let Some(member) = member.filter(|member| member.chat_id.as_deref() == Some(chat)) {
        let account = account.map(str::to_string);
        store.given.put_sign_in(&member, chat, provider, account);
    }
}

/// What `chat` runs on now: its AI, and the model when the agent says it. `None`
/// when `agent` is gone or nobody knows its AI.
pub(super) async fn runs_on(acp: &AcpManager, agent: &AgentId, chat: &SessionId) -> Option<RanOn> {
    let agent_id = acp.agent_config_id(agent)?;
    let controls = acp.controls_of(chat).await.ok().flatten();
    Some(RanOn {
        agent_id,
        model: controls.as_ref().and_then(model_now),
    })
}

fn model_now(controls: &SessionControls) -> Option<String> {
    let options = controls.config_options.as_ref().and_then(Value::as_array);
    let option = options.into_iter().flatten().find(|it| is_model_option(it));
    let model = match option {
        Some(option) => &option["currentValue"],
        // An agent may tell its models apart from its options.
        None => &controls.models.as_ref()?["currentModelId"],
    };
    model.as_str().map(str::to_string)
}

fn is_model_option(option: &Value) -> bool {
    option["category"] == "model"
}

/// Whether `option` can be set to `value`.
fn offers(option: &Value, value: &Value) -> bool {
    let values = option["options"].as_array();
    let Some(values) = values else {
        return value.is_boolean() && option["currentValue"].is_boolean();
    };
    values.iter().any(|offered| {
        let group = offered["options"].as_array();
        let mut group = group.into_iter().flatten();
        offered["value"] == *value || group.any(|offered| offered["value"] == *value)
    })
}

/// Whether an agent can open `chat` again: one nobody wrote in is gone with its
/// agent, and a new one takes its place when the member is opened.
pub(crate) fn is_used(acp: &AcpManager, chat: &str) -> bool {
    let recorded = acp.persistence().map(|history| history.metadata(chat));
    !matches!(recorded, Some(Ok(metadata)) if !super::chat::used(&metadata))
}

/// Whether nothing but the turn that is about to start needs `agent`.
async fn is_quiet(acp: &AcpManager, agent: &AgentId, chat: &SessionId) -> bool {
    let Ok(mut activity) = acp.agent_activity(agent).await else {
        return false;
    };
    activity.active_turns = activity.active_turns.saturating_sub(1);
    !activity.has_evidence() && !acp.is_host_moving(&chat.0)
}

/// The turn is tried again later.
fn busy(chat: &SessionId) -> PromptTurnError {
    PromptTurnError::Busy {
        session_id: chat.0.clone(),
        keeps_app: false,
    }
}

/// Takes `chat` off its agent. Whoever sent the turn opens it again.
async fn close(acp: &AcpManager, agent: &AgentId, chat: &SessionId) -> PromptTurnError {
    let Err(why) = release(acp, agent, chat, "crew-picks").await else {
        return PromptTurnError::NotOwned;
    };
    log::warn!(
        "[crew-picks] chat {} stays on its agent: {}",
        redact_session_id(&chat.0),
        scrub(&why, chat)
    );
    // Only the personal chat shows the reason to a person.
    if super::is_place_chat(&chat.0) {
        busy(chat)
    } else {
        PromptTurnError::Failed(why)
    }
}

/// Puts `chat` on the sign-in a person picked for `member` since.
async fn give_sign_in(
    acp: &AcpManager,
    store: &CrewStore,
    member: &CrewMember,
    agent: &AgentId,
    chat: &SessionId,
) -> Result<(), PromptTurnError> {
    let Some(picked) = store.given.sign_in(member) else {
        return Ok(());
    };
    let mut given = given_to(store, member, chat);
    if given.sign_in >= picked.number {
        return Ok(());
    }
    let launch = acp.agent_launch(agent);
    let Some(launch) = launch.filter(|launch| Provider::of(launch) == Some(picked.provider)) else {
        return Ok(());
    };
    let runs_on = match (&launch.claude, &launch.codex, &launch.antigravity) {
        (ClaudeLaunchAuth::Account(id), _, _) => id,
        (_, CodexLaunchAuth::Account(id), _) => id,
        (_, _, AntigravityLaunchAuth::Account(id)) => id,
        _ => return Ok(()),
    };
    let is_there = picked.account.as_ref() == Some(runs_on);
    let may_move = is_there || is_used(acp, &chat.0) && is_quiet(acp, agent, chat).await;
    if !may_move {
        return Ok(());
    }
    let mut moved = Ok(());
    if let Err(why) = set_sign_in(acp, chat, &picked).await {
        // One that is not there any more is not tried at every turn.
        log::warn!(
            "[crew-picks] chat {} of member {} keeps its sign-in: {}",
            redact_session_id(&chat.0),
            member.id,
            scrub(&why, chat)
        );
    } else if !is_there {
        log::info!(
            "[crew-picks] chat {} of member {} goes to the sign-in picked for the member",
            redact_session_id(&chat.0),
            member.id
        );
        let closed = close(acp, agent, chat).await;
        if !matches!(closed, PromptTurnError::NotOwned) {
            // The agent on the old one still has it, so the next turn tries again.
            return Err(closed);
        }
        moved = Err(closed);
    }
    // Last: a turn that is stopped halfway tries again.
    given.sign_in = picked.number;
    store.given.put(&chat.0, given);
    moved
}

async fn set_sign_in(acp: &AcpManager, chat: &SessionId, picked: &SignIn) -> Result<(), String> {
    if let Some(account) = &picked.account {
        picked.provider.pin(acp, "", &chat.0, account).await?;
        return Ok(());
    }
    match picked.provider {
        Provider::Claude => acp.claude_agent().forget_chat_account(&chat.0),
        Provider::Codex => acp.codex_agent().forget_chat_account(&chat.0),
        Provider::Antigravity => acp.antigravity_agent().forget_chat_account(&chat.0),
    }
    Ok(())
}

/// Has the agent of `chat` work with the apps `member` has now.
async fn give_apps(
    acp: &AcpManager,
    member: &CrewMember,
    agent: &AgentId,
    chat: &SessionId,
    origin: TurnOrigin,
) -> Result<(), PromptTurnError> {
    if acp.apps_now(agent, chat) == AppsNow::Same {
        return Ok(());
    }
    if acp.is_claude(agent) {
        match acp.reopen_with_member_apps(agent, chat).await {
            Ok(()) => return Ok(()),
            Err(NoAskRules::Reopening) => return Err(busy(chat)),
            Err(NoAskRules::Working(_) | NoAskRules::ActsUnasked(_)) => {}
            Err(NoAskRules::NotReopened(why)) => log::warn!(
                "[crew-picks] chat {} did not open again for other apps: {}",
                redact_session_id(&chat.0),
                scrub(&why, chat)
            ),
        }
    }
    // Without an app that was added it can still answer.
    let is_taken = acp.apps_now(agent, chat) == AppsNow::Taken;
    let is_used = is_used(acp, &chat.0);
    // Its turns are the queue's, which tries again, whoever wrote them.
    let is_place_chat = super::is_place_chat(&chat.0);
    let is_queued = origin == TurnOrigin::Host || is_place_chat;
    if (is_used || is_taken) && is_quiet(acp, agent, chat).await {
        log::info!(
            "[crew-picks] chat {} of member {} opens again for other apps",
            redact_session_id(&chat.0),
            member.id
        );
        let closed = close(acp, agent, chat).await;
        return Err(match closed {
            // The next try begins a new chat: this one is gone with its agent.
            PromptTurnError::NotOwned if !is_used && is_place_chat => busy(chat),
            closed if is_used || is_queued => closed,
            _ => PromptTurnError::Failed(format!(
                "The apps of {name} changed before the first message. Open {name} again, then \
                 send it.",
                name = member.name
            )),
        });
    }
    if !is_taken {
        return Ok(());
    }
    log::info!(
        "[crew-picks] chat {} of member {} still works, so it keeps an app that was taken away",
        redact_session_id(&chat.0),
        member.id
    );
    Err(if is_queued {
        PromptTurnError::Busy {
            session_id: chat.0.clone(),
            keeps_app: true,
        }
    } else {
        PromptTurnError::Failed(format!(
            "{} still does something in the background, so its apps can't change yet. Stop that, \
             or wait until it is done, then send again.",
            member.name
        ))
    })
}

/// What `chat` was given. One from before this was kept: the personal chat
/// stays as it is, since what a person picked there is not known, and another
/// one, where nobody picks, gets everything.
fn given_to(store: &CrewStore, member: &CrewMember, chat: &SessionId) -> Given {
    store.given.get(&chat.0).unwrap_or_else(|| {
        if member.chat_id.as_deref() == Some(chat.0.as_str()) {
            Given::all_of(member)
        } else {
            Given::default()
        }
    })
}

/// Sets the model and the options that were changed for `member` since `chat`
/// was given them.
async fn give_options(
    acp: &AcpManager,
    store: &CrewStore,
    member: &CrewMember,
    agent: &AgentId,
    chat: &SessionId,
    must_ask: bool,
) {
    let mut given = given_to(store, member, chat);
    let wanted = Given::all_of(member);
    if given.model == wanted.model && given.options == wanted.options {
        return;
    }
    let setter = Setter { acp, agent, chat };
    if given.model != wanted.model {
        let model = wanted.model.clone().or_else(|| given.usual_model.clone());
        let is_done = match model {
            Some(model) => setter.model(&model).await,
            None => true,
        };
        if is_done {
            given.model = wanted.model;
        }
    }
    // One that is not chosen for the member any more stays as it is.
    given
        .options
        .retain(|id, _| wanted.options.contains_key(id));
    for (id, value) in wanted.options {
        if given.options.get(&id) == Some(&value) {
            continue;
        }
        if must_ask && is_approval_option(&id) {
            let now = setter.option_now(&id).await;
            let now = now.map_or(Value::Null, |option| option["currentValue"].clone());
            if !surely_asks_more(&id, &json!(value), &now) {
                continue;
            }
        }
        if setter.option(&id, &value).await {
            given.options.insert(id, value);
        }
    }
    store.given.put(&chat.0, given);
}

/// Sets what a chat runs with.
struct Setter<'a> {
    acp: &'a AcpManager,
    agent: &'a AgentId,
    chat: &'a SessionId,
}

impl Setter<'_> {
    /// The options as the agent reports them; empty when it told none.
    async fn options_now(&self) -> Vec<Value> {
        let reported = self.acp.reported_controls(self.agent, self.chat.clone());
        let reported = reported.await.ok().flatten();
        let options = reported.and_then(|controls| controls.options);
        match options {
            Some(Value::Array(options)) => options,
            _ => Vec::new(),
        }
    }

    async fn option_now(&self, id: &str) -> Option<Value> {
        let options = self.options_now().await;
        options.into_iter().find(|option| option["id"] == id)
    }

    /// Answers whether the agent has `model` now, or refused it. The options it
    /// sets back with a new model get the value they had: the member's choice
    /// for them is the same.
    async fn model(&self, model: &str) -> bool {
        let before = self.options_now().await;
        let is_on_it = |option: &Value| is_model_option(option) && option["currentValue"] == model;
        if before.iter().any(is_on_it) {
            return true;
        }
        let set = self
            .acp
            .set_model(self.agent, self.chat.clone(), model.to_string());
        let set = async { set.await.map(|()| true) };
        if !self.is_done("model", set).await {
            return false;
        }
        for now in self.options_now().await {
            let id = now["id"].as_str().unwrap_or_default();
            if is_model_option(&now) || is_mode_option(&now) || is_approval_option(id) {
                continue;
            }
            let was = before.iter().find(|was| was["id"] == now["id"]);
            let was = was.map(|was| &was["currentValue"]);
            if let Some(was) = was.filter(|was| **was != now["currentValue"] && offers(&now, was)) {
                self.option(id, value_text(was)).await;
            }
        }
        true
    }

    /// The same for an option.
    async fn option(&self, id: &str, value: &str) -> bool {
        let now = self.option_now(id).await;
        let now = now.map_or(Value::Null, |option| option["currentValue"].clone());
        if value_text(&now) == value {
            return true;
        }
        let value = match (now.is_boolean(), value) {
            (true, "true") => ConfigOptionValue::Bool(true),
            (true, "false") => ConfigOptionValue::Bool(false),
            _ => ConfigOptionValue::Text(value.to_string()),
        };
        let set = self
            .acp
            .set_config_option(self.agent, self.chat.clone(), id.to_string(), value);
        self.is_done(id, async { set.await.map(|_| true) }).await
    }

    /// Whether `what` need not be tried again: the agent took it or refused it.
    async fn is_done(
        &self,
        what: &str,
        set: impl std::future::Future<Output = Result<bool, String>>,
    ) -> bool {
        let chat = redact_session_id(&self.chat.0);
        match tokio::time::timeout(SET_LIMIT, set).await {
            Ok(Ok(_)) => {
                log::info!("[crew-picks] chat {chat} got the member's {what}");
                true
            }
            Ok(Err(why)) => {
                let why = scrub(&why, self.chat);
                log::warn!("[crew-picks] chat {chat} did not take the member's {what}: {why}");
                !is_unanswered(&why)
            }
            Err(_) => {
                log::warn!("[crew-picks] the agent of chat {chat} did not answer about {what}");
                false
            }
        }
    }
}

#[cfg(test)]
#[path = "picks_tests.rs"]
mod picks_tests;
