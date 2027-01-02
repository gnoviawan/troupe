//! Why an OpenCode turn failed, and the tokens a turn used. The host puts both on
//! `prompt_complete` (`acp::opencode_turn` of the host): `error.opencode` and `usage`. Only
//! OpenCode turns carry them, so their presence is the gate.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::turn::PromptCompleteEvent;
use super::types::{ChatMessage, Role, Session, SessionStatus};
use super::{Effect, State, js};

const SOURCE: &str = "acp-opencode";
/// Where a session keeps its [`Failure`].
const FAILURE_KEY: &str = "opencodeFailure";
/// Where the last reply of a turn keeps its [`TurnUsage`].
const USAGE_KEY: &str = "turnUsage";
const AUTH_CODE: &str = "agent_auth_required";
const AUTH_TAG: &str = "ACP_AUTH_REQUIRED: ";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    SignIn,
    Limit,
    /// A slash command refused its input and says why.
    Command,
    Rejected,
    #[serde(other)]
    Failed,
}

/// The failure a chat shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Failure {
    pub kind: Kind,
    /// OpenCode's name for it, such as `provider.quota`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    /// When the limit resets, in epoch ms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<f64>,
    /// The words shown, which are also the session's `last_error`.
    #[serde(default)]
    pub message: String,
    /// Tells this failure from an earlier one with the same words.
    #[serde(default)]
    pub occurrence: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
}

impl Failure {
    fn read(error: &Value) -> Option<(Self, Option<f64>)> {
        let mut failure: Self = serde_json::from_value(error.get("opencode")?.clone()).ok()?;
        failure.message = error.get("message").and_then(Value::as_str).unwrap_or_default().trim().to_owned();
        if failure.message.is_empty() {
            failure.message = "OpenCode could not finish this turn.".into();
        }
        Some((failure, js::finite(error.get("code"))))
    }

    /// The notice's title.
    #[must_use]
    pub fn title(&self) -> &'static str {
        match (self.kind, self.name.as_deref().unwrap_or_default()) {
            (Kind::SignIn, _) => "Sign in to continue.",
            (Kind::Limit, "provider.rate-limit") => "Too many requests.",
            (Kind::Limit, _) => "Usage limit reached.",
            (Kind::Command, _) => "Command not run.",
            (Kind::Rejected, _) => "The provider refused this request.",
            (Kind::Failed, "provider.transport") => "Could not reach the provider.",
            (Kind::Failed, "provider.timeout") => "The provider took too long.",
            (Kind::Failed, "provider.internal") => "The provider had a problem.",
            (Kind::Failed, "provider.no-route") => "This model is not available.",
            (Kind::Failed, _) => "The last turn did not finish.",
        }
    }

    /// Whether connecting another provider helps.
    #[must_use]
    pub fn offers_provider(&self) -> bool {
        matches!(self.name.as_deref(), Some("provider.free-limit" | "provider.no-route"))
    }

    /// What a dismissal of this failure records.
    #[must_use]
    pub fn dismiss_key(&self) -> String {
        format!("{}\0{}", self.message, self.occurrence)
    }

    /// The notice's text. `clock` words a time of day.
    #[must_use]
    pub fn body(&self, now_ms: f64, clock: impl Fn(f64) -> String) -> String {
        let Some(at) = self.resets_at.filter(|_| self.kind == Kind::Limit) else {
            return self.message.clone();
        };
        let reset = if at <= now_ms {
            "The limit has reset. You can try again.".to_owned()
        } else {
            let wait = crate::settings::accounts::format_reset(Some(at), now_ms).unwrap_or_default();
            let wait = wait.strip_prefix("resets ").unwrap_or(&wait);
            let wait = if wait == "now" { "in under 1m" } else { wait };
            if at - now_ms < 86_400_000.0 { format!("Resets at {} ({wait}).", clock(at)) } else { format!("Resets {wait}.") }
        };
        let end = if self.message.ends_with(['.', '!', '?']) { "" } else { "." };
        format!("{}{end} {reset}", self.message)
    }

    /// The code and the host's verdict, for Details.
    #[must_use]
    pub fn details(&self) -> Option<Value> {
        let mut details = serde_json::Map::new();
        if let Some(name) = &self.name {
            details.insert("errorName".into(), json!(name));
        }
        if let Some(status) = self.status {
            details.insert("status".into(), json!(status));
        }
        (!details.is_empty()).then_some(Value::Object(details))
    }
}

fn held(session: &Session) -> Option<Failure> {
    serde_json::from_value(session.rest.get(FAILURE_KEY)?.clone()).ok()
}

fn show(session: &mut Session, failure: &Failure, code: Option<f64>) {
    session.last_error = Some(Some(failure.message.clone()));
    session.last_error_code = Some(code);
    session.last_error_data = None;
    session.rest.insert(FAILURE_KEY.into(), json!(failure));
}

