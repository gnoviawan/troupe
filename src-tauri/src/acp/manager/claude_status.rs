//! The plan limits and login state a managed Claude agent reports outside a
//! `usage_update`: the limit in a failed prompt's error, and the
//! `quota/status_update` and `auth/status_update` notifications.
//!
//! Each managed agent has one [`Link`] from before its driver starts until
//! the driver ends. The account is known only once the spawn returned, so a
//! report that arrives earlier waits for it.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use agent_client_protocol::v1::schema::{SessionNotification, SessionUpdate};
use parking_lot::Mutex;
use serde_json::{json, Value};

use crate::acp::claude_accounts::live::{extends, limit_of_error, windows_from_quota, LiveAuth};
use crate::acp::claude_accounts::usage::{claude_rate_limit, ClaudeRateLimit, ClaudeUsageWindow};
use crate::acp::claude_agent::{ClaudeAgentService, ClaudeLaunchAuth, LiveChange};
use crate::acp::config::{AgentConfig, AgentId, SessionId};
use crate::acp::events;
use crate::web::EventSink;

/// Event name: a running Claude agent reported new plan limits
/// (`{ usage: ClaudeAccountUsage }`), or lost its login
/// (`{ invalidated: accountId }`). Agent-level (`sid = None`).
pub(crate) const EVENT_CLAUDE_USAGE_UPDATE: &str = "acp:claude_usage_update";

const AUTH_METHOD: &str = "auth/status_update";
const LEGACY_AUTH_METHOD: &str = "_auth/status_update";

/// An auth report, reduced to what the host keeps as it is parsed.
#[derive(Debug, Clone)]
pub(super) struct AuthStatusUpdate {
    auth: Option<LiveAuth>,
    legacy: bool,
}

impl agent_client_protocol::JsonRpcMessage for AuthStatusUpdate {
    fn matches_method(method: &str) -> bool {
        method == AUTH_METHOD || method == LEGACY_AUTH_METHOD
    }

    fn method(&self) -> &str {
        if self.legacy {
            LEGACY_AUTH_METHOD
        } else {
            AUTH_METHOD
        }
    }

    fn to_untyped_message(
        &self,
    ) -> Result<agent_client_protocol::UntypedMessage, agent_client_protocol::Error> {
        agent_client_protocol::UntypedMessage::new(self.method(), json!({}))
    }

    fn parse_message(method: &str, params: &Value) -> Result<Self, agent_client_protocol::Error> {
        match method {
            AUTH_METHOD => Ok(Self {
                auth: LiveAuth::of_update(params),
                legacy: false,
            }),
            LEGACY_AUTH_METHOD => Ok(Self {
                auth: LiveAuth::of_legacy_update(params),
                legacy: true,
            }),
            _ => Err(agent_client_protocol::Error::method_not_found()),
        }
    }
}

impl agent_client_protocol::JsonRpcNotification for AuthStatusUpdate {}

enum Report {
    Auth(LiveAuth),
    Quota(Vec<ClaudeUsageWindow>),
}

enum Binding {
    /// The spawn has not returned yet.
    Waiting(Vec<Report>),
    Account(String),
    /// Credentials no Account stands for.
    Fixed,
}

struct State {
    binding: Binding,
    /// The host spawned the agent for itself: no client and no supervisor
    /// reads its session events.
    private: bool,
    auth: Option<LiveAuth>,
    /// The limit each session's turn reported so far.
    sent: HashMap<String, ClaudeRateLimit>,
}

struct Link {
    claude: Arc<ClaudeAgentService>,
    sinks: Vec<Arc<dyn EventSink>>,
    state: Mutex<State>,
}

/// Most reports kept while the spawn returns.
const MAX_WAITING: usize = 8;

static LINKS: LazyLock<Mutex<HashMap<AgentId, Arc<Link>>>> = LazyLock::new(Mutex::default);

fn link(agent_id: &AgentId) -> Option<Arc<Link>> {
    LINKS.lock().get(agent_id).cloned()
}

/// Watch `agent_id` when it is a managed Claude agent. Called before its
/// driver starts.
pub(super) fn attach(
    claude: &Arc<ClaudeAgentService>,
    config: &AgentConfig,
    host_auth_ready: bool,
    agent_id: &AgentId,
    sinks: &[Arc<dyn EventSink>],
) {
    if !host_auth_ready
        || config.config_id.as_deref() != Some(crate::acp::claude_limit::CLAUDE_CONFIG_ID)
    {
        return;
    }
    let link = Link {
        claude: Arc::clone(claude),
        sinks: sinks.to_vec(),
        state: Mutex::new(State {
            binding: Binding::Waiting(Vec::new()),
            private: false,
            auth: None,
            sent: HashMap::new(),
        }),
    };
    LINKS.lock().insert(agent_id.clone(), Arc::new(link));
}

/// Ends the watch of an agent when its driver ends.
pub(super) struct Attached(AgentId);

impl Attached {
    pub(super) fn of(agent_id: &AgentId) -> Self {
        Self(agent_id.clone())
    }
}

