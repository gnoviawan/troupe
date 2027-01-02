//! What the host offers for Codex chats (`capabilities._meta.troupeSessions`): forking a chat,
//! whole or up to a turn; going on in a fresh session when the agent stored nothing of the
//! chat; and the reasons a reopen is refused. Every path here starts from an input only such a
//! host sends, so other agents behave as before.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use troupe_protocol::ws::{
    ACP_MODEL_PROVIDER_MISMATCH, ACP_MODEL_PROVIDER_UNAVAILABLE, ACP_THREAD_ACTIVE_WRITER, ChatContinued, FRESH_SESSION_SUMMARY,
    ForkSessionReply,
};

use super::ensure::{Caller, EnsureOptions};
use super::history::OpenId;
use super::history_install::project_transcript;
use super::queries::opens_turn;
use super::host_error::HostError;
use super::session::RESUME_FAILED_PREFIX;
use super::splice::with_switch_marker;
use super::types::{ChatMessage, Object, SessionStatus};
use super::{Effect, State};

const SOURCE: &str = "acp.forkChat";
const FAILED: &str = "Could not fork this chat";

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ForkBook {
    seq: u64,
    /// The forks on their way.
    runs: BTreeMap<u64, Run>,
    /// Chats whose reopen met another model provider, with the error they show for it.
    mismatched: BTreeMap<String, String>,
    /// The agent config of each Codex chat that was reopened here.
    configs: BTreeMap<String, String>,
}

impl ForkBook {
    /// Nobody answers the forks on their way.
    pub(super) fn forget_runs(&mut self) {
        self.runs.clear();
    }
}

/// What the app's chat list knows of a chat, which this index may lack.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Listed {
    pub config_id: Option<String>,
    pub cwd: Option<String>,
    pub project_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
struct Run {
    session_id: String,
    after_turn: Option<String>,
}

/// What the host offers for an agent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ForkSupport {
    pub whole: bool,
    pub at_turn: bool,
}

fn offered(capabilities: &Value, what: &str) -> bool {
    capabilities.pointer("/_meta/troupeSessions").and_then(|o| o.get(what)) == Some(&Value::Bool(true))
}

fn support(capabilities: &Value) -> ForkSupport {
    let whole = offered(capabilities, "fork");
    ForkSupport { whole, at_turn: whole && offered(capabilities, "forkAtTurn") }
}

/// Whether the host explained why the chat cannot reopen. A `session/load` would fail alike.
pub(super) fn is_explained(error: &HostError) -> bool {
    matches!(
        error.code.as_deref(),
        Some(ACP_THREAD_ACTIVE_WRITER | ACP_MODEL_PROVIDER_MISMATCH | ACP_MODEL_PROVIDER_UNAVAILABLE)
    )
}

/// Whether an agent switch marker links a chat to the fresh session it went on in.
#[must_use]
pub fn is_fresh_start(marker: &Value) -> bool {
    marker.get("summaryText").and_then(Value::as_str) == Some(FRESH_SESSION_SUMMARY)
        && marker.get("fromConfigId") == marker.get("toConfigId")
}

/// The id the host knows the turn of message `at` by. None for a turn of an earlier session of
/// the conversation, or one the host has not named.
fn turn_of(messages: &[ChatMessage], at: usize) -> Option<String> {
    let message = messages.get(..=at)?.iter().rev().find(|m| opens_turn(m))?;
    let id = message.id.as_str();
    if id.starts_with("turn:") || id.starts_with("user:seq-") {
        return Some(id.to_owned());
    }
    // A live prompt the host gave no turn id.
    let seq = message.host_seq.filter(|_| message.id.starts_with("msg-"))?;
    Some(format!("user:seq-{}", crate::js_number(seq)))
}

fn failed(detail: impl Into<String>) -> Effect {
    Effect::Toast { level: "error".into(), message: FAILED.into(), detail: Some(detail.into()) }
}

