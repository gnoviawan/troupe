//! The agent roster: an agent process registering, failing a turn, crashing
//! or going away, and the sign-in prompts it raises. Port of the event
//! handlers of `slices/agent.ts` and the error and rate-limit helpers they
//! call (`parseAcpErrorDetail`, `describeProviderFailure`, `rate-limit.ts`).

use std::collections::BTreeSet;

use serde::Deserialize;
use serde_json::{Value, json};

use super::turn::finalize_streaming;
use super::types::{Object, SessionStatus, Usage};
use super::{Effect, Env, State, js};
use crate::crew_circles::Circles;

/// JSON-RPC `code` of an agent that wants the user to sign in.
pub(crate) const AUTH_REQUIRED_RPC_CODE: f64 = -32000.0;
/// The early browser-open buffer holds this many agents.
const MAX_EARLY_BROWSER_OPENS: usize = 32;

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSpawnedEvent {
    pub agent_id: String,
    #[serde(default)]
    pub capabilities: Option<Value>,
    #[serde(default)]
    pub auth_methods: Option<Value>,
    #[serde(default)]
    pub host_auth_ready: Option<Value>,
}

/// `agent_error` and `agent_crashed`: the session is absent when the
/// failure is the whole process's.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentFailureEvent {
    pub agent_id: String,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub code: Option<Value>,
    #[serde(default)]
    pub data: Option<Value>,
    #[serde(default)]
    pub provider_code: Option<Value>,
    /// How often the same step gave the same answer, when that is why.
    #[serde(default)]
    pub times: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentDisconnectedEvent {
    pub agent_id: String,
    #[serde(default)]
    pub reason: String,
}