impl Drop for Attached {
    fn drop(&mut self) {
        LINKS.lock().remove(&self.0);
    }
}

/// The spawn returned: count the agent's reports for its Account.
pub(super) fn bind(agent_id: &AgentId, auth: &ClaudeLaunchAuth) {
    let Some(link) = link(agent_id) else {
        return;
    };
    let mut state = link.state.lock();
    let next = match auth {
        ClaudeLaunchAuth::Account(id) => Binding::Account(id.clone()),
        ClaudeLaunchAuth::Fixed | ClaudeLaunchAuth::Unmanaged => Binding::Fixed,
    };
    let Binding::Waiting(waiting) = std::mem::replace(&mut state.binding, next) else {
        return;
    };
    for report in waiting {
        link.take(&mut state, report);
    }
}

/// [`bind`] for an agent the host spawned for itself.
pub(super) fn bind_private(agent_id: &AgentId, auth: &ClaudeLaunchAuth) {
    if let Some(link) = link(agent_id) {
        link.state.lock().private = true;
    }
    bind(agent_id, auth);
}

pub(super) fn deliver_quota(agent_id: &AgentId, params: &Value) {
    if let Some(link) = link(agent_id) {
        let windows = windows_from_quota(params);
        if !windows.is_empty() {
            link.take(&mut link.state.lock(), Report::Quota(windows));
        }
    }
}

pub(super) fn deliver_auth(agent_id: &AgentId, update: &AuthStatusUpdate) {
    let Some(link) = link(agent_id) else {
        return;
    };
    // Newer adapters send both forms; the second one changes nothing.
    if let Some(auth) = update.auth {
        link.take(&mut link.state.lock(), Report::Auth(auth));
    }
}

impl Link {
    fn take(&self, state: &mut State, report: Report) {
        let account = match &mut state.binding {
            Binding::Waiting(waiting) => {
                if waiting.len() < MAX_WAITING {
                    waiting.push(report);
                }
                return;
            }
            Binding::Fixed => return,
            Binding::Account(account) => account.clone(),
        };
        let change = match report {
            Report::Quota(windows) => self.claude.take_live_quota(&account, windows, state.auth),
            Report::Auth(auth) => {
                let before = state.auth.replace(auth);
                self.claude.take_live_auth(&account, before, auth)
            }
        };
        let payload = match change {
            Some(LiveChange::Usage(usage)) => json!({ "usage": usage }),
            Some(LiveChange::Invalidated(account)) => json!({ "invalidated": account }),
            None => return,
        };
        events::fan_out(&self.sinks, None, EVENT_CLAUDE_USAGE_UPDATE, &payload);
    }
}

/// Remember the limit a `usage_update` of the running turn reports.
pub(super) fn note_update(
    agent_id: &AgentId,
    notification: &SessionNotification,
    in_turn: impl FnOnce(&str) -> bool,
) {
    let SessionUpdate::UsageUpdate(update) = &notification.update else {
        return;
    };
    let Some(limit) = claude_rate_limit(update.meta.as_ref()).filter(ClaudeRateLimit::blocks_chat)
    else {
        return;
    };
    let session = notification.session_id.0.as_ref();
    let Some(link) = link(agent_id) else {
        return;
    };
    if in_turn(session) {
        let mut state = link.state.lock();
        let later = state
            .sent
            .get(session)
            .is_none_or(|sent| extends(sent, &limit));
        if later {
            state.sent.insert(session.to_string(), limit);
        }
    }
}

/// A turn ended. When its error names a limit that blocks the chat and that
/// no `usage_update` of the turn reported, report it as one without tokens:
/// the supervisor and every client read that.
pub(super) fn turn_ended(
    sinks: &[Arc<dyn EventSink>],
    agent_id: &AgentId,
    session_id: &SessionId,
    error: Option<&events::AcpErrorDetail>,
) {
    let Some(link) = link(agent_id) else {
        return;
    };
    let sent = {
        let mut state = link.state.lock();
        if state.private {
            return;
        }
        state.sent.remove(&session_id.0)
    };
    let Some(limit) = error.and_then(|e| limit_of_error(e.code, e.data.as_ref())) else {
        return;
    };
    let chat = crate::logging::redact_session_id(&session_id.0);
    if sent.is_some_and(|sent| !extends(&sent, &limit)) {
        log::debug!("[claude-limit] chat {chat}: the turn already reported its limit");
        return;
    }
    log::info!("[claude-limit] chat {chat}: the prompt was refused at a plan limit");
    events::fan_out(
        sinks,
        Some(session_id.0.as_str()),
        events::EVENT_USAGE_UPDATE,
        &events::UsageUpdateEvent {
            agent_id: agent_id.clone(),
            session_id: session_id.clone(),
            used: 0,
            size: 0,
            cost: None,
            rate_limit: None,
            limit_reached: Some(limit),
        },
    );
}

#[cfg(test)]
#[path = "claude_status_tests.rs"]
mod tests;