impl State {
    fn capabilities_of(&self, agent_id: &str) -> Option<&Value> {
        self.agents.get(agent_id)?.get("capabilities").filter(|caps| !caps.is_null())
    }

    fn connected(&self, agent_id: &str) -> bool {
        self.agent_status.get(agent_id).and_then(Value::as_str) == Some("connected")
    }

    fn index_row(&self, session_id: &str) -> Option<&Object> {
        self.session_index.iter().find(|row| row.get("id").and_then(Value::as_str) == Some(session_id))
    }

    fn fork_field(&self, session_id: &str, key: &str) -> Option<String> {
        let read = |fields: &Object| fields.get(key).and_then(Value::as_str).filter(|v| !v.is_empty()).map(str::to_owned);
        self.sessions.get(session_id).and_then(|s| read(&s.rest)).or_else(|| self.index_row(session_id).and_then(read))
    }

    fn fork_agent(&self, session_id: &str) -> String {
        self.sessions.get(session_id).map(|s| s.agent_id.clone()).unwrap_or_default()
    }

    /// Whether a reopen on `agent_id` may continue the chat in a fresh session.
    #[must_use]
    pub fn may_continue_fresh(&self, agent_id: &str) -> bool {
        self.capabilities_of(agent_id).is_some_and(|caps| offered(caps, "codex"))
    }

    /// Whether `agent_id` can keep a one-shot session out of its history.
    #[must_use]
    pub fn keeps_one_shots_out(&self, agent_id: &str) -> bool {
        self.capabilities_of(agent_id).is_some_and(|caps| offered(caps, "ephemeral"))
    }

    /// How the chat can be forked. A chat whose agent is gone goes by another live agent of
    /// the same config.
    #[must_use]
    pub fn fork_support(&self, session_id: &str) -> ForkSupport {
        self.fork_support_listed(session_id, || None)
    }

    /// [`Self::fork_support`], with the config the app's chat list names.
    pub fn fork_support_listed(&self, session_id: &str, listed: impl FnOnce() -> Option<String>) -> ForkSupport {
        let agent = self.sessions.get(session_id).map_or("", |s| s.agent_id.as_str());
        let found = match self.capabilities_of(agent) {
            Some(caps) => support(caps),
            None => self.support_of_config(session_id, agent, listed),
        };
        if !found.whole
            || self.book.ephemeral_sessions.contains(session_id)
            || self.is_failed_launch(session_id)
            || self.fork_field(session_id, "kind").as_deref() == Some("crew")
        {
            return ForkSupport::default();
        }
        found
    }

    fn fork_config(&self, session_id: &str, agent: &str) -> Option<String> {
        self.chat_config_id(session_id, agent).or_else(|| self.book.forks.configs.get(session_id).cloned())
    }

    /// Keep the config of a Codex chat, for a fork after its agent is gone.
    pub(super) fn note_reopened_config(&mut self, session_id: &str, agent_id: &str, payload: &Value) {
        if self.may_continue_fresh(agent_id)
            && let Some(config) = super::history::text(&payload["metadata"], "agentConfigId")
        {
            self.book.forks.configs.insert(session_id.to_owned(), config);
        }
    }

    fn support_of_config(&self, session_id: &str, agent: &str, listed: impl FnOnce() -> Option<String>) -> ForkSupport {
        let live = || self.config_to_live_agent.iter().filter_map(|(key, live)| Some((key, support(self.capabilities_of(live.as_str()?)?))));
        if !live().any(|(_, found)| found.whole) {
            return ForkSupport::default();
        }
        let Some(config) = self.fork_config(session_id, agent).or_else(listed) else { return ForkSupport::default() };
        live()
            .find(|(key, _)| super::queries::config_id_from_reuse_key(key) == config)
            .map_or_else(ForkSupport::default, |(_, found)| found)
    }

    /// Whether a fork of the chat is on its way.
    #[must_use]
    pub fn is_forking(&self, session_id: &str) -> bool {
        self.book.forks.runs.values().any(|run| run.session_id == session_id)
    }