/// The payloads below arrive unchecked; the handlers guard each field.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserOpenRequestEvent {
    #[serde(default)]
    pub agent_id: Value,
    #[serde(default)]
    pub url: Value,
    /// The agent opened `url` itself (Windows stderr sign-in links).
    #[serde(default)]
    pub agent_opened: Value,
    /// The page shows an authorization code the user pastes back.
    #[serde(default)]
    pub paste_code: Value,
    #[serde(default)]
    pub agent_name: Value,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSignInRequestEvent {
    #[serde(default)]
    pub agent_id: Value,
    #[serde(default)]
    pub request_id: Value,
    #[serde(default)]
    pub url: Value,
    #[serde(default)]
    pub message: Value,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSignInResolvedEvent {
    pub agent_id: String,
    pub request_id: String,
}

/// `parseAcpErrorDetail`: an integer `code`, a non-null `data`, a known
/// provider failure code.
struct ErrorDetail {
    code: Option<f64>,
    data: Option<Value>,
    provider: Option<&'static str>,
}

const PROVIDER_FAILURES: [(&str, &str); 3] = [
    (
        "provider_quota_exceeded",
        "The provider's usage limit was reached. Wait for it to reset or check your plan, then try again.",
    ),
    (
        "provider_session_limit",
        "The provider's session limit was reached. Wait for it to reset, then try again.",
    ),
    (
        "provider_request_rejected",
        "The provider rejected the request. Check the model and account settings, then try again.",
    ),
];

/// `describeProviderFailure` for a known provider code, else `None`.
pub(crate) fn describe_provider_failure(provider: Option<&str>, own: &str) -> Option<String> {
    let (code, plain) = PROVIDER_FAILURES
        .iter()
        .find(|(code, _)| Some(*code) == provider)?;
    let trimmed = own.trim();
    Some(if trimmed.is_empty() || trimmed == *code {
        (*plain).to_owned()
    } else {
        format!("{plain} ({trimmed})")
    })
}

impl ErrorDetail {
    fn of(event: &AgentFailureEvent) -> Self {
        let code = js::finite(event.code.as_ref()).filter(|code| code.fract() == 0.0);
        let circles = Circles::of(&json!({"providerCode": event.provider_code, "times": event.times}));
        let data = circles.map(Circles::data).or_else(|| event.data.clone().filter(|data| !data.is_null()));
        let provider = event.provider_code.as_ref().and_then(Value::as_str);
        let provider = PROVIDER_FAILURES
            .iter()
            .map(|(code, _)| *code)
            .find(|code| Some(*code) == provider);
        Self {
            code,
            data,
            provider,
        }
    }

    /// `describeProviderFailure` when the provider named one, else `own`;
    /// `None` (`undefined`) for a failure without a message.
    fn describe(&self, own: Option<&str>) -> Option<Option<String>> {
        let own = own?;
        let Some((code, plain)) = PROVIDER_FAILURES
            .iter()
            .find(|(code, _)| Some(*code) == self.provider)
        else {
            return Some(Some(own.to_owned()));
        };
        let trimmed = own.trim();
        Some(Some(if trimmed.is_empty() || trimmed == *code {
            (*plain).to_owned()
        } else {
            format!("{plain} ({trimmed})")
        }))
    }

    /// `isAdapterPlanLimit`: a Codex plan or rate limit.
    /// `isAdapterPlanLimit`: an adapter's plan-limit error for the chat's
    /// agent config. An Antigravity limit counts only for an Antigravity
    /// chat, and an Antigravity chat counts only that limit.
    fn plan_limit(&self, config_id: Option<&str>) -> bool {
        let Some(Value::Object(data)) = &self.data else {
            return false;
        };
        if config_id == Some(ANTIGRAVITY_AGENT_CONFIG_ID) {
            return antigravity_plan_limit(data);
        }
        if data.get("agent").and_then(Value::as_str) == Some(ANTIGRAVITY_ERROR_AGENT) {
            return false;
        }
        let kind = data.get("errorKind").and_then(Value::as_str);
        let info = data.get("codexErrorInfo").and_then(Value::as_str);
        matches!(kind, Some("rate_limited" | "quota_exhausted"))
            || matches!(info, Some("usageLimitExceeded" | "rateLimitExceeded"))
            || super::claude_limit::names_limit(data)
    }
}

const ANTIGRAVITY_AGENT_CONFIG_ID: &str = "acp-registry:antigravity-acp";
const ANTIGRAVITY_ERROR_AGENT: &str = "antigravity";

fn antigravity_plan_limit(data: &Object) -> bool {
    data.get("agent").and_then(Value::as_str) == Some(ANTIGRAVITY_ERROR_AGENT)
        && data.get("errorKind").and_then(Value::as_str) == Some("quota_exhausted")
}

/// `errorResetSeconds`: the Unix seconds of an Antigravity plan limit's
/// `resetsAt` (epoch ms).
fn error_reset_seconds(data: Option<&Value>) -> Value {
    let Some(Value::Object(data)) = data else {
        return Value::Null;
    };
    if !antigravity_plan_limit(data) {
        return Value::Null;
    }
    match js::finite(data.get("resetsAt")) {
        Some(at) if at > 0.0 => json!((at / 1000.0).floor()),
        _ => Value::Null,
    }
}

/// `rejectedRateLimit`.
fn rejected_rate_limit(message: &str, data: Option<&Value>) -> Value {
    let lower = message.to_lowercase();
    let kind = if lower.contains("5-hour") {
        json!("five_hour")
    } else if lower.contains("weekly") {
        json!("seven_day")
    } else {
        Value::Null
    };
    json!({
        "status": "rejected",
        "resetsAt": error_reset_seconds(data),
        "kind": kind,
        "percent": null,
        "overageInUse": false,
    })
}

/// `/^https?:\/\//i`, or only `https` when `secure`.
fn web_url(value: &Value, secure: bool) -> Option<&str> {
    let url = value.as_str()?;
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    (lower.starts_with("https://") || (!secure && lower.starts_with("http://"))).then_some(url)
}

impl State {
    /// `sessionAgentConfigId`: the chat's agent config, from the live reuse
    /// keys first, then the chat index.
    fn session_agent_config_id(&self, session_id: &str) -> Option<String> {
        let agent_id = self
            .sessions
            .get(session_id)
            .map(|session| session.agent_id.as_str())
            .filter(|id| !id.is_empty());
        if let Some(agent_id) = agent_id {
            let key = self
                .config_to_live_agent
                .iter()
                .find(|(_, id)| id.as_str() == Some(agent_id));
            if let Some((key, _)) = key {
                return key.split('\0').next().map(str::to_owned);
            }
        }
        let entry = self
            .session_index
            .iter()
            .find(|entry| entry.get("id").and_then(Value::as_str) == Some(session_id))?;
        entry
            .get("agentConfigId")
            .and_then(Value::as_str)
            .map(str::to_owned)
    }

    pub(crate) fn on_agent_spawned(&mut self, event: AgentSpawnedEvent) {
        let id = event.agent_id;
        let existing = self.agents.get(&id);
        let kept = |key: &str, fallback: Option<Value>| {
            existing
                .and_then(|agent| agent.get(key))
                .filter(|value| !value.is_null())
                .cloned()
                .or(fallback.filter(|value| !value.is_null()))
        };
        let mut agent = Object::new();
        agent.insert("id".into(), json!(id));
        if let Some(capabilities) = kept("capabilities", event.capabilities) {
            agent.insert("capabilities".into(), capabilities);
        }
        let methods = kept("authMethods", event.auth_methods).unwrap_or_else(|| json!([]));
        agent.insert("authMethods".into(), methods);
        if let Some(ready) = kept("hostAuthReady", event.host_auth_ready) {
            agent.insert("hostAuthReady".into(), ready);
        }
        self.agents.insert(id.clone(), Value::Object(agent));
        self.agent_status.insert(id.clone(), json!("connected"));
        if let Some(early) = self.take_early_browser_open(&id) {
            self.pending_sign_in.insert(id, browser_prompt(&early));
        }
    }

    /// `endPromptTrackingForAgentFailure`: the named session, or every live
    /// one of the agent when it names none or a closed one, stops tracking
    /// its prompt turn.
    fn end_prompt_tracking(&mut self, agent_id: &str, session_id: Option<&str>) {
        let mut ended: BTreeSet<String> = session_id.map(str::to_owned).into_iter().collect();
        let named = session_id.and_then(|id| self.sessions.get(id));
        if named.is_none_or(|session| session.status == SessionStatus::Closed) {
            ended.extend(
                self.sessions
                    .values()
                    .filter(|s| s.agent_id == agent_id && s.status != SessionStatus::Closed)
                    .map(|s| s.id.clone()),
            );
        }
        for id in ended {
            self.forget_prompt_turn(&id);
            self.set_other_turn(&id, None);
        }
    }

    fn persist_if_indexed(&self, session_id: Option<&str>, fx: &mut Vec<Effect>) {
        if let Some(id) = session_id
            && self.sessions.contains_key(id)
            && self.indexed(id)
        {
            fx.push(Effect::PersistSession {
                session_id: id.to_owned(),
            });
        }
    }

    /// Mark the agent's live sessions failed: `lastError`, the turn closed,
    /// and `error` status when `dead`.
    fn fail_live_sessions(
        &mut self,
        agent_id: &str,
        message: Option<&str>,
        detail: &ErrorDetail,
        dead: bool,
    ) {
        for session in self.sessions.values_mut() {
            if session.agent_id != agent_id || session.status == SessionStatus::Closed {
                continue;
            }
            if dead {
                session.status = SessionStatus::Error;
            }
            session.last_error = message.map(|message| Some(message.to_owned()));
            session.last_error_code = Some(detail.code);
            session.last_error_data = detail.data.clone().map(Some);
            session.active_turn = false;
            session.open_turn_id = None;
        }
    }

    /// `_onAgentError`: a turn failed. The chat stays live.
    pub(crate) fn on_agent_error(
        &mut self,
        event: AgentFailureEvent,
        env: &mut Env<'_>,
        fx: &mut Vec<Effect>,
    ) {
        let session_id = event.session_id.as_deref().filter(|id| !id.is_empty());
        if self.collector_failed(session_id, &event, "The ACP agent reported an error") {
            return;
        }
        self.note_failing(&event.agent_id, session_id);
        // The host runs one turn at a time. Where another device's ran, that one failed, and a
        // prompt of this client that is still on its way keeps the chat busy.
        let sent_here = session_id.is_some_and(|id| self.book.reconcile.others.contains_key(id) && self.book.active_wire_turns.contains_key(id));
        match session_id {
            Some(id) if sent_here => self.set_other_turn(id, None),
            _ => self.end_prompt_tracking(&event.agent_id, session_id),
        }
        let detail = ErrorDetail::of(&event);
        let Some(id) = session_id else {
            self.agent_status
                .insert(event.agent_id.clone(), json!("error"));
            self.fail_live_sessions(&event.agent_id, event.message.as_deref(), &detail, false);
            return;
        };
        let config_id = self.session_agent_config_id(id);
        let Some(session) = self
            .sessions
            .get_mut(id)
            .filter(|s| s.status != SessionStatus::Closed)
        else {
            self.persist_if_indexed(Some(id), fx);
            return;
        };
        if detail.code == Some(AUTH_REQUIRED_RPC_CODE) {
            self.agent_status
                .insert(event.agent_id.clone(), json!("error"));
        }
        if (detail.provider == Some("provider_quota_exceeded")
            || detail.plan_limit(config_id.as_deref()))
            && session.agent_id == event.agent_id
        {
            let usage = self.session_usage.entry(id.to_owned()).or_insert(Usage {
                used: 0.0,
                size: 0.0,
                baseline_used: 0.0,
                cost: None,
                rate_limit: None,
                updated_at: None,
                source: "reported".into(),
                per_turn: false,
                stale: false,
            });
            let mut fallback = rejected_rate_limit(
                event.message.as_deref().unwrap_or_default(),
                detail.data.as_ref(),
            );
            crate::settings::codex_limits::carry_quota_error(&mut fallback, detail.code, detail.data.as_ref());
            usage.rate_limit = Some(super::claude_limit::after_error(
                usage.rate_limit.as_ref(),
                fallback,
                detail.data.as_ref(),
                config_id.as_deref(),
                env.now,
            ));
            usage.updated_at = Some(env.now);
        }
        session.last_error = detail.describe(event.message.as_deref());
        session.last_error_code = Some(detail.code);
        session.last_error_data = detail.data.clone().map(Some);
        if !sent_here {
            session.active_turn = false;
            session.open_turn_id = None;
        }
        finalize_streaming(self.messages.get_mut(id));
        self.persist_if_indexed(Some(id), fx);
    }

    /// `_onAgentCrashed`: the process died; its chats reopen onto a new one.
    pub(crate) fn on_agent_crashed(
        &mut self,
        event: AgentFailureEvent,
        env: &mut Env<'_>,
        fx: &mut Vec<Effect>,
    ) {
        let agent_id = event.agent_id.as_str();
        let session_id = event.session_id.as_deref().filter(|id| !id.is_empty());
        if self.collector_failed(session_id, &event, "The ACP agent crashed") {
            return;
        }
        self.note_failing(agent_id, session_id);
        self.end_prompt_tracking(agent_id, session_id);
        let detail = ErrorDetail::of(&event);
        self.agent_status
            .insert(agent_id.to_owned(), json!("error"));
        self.drop_agent_launch_state(agent_id);
        let named = session_id.filter(|id| {
            self.sessions
                .get(*id)
                .is_some_and(|s| s.status != SessionStatus::Closed)
        });
        if let Some(id) = named {
            let session = self.sessions.get_mut(id).expect("checked above");
            session.status = SessionStatus::Error;
            session.last_error = detail.describe(event.message.as_deref());
            session.last_error_code = Some(detail.code);
            session.last_error_data = detail.data.clone().map(Some);
            session.active_turn = false;
            session.open_turn_id = None;
            finalize_streaming(self.messages.get_mut(id));
        } else {
            self.fail_live_sessions(agent_id, event.message.as_deref(), &detail, true);
        }
        let mut crashed = self.agent_session_ids(agent_id);
        if let Some(id) = session_id
            && !crashed.iter().any(|known| known == id)
        {
            crashed.push(id.to_owned());
        }
        self.cancel_running_subagents(&crashed, env.now, fx);
        self.persist_if_indexed(session_id, fx);
    }

    /// `_onAgentDisconnected`: a kill, reap or close drops the agent like a
    /// local kill; a crash keeps its `error` status for a manual restart.
    pub(crate) fn on_agent_disconnected(
        &mut self,
        event: AgentDisconnectedEvent,
        env: &mut Env<'_>,
        fx: &mut Vec<Effect>,
    ) {
        let agent_id = event.agent_id.as_str();
        self.note_history_owner_disconnected(agent_id);
        for session_id in self.oneshot_sessions_of(agent_id) {
            let gone = Err("Error: The ACP agent disconnected".to_owned());
            self.settle_collector(&session_id, gone);
        }
        self.forget_agent_auth(agent_id);
        let gone = self.agent_session_ids(agent_id);
        if event.reason == "crashed" {
            self.agent_status
                .insert(agent_id.to_owned(), json!("error"));
        } else {
            self.agent_status.remove(agent_id);
            self.agents.remove(agent_id);
            self.config_to_live_agent
                .retain(|_, live| live.as_str() != Some(agent_id));
        }
        self.drop_agent_launch_state(agent_id);
        let mut retired = Vec::new();
        let mut emptied = Vec::new();
        // A one-shot's temporary session, or a warm one with no transcript,
        // goes, transcript and all; a warm one that held a chat stays.
        let dropped: Vec<String> = self
            .sessions
            .values()
            .filter(|s| s.agent_id == agent_id && s.status != SessionStatus::Closed)
            .filter(|s| {
                self.is_oneshot_session(&s.id)
                    || (self.book.ephemeral_sessions.contains(&s.id)
                        && self.messages.get(&s.id).is_none_or(Vec::is_empty))
            })
            .map(|s| s.id.clone())
            .collect();
        for id in &dropped {
            self.sessions.remove(id);
            emptied.push(id.clone());
        }
        let gone_ephemeral: Vec<String> = self
            .sessions
            .values()
            .filter(|s| s.agent_id == agent_id && s.status != SessionStatus::Closed)
            .map(|s| s.id.clone())
            .collect();
        for id in gone_ephemeral.iter().chain(&dropped) {
            self.book.ephemeral_sessions.remove(id);
        }
        for (id, session) in &mut self.sessions {
            if session.agent_id != agent_id || session.status == SessionStatus::Closed {
                continue;
            }
            if session.status != SessionStatus::Error {
                session.status = SessionStatus::Closed;
                session.active_turn = false;
                session.open_turn_id = None;
                session.replaying = Some(None);
                session.rest.insert("switching".into(), Value::Null);
            }
            retired.push(id.clone());
            if self.messages.get(id).is_none_or(Vec::is_empty) {
                emptied.push(id.clone());
            }
        }
        let prefix = format!("{agent_id}\0");
        self.discovered_sessions
            .retain(|key, _| !key.starts_with(&prefix));
        self.pending_permissions
            .retain(|_, p| p.agent_id != agent_id);
        self.pending_questions.retain(|_, p| p.agent_id != agent_id);
        self.pending_elicitations
            .retain(|_, p| p.agent_id != agent_id);
        self.clear_pending_sign_in(agent_id);
        self.cancel_running_subagents(&gone, env.now, fx);
        for id in retired {
            fx.push(Effect::PersistSession { session_id: id });
        }
        for id in emptied {
            fx.push(Effect::DropSessionTranscript { session_id: id });
        }
    }

    /// A one-shot's session failed: its collector takes the error, and
    /// nothing else happens to the chat.
    fn collector_failed(
        &mut self,
        session_id: Option<&str>,
        event: &AgentFailureEvent,
        fallback: &str,
    ) -> bool {
        let Some(session_id) = session_id else {
            return false;
        };
        let message = event
            .message
            .as_deref()
            .filter(|message| !message.is_empty())
            .unwrap_or(fallback);
        self.settle_collector(session_id, Err(format!("Error: {message}")))
    }

    /// The agent's sessions, closed ones included.
    fn agent_session_ids(&self, agent_id: &str) -> Vec<String> {
        self.sessions
            .values()
            .filter(|s| s.agent_id == agent_id)
            .map(|s| s.id.clone())
            .collect()
    }

    /// A gone process can land no launch and fill no warm slot.
    fn drop_agent_launch_state(&mut self, agent_id: &str) {
        let owned = |id: &String| {
            self.sessions
                .get(id)
                .is_some_and(|s| s.agent_id == agent_id)
        };
        let launching: Vec<String> = self
            .launching_session_ids
            .keys()
            .filter(|id| owned(id))
            .cloned()
            .collect();
        let prepared: Vec<String> = self
            .prepared_sessions
            .iter()
            .filter(|(_, id)| owned(id))
            .map(|(key, _)| key.clone())
            .collect();
        for id in launching {
            self.launching_session_ids.remove(&id);
        }
        for key in prepared {
            self.prepared_sessions.remove(&key);
        }
    }

    /// `_onBrowserOpenRequest`: the host's browser-open shim caught the URL
    /// an agent tried to open. One for an agent not registered yet waits in
    /// a bounded buffer for its `agent_spawned`.
    pub(crate) fn on_browser_open_request(
        &mut self,
        event: BrowserOpenRequestEvent,
        fx: &mut Vec<Effect>,
    ) {
        let Some(agent_id) = event.agent_id.as_str().filter(|id| !id.is_empty()) else {
            return;
        };
        let Some(url) = web_url(&event.url, false) else {
            return;
        };
        let agent_opened = event.agent_opened == Value::Bool(true);
        // Without bidi or zero-width marks, so the dialog title cannot pose as another agent.
        let agent_name = event
            .agent_name
            .as_str()
            .map(super::asking::shown)
            .filter(|name| !name.is_empty());
        let capture = EarlyBrowserOpen {
            url: url.to_owned(),
            agent_opened,
            paste_code: event.paste_code == Value::Bool(true),
            agent_name,
        };
        if !self.agents.contains_key(agent_id) {
            let early = &mut self.book.early_browser_opens;
            while early.len() >= MAX_EARLY_BROWSER_OPENS {
                let Some((oldest, _)) = early.pop_front() else {
                    break;
                };
                fx.push(Effect::warn(
                    "acp-store:_onBrowserOpenRequest",
                    format!(
                        "[acp] early browser-open buffer evicted oldest entry (agentId={oldest}, size={})",
                        early.len()
                    ),
                ));
            }
            match early.iter_mut().find(|(id, _)| id == agent_id) {
                Some(entry) => entry.1 = capture,
                None => early.push_back((agent_id.to_owned(), capture)),
            }
            fx.push(Effect::info(
                "acp-store:_onBrowserOpenRequest",
                format!(
                    "[acp] browser-open request buffered pending agent registration (agentId={agent_id})"
                ),
            ));
            return;
        }
        // Only the first capture of the agent's own sign-in flight may open
        // by itself. A later, different capture in the same flight revokes
        // it, and a capture outside a flight waits for a click. A URL the
        // agent already opened itself is never auto-opened again.
        let flight = self.current_auth_flight(agent_id);
        let first = !agent_opened
            && flight.is_some()
            && self.book.auto_open_granted.get(agent_id) != flight.as_ref();
        match flight {
            Some(flight) if first => {
                self.book
                    .auto_open_granted
                    .insert(agent_id.to_owned(), flight);
                self.auto_open_browser_url
                    .insert(agent_id.to_owned(), json!(url));
            }
            _ => {
                if flight.is_none() {
                    self.book.auto_open_granted.remove(agent_id);
                }
                if agent_opened
                    || self
                        .auto_open_browser_url
                        .get(agent_id)
                        .and_then(Value::as_str)
                        != Some(url)
                {
                    self.auto_open_browser_url.remove(agent_id);
                }
            }
        }
        self.pending_sign_in
            .insert(agent_id.to_owned(), browser_prompt(&capture));
    }

    /// `_onAgentSignInRequest`: the agent asks the user to sign in at an
    /// `https` page.
    pub(crate) fn on_agent_sign_in_request(
        &mut self,
        event: AgentSignInRequestEvent,
        fx: &mut Vec<Effect>,
    ) {
        let Some(agent_id) = event
            .agent_id
            .as_str()
            .filter(|id| self.agents.contains_key(*id))
        else {
            return;
        };
        let (Some(request_id), Some(message)) = (event.request_id.as_str(), event.message.as_str())
        else {
            return;
        };
        let Some(url) = web_url(&event.url, true) else {
            return;
        };
        fx.push(Effect::info(
            "acp-store:_onAgentSignInRequest",
            format!("[acp] sign-in prompt received (agentId={agent_id}, requestId={request_id})"),
        ));
        self.pending_sign_in.insert(
            agent_id.to_owned(),
            json!({ "kind": "elicitation", "requestId": request_id, "url": url, "message": message }),
        );
    }

    pub(crate) fn on_agent_sign_in_resolved(&mut self, event: AgentSignInResolvedEvent) {
        let prompt = self.pending_sign_in.get(&event.agent_id);
        let elicitation = prompt.and_then(|p| p.get("kind")) == Some(&json!("elicitation"));
        let same = prompt.and_then(|p| p.get("requestId")) == Some(&json!(event.request_id));
        if elicitation && same {
            self.clear_pending_sign_in(&event.agent_id);
        }
    }

    fn take_early_browser_open(&mut self, agent_id: &str) -> Option<EarlyBrowserOpen> {
        let early = &mut self.book.early_browser_opens;
        let index = early.iter().position(|(id, _)| id == agent_id)?;
        early.remove(index).map(|(_, capture)| capture)
    }

    /// `BrowserAuthDialogHost`'s `agentNames`: the configured name of the config that runs
    /// `agent_id`, or "Factory Droid" for that inline-key agent before its config is saved.
    pub fn agent_display_name(&self, agent_id: &str) -> Option<String> {
        self.config_to_live_agent
            .iter()
            .filter(|(_, live)| live.as_str() == Some(agent_id))
            .find_map(|(key, _)| {
                let config_id = super::reuse_key::parse_reuse_key(key).config_id;
                let name = self
                    .agent_configs
                    .iter()
                    .find(|c| c.get("id").and_then(Value::as_str) == Some(config_id))
                    .and_then(|c| c.get("name").and_then(Value::as_str))
                    .map(super::asking::shown)
                    .filter(|name| !name.is_empty());
                // A registry config id carries the `acp-registry:` prefix.
                let bare = config_id.strip_prefix("acp-registry:").unwrap_or(config_id);
                name.or_else(|| (bare == super::auth_retry::FACTORY_DROID).then(|| "Factory Droid".to_owned()))
            })
    }

    /// `clearPendingSignIn`.
    pub(crate) fn clear_pending_sign_in(&mut self, agent_id: &str) {
        self.take_early_browser_open(agent_id);
        self.pending_sign_in.remove(agent_id);
        self.auto_open_browser_url.remove(agent_id);
    }
}

/// A captured browser-open URL, as `earlyBrowserOpen` buffers it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EarlyBrowserOpen {
    pub url: String,
    pub agent_opened: bool,
    pub paste_code: bool,
    pub agent_name: Option<String>,
}

/// The `pendingSignIn` browser prompt: `agentOpened`, `pasteCode` and `agentName` only when set.
fn browser_prompt(capture: &EarlyBrowserOpen) -> Value {
    let mut prompt = json!({ "kind": "browser", "url": capture.url });
    if capture.agent_opened {
        prompt["agentOpened"] = json!(true);
    }
    if capture.paste_code {
        prompt["pasteCode"] = json!(true);
    }
    if let Some(name) = &capture.agent_name {
        prompt["agentName"] = json!(name);
    }
    prompt
}

#[cfg(test)]
#[path = "agents_props_tests.rs"]
mod props_tests;

#[path = "codex_failure.rs"]
mod codex_failure;