/// Put the failure of a saved chat (`metadata.lastTurnError`) on its session.
pub fn restore(session: &mut Session, error: Option<&Value>) {
    if let Some((mut failure, code)) = error.and_then(Failure::read) {
        failure.occurrence = "saved".into();
        show(session, &failure, code);
    }
}

/// How the failed reply to an OpenCode prompt is handled.
pub(crate) struct Judged {
    pub message: String,
    /// No failure toast.
    pub quiet: bool,
    /// A newer turn runs, which this reply must not end.
    pub late: bool,
}

impl State {
    /// The OpenCode failure the chat shows now.
    #[must_use]
    pub fn opencode_failure(&self, session_id: &str) -> Option<Failure> {
        let session = self.sessions.get(session_id)?;
        let shown = session.last_error.as_ref()?.as_deref()?;
        held(session).filter(|failure| failure.message == shown)
    }

    /// The reset times of the limits chats show now.
    pub fn opencode_resets(&self) -> impl Iterator<Item = f64> + '_ {
        self.sessions
            .values()
            .filter(|s| s.rest.get(FAILURE_KEY).and_then(|f| f.get("message")).and_then(Value::as_str).is_some_and(|m| s.last_error.as_ref().and_then(Option::as_deref) == Some(m)))
            .filter_map(|s| s.rest.get(FAILURE_KEY)?.get("resetsAt")?.as_f64())
    }

    /// Before the usual checks of a turn end: a log read again skips the ends already seen.
    pub(crate) fn opencode_turn_usage(&mut self, event: &PromptCompleteEvent) {
        let Some(usage) = event.usage.as_ref().and_then(TurnUsage::read) else { return };
        let id = event.session_id.as_str();
        let folding = self.book.folding.as_deref() == Some(id);
        if let Some(turn) = event.turn_id.as_deref().filter(|t| !t.is_empty() && !folding) {
            let stale = self.book.active_wire_turns.get(id).is_some_and(|open| open != turn);
            if stale || self.book.ended_prompt_turns.iter().any(|t| t == turn) {
                return;
            }
        }
        let Some(messages) = self.messages.get_mut(id) else { return };
        let reply = messages
            .iter_mut()
            .rev()
            .take_while(|m| !m.rest.contains_key(USAGE_KEY) && (m.role != Role::User || m.rest.get("steered") == Some(&Value::Bool(true))))
            .find(|m| m.role == Role::Agent);
        if let Some(reply) = reply {
            reply.rest.insert(USAGE_KEY.into(), json!(usage));
        }
    }

    /// After a turn end was taken: show the failure the host judged.
    pub(crate) fn opencode_turn_ended(&mut self, event: &PromptCompleteEvent, seq: Option<f64>, fx: &mut Vec<Effect>) {
        let Some(session) = self.sessions.get_mut(&event.session_id) else { return };
        let Some((mut failure, code)) = event.error.as_ref().and_then(Failure::read) else {
            if session.rest.contains_key(FAILURE_KEY) {
                session.rest.shift_remove(FAILURE_KEY);
            }
            return;
        };
        failure.turn = event.turn_id.clone().filter(|t| !t.is_empty());
        failure.occurrence = failure.turn.clone().unwrap_or_else(|| format!("seq-{}", seq.unwrap_or_default()));
        fx.push(Effect::info(SOURCE, format!("An OpenCode turn failed: {:?} ({})", failure.kind, failure.name.as_deref().unwrap_or("unnamed"))));
        show(session, &failure, code);
    }

    /// Whether the queue waits after this turn end. It waits for the reply to a judged failure,
    /// as it does when that reply comes first.
    pub(crate) fn opencode_holds_queue(&self, session_id: &str) -> bool {
        let Some(turn) = self.book.active_wire_turns.get(session_id) else { return false };
        self.book.dispatches.contains_key(turn)
            && self.opencode_failure(session_id).is_some_and(|failure| failure.turn.as_ref() == Some(turn))
    }

    /// The failed reply to prompt `turn`. `None` for a failure the host did not judge.
    pub(crate) fn opencode_reply_failed(&mut self, session_id: &str, agent_id: &str, turn: &str, open_turn: &str, message: &str, code: Option<&str>) -> Option<Judged> {
        let session = self.sessions.get(session_id)?;
        let late = session.open_turn_id.as_deref().is_some_and(|open| open != open_turn) && self.book.active_wire_turns.contains_key(session_id);
        let failure = match held(session).filter(|failure| failure.turn.as_deref() == Some(turn)) {
            Some(failure) => failure,
            None if code == Some(AUTH_CODE) && !late && self.opencode_agent(agent_id).is_some() => {
                let failure = Failure {
                    kind: Kind::SignIn,
                    name: None,
                    status: None,
                    resets_at: None,
                    message: message.strip_prefix(AUTH_TAG).unwrap_or(message).to_owned(),
                    occurrence: turn.to_owned(),
                    turn: Some(turn.to_owned()),
                };
                show(self.sessions.get_mut(session_id)?, &failure, Some(-32000.0));
                failure
            }
            None => return None,
        };
        Some(Judged { quiet: late || failure.kind == Kind::Command, message: failure.message, late })
    }

    /// Whether a Retry of this live chat has to move it to a new process first.
    pub(crate) fn opencode_needs_new_process(&self, session_id: &str) -> bool {
        self.sessions.get(session_id).is_some_and(|s| s.status == SessionStatus::Active && !s.turn_busy())
            && self.opencode_failure(session_id).is_some_and(|failure| failure.kind == Kind::SignIn)
    }

    /// New credentials hold in every folder: no agent of `config_id` that runs now is reused.
    /// Answers the projects those agents ran for.
    pub fn opencode_detach_all(&mut self, config_id: &str) -> Vec<String> {
        let keys: Vec<(String, String)> = self
            .config_to_live_agent
            .keys()
            .map(|key| super::reuse_key::parse_reuse_key(key))
            .filter(|key| key.config_id == config_id && key.detached_agent_id.is_none())
            .map(|key| (key.cwd.to_owned(), key.project_id.unwrap_or_default().to_owned()))
            .collect();
        for (cwd, _) in &keys {
            self.detach_for_new_credentials(config_id, cwd);
        }
        keys.into_iter().map(|(_, project)| project).collect()
    }

    /// The terminal sign-in method of OpenCode: the one a live agent of `config_id` offers,
    /// else the one every OpenCode 2 has.
    #[must_use]
    pub fn opencode_login(&self, config_id: &str) -> Value {
        self.config_to_live_agent
            .iter()
            .filter(|(key, _)| key.split('\0').next() == Some(config_id))
            .filter_map(|(_, agent)| self.agents.get(agent.as_str()?)?.get("authMethods")?.as_array())
            .flatten()
            .find(|method| method.get("type").and_then(Value::as_str) == Some("terminal"))
            .cloned()
            .unwrap_or_else(|| json!({ "id": "opencode-login", "name": "Login with opencode", "type": "terminal", "args": ["--login"] }))
    }
}