    /// Whether "Fork from here" is offered on the message at `index`: its turn is over and the
    /// host can find it.
    #[must_use]
    pub fn can_fork_at(&self, session_id: &str, index: usize) -> bool {
        let Some(messages) = self.messages.get(session_id) else { return false };
        if turn_of(messages, index).is_none() {
            return false;
        }
        let busy = self.sessions.get(session_id).is_some_and(|s| s.turn_busy());
        !busy || messages[index + 1..].iter().any(opens_turn)
    }

    /// [`Self::can_fork_at`] for a message id, where the chat can be forked at all.
    #[must_use]
    pub fn offers_fork_at(&self, session_id: &str, message_id: &str) -> bool {
        self.fork_support(session_id).at_turn
            && self.message_index(session_id, message_id).is_some_and(|at| self.can_fork_at(session_id, at))
    }

    fn message_index(&self, session_id: &str, message_id: &str) -> Option<usize> {
        self.messages.get(session_id)?.iter().rposition(|m| m.id == message_id)
    }

    /// Why the stopped chat cannot go on where it is, when a fork would continue it.
    #[must_use]
    pub fn provider_mismatch(&self, session_id: &str) -> Option<&str> {
        let shown = self.book.forks.mismatched.get(session_id)?;
        let session = self.sessions.get(session_id)?;
        let current = session.last_error.as_ref().and_then(Option::as_deref);
        (session.status == SessionStatus::Closed && current == Some(shown.as_str()) && self.fork_support(session_id).whole)
            .then(|| shown.strip_prefix(RESUME_FAILED_PREFIX).unwrap_or(shown))
    }

    /// A reopen failed for a reason the host explained.
    pub(super) fn note_explained_refusal(&mut self, session_id: &str, error: &HostError) {
        let shown = format!("{RESUME_FAILED_PREFIX}{}", error.message);
        if let Some(session) = self.sessions.get_mut(session_id) {
            session.last_error = Some(Some(shown.clone()));
        }
        if error.code.as_deref() == Some(ACP_MODEL_PROVIDER_MISMATCH) {
            self.book.forks.mismatched.insert(session_id.to_owned(), shown);
        } else {
            self.book.forks.mismatched.remove(session_id);
        }
    }

    /// Fork the chat, up to the turn of `message_id` or whole.
    pub(crate) fn fork_chat(&mut self, session_id: String, message_id: Option<String>, listed: Listed, fx: &mut Vec<Effect>) {
        if self.is_forking(&session_id) {
            return;
        }
        let after_turn = match message_id {
            None => None,
            Some(id) => {
                let turn = self.message_index(&session_id, &id).and_then(|at| turn_of(self.messages.get(&session_id)?, at));
                if turn.is_none() {
                    return fx.push(failed("This turn cannot be forked."));
                }
                turn
            }
        };
        self.book.forks.seq += 1;
        let id = self.book.forks.seq;
        fx.push(Effect::info(SOURCE, format!("Forking a chat (at a turn: {})", after_turn.is_some())));
        self.book.forks.runs.insert(id, Run { session_id: session_id.clone(), after_turn });
        let agent = self.fork_agent(&session_id);
        if self.connected(&agent) && self.capabilities_of(&agent).is_some() {
            return self.on_fork_agent(id, Ok(Some(agent)), fx);
        }
        let config = self.fork_config(&session_id, &agent).or(listed.config_id);
        let (Some(config), Some(cwd)) = (config, self.fork_field(&session_id, "cwd").or(listed.cwd))
        else {
            return self.fork_failed(id, "The agent of this chat is not known.".into(), fx);
        };
        let options = EnsureOptions {
            project_id: self.fork_field(&session_id, "projectId").or(listed.project_id),
            session_id: self.book.own_account_chats.contains(&session_id).then(|| session_id.clone()),
            ..EnsureOptions::default()
        };
        self.ensure_live_agent(&config, &cwd, options, Caller::Fork(id), fx);
    }

    fn fork_failed(&mut self, id: u64, why: String, fx: &mut Vec<Effect>) {
        if self.book.forks.runs.remove(&id).is_some() {
            fx.push(Effect::warn(SOURCE, format!("Forking a chat failed: {why}")));
            fx.push(failed(why));
        }
    }

    pub(crate) fn on_fork_agent(&mut self, id: u64, outcome: Result<Option<String>, HostError>, fx: &mut Vec<Effect>) {
        let Some(run) = self.book.forks.runs.get(&id).cloned() else { return };
        let agent_id = match outcome {
            Ok(Some(agent_id)) => agent_id,
            Ok(None) => return self.fork_failed(id, "Could not start the agent of this chat.".into(), fx),
            Err(error) => return self.fork_failed(id, error.message, fx),
        };
        if !self.capabilities_of(&agent_id).is_some_and(|caps| support(caps).whole) {
            return self.fork_failed(id, "This agent cannot fork chats.".into(), fx);
        }
        fx.push(Effect::ForkSession { agent_id, session_id: run.session_id, after_turn: run.after_turn, fork: id });
    }

    pub(crate) fn on_forked(&mut self, id: u64, outcome: Result<Value, String>, fx: &mut Vec<Effect>) {
        let reply = match outcome {
            Ok(reply) => serde_json::from_value::<ForkSessionReply>(reply)
                .map_err(|_| "The host did not confirm the fork. Look for it in the chat list.".to_owned()),
            Err(why) => Err(why),
        };
        let reply = match reply {
            Ok(reply) => reply,
            Err(why) => return self.fork_failed(id, why, fx),
        };
        let Some(run) = self.book.forks.runs.remove(&id) else { return };
        fx.push(Effect::info(SOURCE, "Forked a chat".into()));
        if reply.own_account {
            self.book.own_account_chats.insert(reply.session_id.clone());
        }
        fx.push(Effect::ChatForked {
            from: run.session_id,
            session_id: reply.session_id,
            session: reply.session,
            own_account: reply.own_account,
        });
    }

    /// The host answered a reopen with the session the chat goes on in. The open follows it as
    /// it follows an agent switch. False when the reply is an ordinary one.
    pub(super) fn follow_continuation(&mut self, open: OpenId, reply: &Value, fx: &mut Vec<Effect>) -> bool {
        let Some(next) = reply.get("continuedIn").and_then(|v| serde_json::from_value::<ChatContinued>(v.clone()).ok())
        else {
            return false;
        };
        let Some((session_id, payload)) = self.open_of(open).map(|o| (o.session_id.clone(), o.payload.clone())) else {
            return false;
        };
        let ChatContinued { new_session_id: target, config_id } = next;
        if target == session_id {
            return false;
        }
        fx.push(Effect::info(SOURCE, "The agent stored nothing of this chat; it goes on in a fresh session".into()));
        if let Some(session) = self.sessions.get_mut(&session_id) {
            session.replaying = Some(None);
        }
        if self.book.own_account_chats.contains(&session_id) {
            self.book.own_account_chats.insert(target.clone());
        }
        self.stamp_switch_continuation(&target, &session_id);
        let marker = json!({
            "fromConfigId": config_id, "toConfigId": config_id, "newSessionId": target, "summaryText": FRESH_SESSION_SUMMARY,
        });
        let band = project_transcript(self, &payload).unwrap_or_default();
        let (band, _) = with_switch_marker(band, &marker);
        self.redirect_continued(open, band, target, fx);
        true
    }

    /// The session the chat goes on in did not open. The next open tries again.
    pub(super) fn continuation_failed(&mut self, open: OpenId, error: &HostError, fx: &mut Vec<Effect>) {
        fx.push(Effect::warn(SOURCE, format!("The fresh session of a chat did not open: {}", error.message)));
        self.fail_open(open, error, fx);
    }
}