/// The tokens one turn used. No count holds another.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TurnUsage {
    pub input: u64,
    pub output: u64,
    #[serde(skip_serializing_if = "is_zero")]
    pub reasoning: u64,
    #[serde(skip_serializing_if = "is_zero")]
    pub cache_read: u64,
    #[serde(skip_serializing_if = "is_zero")]
    pub cache_write: u64,
    pub total: u64,
}

fn is_zero(count: &u64) -> bool {
    *count == 0
}

impl TurnUsage {
    fn read(value: &Value) -> Option<Self> {
        Self::deserialize(value).ok().filter(|usage| usage.total > 0)
    }

    /// The usage kept on the replies of one turn.
    #[must_use]
    pub fn of_turn<'a>(replies: impl IntoIterator<Item = &'a ChatMessage>) -> Option<Self> {
        replies.into_iter().filter_map(|m| Self::read(m.rest.get(USAGE_KEY)?)).reduce(|a, b| Self {
            input: a.input.saturating_add(b.input),
            output: a.output.saturating_add(b.output),
            reasoning: a.reasoning.saturating_add(b.reasoning),
            cache_read: a.cache_read.saturating_add(b.cache_read),
            cache_write: a.cache_write.saturating_add(b.cache_write),
            total: a.total.saturating_add(b.total),
        })
    }

    /// "1.2k tokens".
    #[must_use]
    pub fn label(&self) -> String {
        if self.total == 1 { "1 token".into() } else { format!("{} tokens", short(self.total)) }
    }

    /// "Input 400 · Output 60 · Reasoning 40 · Cache read 600".
    #[must_use]
    pub fn detail(&self) -> String {
        let parts = [
            ("Input", self.input),
            ("Output", self.output),
            ("Reasoning", self.reasoning),
            ("Cache read", self.cache_read),
            ("Cache write", self.cache_write),
        ];
        let parts: Vec<String> = parts.iter().filter(|(_, n)| *n > 0).map(|(name, n)| format!("{name} {}", short(*n))).collect();
        format!("Tokens in this turn: {}", parts.join(" \u{b7} "))
    }
}

fn short(count: u64) -> String {
    let compact = |value: f64, unit: &str| {
        let text = format!("{value:.1}");
        format!("{}{unit}", text.strip_suffix(".0").unwrap_or(&text))
    };
    match count {
        0..1000 => count.to_string(),
        1000..999_950 => compact(count as f64 / 1000.0, "k"),
        _ => compact(count as f64 / 1_000_000.0, "M"),
    }
}

#[cfg(test)]
#[path = "opencode_errors_tests.rs"]
mod tests;
