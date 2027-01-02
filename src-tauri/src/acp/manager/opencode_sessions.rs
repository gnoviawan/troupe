//! OpenCode sessions in the driver: chats whose session OpenCode lost, the
//! list of sessions to import, and the end of temporary sessions.

use std::collections::HashSet;

use serde_json::json;

use super::import_load::ReopenLimit;
use super::*;
use crate::acp::approval_reach::{is_mode_option, mode_option_value};
use crate::acp::session_payload::MaterializedChatMessage;
use crate::acp::session_trace::{self, Kind};
use crate::acp::vendor::opencode::relink::{self, Fresh, Shared};
use crate::acp::vendor::opencode::{self, Role};
use crate::logging::redact_session_id;

#[path = "opencode_handoff.rs"]
mod handoff;

/// How many messages a summary is made from.
const SUMMARY_MESSAGES: usize = 200;
/// How many earlier parts of a switched chat a summary reads.
const SUMMARY_PARTS: usize = 4;
const MODE_WAIT: Duration = Duration::from_secs(10);
const NOTICE: &str = "Continued in a new OpenCode session";

/// Take a signal of this area.
pub(super) async fn deliver(
    _state: &Mutex<DriverState>,
    _persistence: Option<&Arc<SessionPersistence>>,
    _sinks: &[Arc<dyn EventSink>],
    _agent_id: &AgentId,
    _session: &str,
    _body: &Value,
) -> Result<bool, agent_client_protocol::Error> {
    Ok(true)
}

/// Leave the sessions of subagents out of a list of chats.
pub(super) fn drop_children(listed: &mut ListSessionsResponse) {
    let before = listed.sessions.len();
    listed.sessions.retain(|info| {
        !info
            .meta
            .as_ref()
            .is_some_and(|meta| meta.contains_key(opencode::CHILD_META))
    });
    let dropped = before - listed.sessions.len();
    if dropped > 0 {
        log::info!("[acp-opencode] left {dropped} subagent session(s) out of the list");
    }
}

fn shared(state: &Mutex<DriverState>) -> Option<Arc<Shared>> {
    let live = state.lock().opencode().live().cloned()?;
    relink::shared_with(&live)
}

/// Whether two chats' namespaces name the same agent.
fn same_agent(saved: Option<&str>, now: Option<&str>) -> bool {
    let canonical = |namespace: &str| match namespace.strip_prefix("config:") {
        Some(id) => format!("config:{}", crate::acp::approval_reach::registry_id(id)),
        None => namespace.to_string(),
    };
    match (saved, now) {
        (Some(saved), Some(now)) => saved == now || canonical(saved) == canonical(now),
        _ => false,
    }
}

/// The transcript of `chat`, with the parts before an agent switch.
async fn transcript(
    store: &Arc<SessionPersistence>,
    chat: &str,
) -> Result<
    Option<(
        Vec<MaterializedChatMessage>,
        Vec<crate::acp::session_payload::MaterializedToolCallSummary>,
    )>,
    SessionPersistenceError,
> {
    let mut payload = store
        .session_payload_tail_async(chat, SUMMARY_MESSAGES)
        .await?;
    let went_on = payload
        .switches
        .iter()
        .any(|switch| !switch.new_session_id.is_empty() && switch.new_session_id != chat);
    if went_on {
        return Ok(None);
    }
    // The prompt OpenCode refused never ran, and the client sends it again.
    let refused = payload
        .metadata
        .last_turn_error
        .as_ref()
        .is_some_and(|error| error.code == Some(opencode::NOT_FOUND));
    if refused && payload.messages.last().is_some_and(|m| m.role == "user") {
        payload.messages.pop();
    }
    let (mut messages, mut tools) = (payload.messages, payload.tool_calls);
    let mut earlier = payload.metadata.continued_from;
    let mut seen = HashSet::from([chat.to_string()]);
    for _ in 0..SUMMARY_PARTS {
        let Some(part) = earlier.take().filter(|part| seen.insert(part.clone())) else {
            break;
        };
        if messages.len() >= SUMMARY_MESSAGES {
            break;
        }
        let Ok(mut before) = store
            .session_payload_tail_async(&part, SUMMARY_MESSAGES)
            .await
        else {
            break;
        };
        let shift = before
            .messages
            .iter()
            .map(|m| m.seq)
            .chain(before.tool_calls.iter().map(|t| t.seq))
            .max()
            .map_or(0, |last| last + 1);
        messages.iter_mut().for_each(|m| m.seq += shift);
        tools.iter_mut().for_each(|t| t.seq += shift);
        before.messages.append(&mut messages);
        before.tool_calls.append(&mut tools);
        (messages, tools) = (before.messages, before.tool_calls);
        earlier = before.metadata.continued_from;
    }
    Ok(Some((messages, tools)))
}

/// What a new session for `chat` starts with, or `None` when the chat is not
/// one to go on in a new session.
async fn fresh_for(shared: &Shared, chat: &str) -> Option<Fresh> {
    let store = &shared.store;
    let name = redact_session_id(chat);
    let _ = store.flush_session(chat).await;
    let metadata = store.metadata(chat).ok()?;
    if metadata.discovered
        || !same_agent(
            metadata.stable_agent_namespace.as_deref(),
            shared.namespace.as_deref(),
        )
    {
        log::info!("[acp-opencode] chat {name} is not a saved chat of this agent");
        return None;
    }
    let (messages, tools) = match transcript(store, chat).await {
        Ok(Some(read)) => read,
        Ok(None) => {
            log::info!("[acp-opencode] chat {name} went on with another agent");
            return None;
        }
        Err(error) => {
            log::warn!("[acp-opencode] the history of chat {name} could not be read: {error}");
            return None;
        }
    };
    let controls = store.session_controls(chat).await;
    let mode = controls.and_then(|controls| {
        let by_mode = controls
            .modes
            .as_ref()
            .and_then(|modes| modes["currentModeId"].as_str())
            .filter(|mode| !mode.is_empty());
        by_mode
            .or_else(|| controls.config_options.as_ref().and_then(mode_option_value))
            .map(str::to_string)
    });
    Some(Fresh {
        summary: handoff::summary(&messages, &tools),
        mode,
    })
}

/// After a reopen that failed with `error`: when OpenCode no longer has the
/// session of a saved chat, open a new one for it with `again`. `None` leaves
/// the error as it is.
pub(super) async fn reopen_fresh<T, Fut>(
    state: &Mutex<DriverState>,
    chat: &str,
    limit: ReopenLimit<'_>,
    error: &str,
    again: impl FnOnce() -> Fut,
) -> Option<Result<SessionReopenOutcome, String>>
where
    T: IntoSessionReopenOutcome,
    Fut: Future<Output = Result<T, agent_client_protocol::Error>>,
{
    if !error.starts_with(ACP_RESOURCE_NOT_FOUND_PREFIX) || !matches!(limit, ReopenLimit::Total(_))
    {
        return None;
    }
    let shared = shared(state)?;
    let fresh = fresh_for(&shared, chat).await?;
    let name = redact_session_id(chat);
    log::info!("[acp-opencode] OpenCode lost chat {name}; opening a new session for it");
    let _armed = shared.arm(chat, fresh);
    Some(match limit.run(again()).await {
        Ok(Ok(response)) => Ok(response.into_session_reopen_outcome().0),
        Ok(Err(error)) => {
            log::warn!("[acp-opencode] no new session for chat {name}: {error}");
            Err(acp_err_wire_string(error))
        }
        Err(waited) => {
            log::warn!("[acp-opencode] the new session for chat {name} took over {waited:.0?}");
            Err(format!("session/new timed out after {waited:.0?}"))
        }
    })
}

/// Delete a temporary session in OpenCode before it is let go. Runs of
/// sub-agents stay: they can resume.
pub(super) async fn drop_temporary(
    cx: &ConnectionTo<Agent>,
    state: &Mutex<DriverState>,
    session: &SessionId,
) {
    let temporary = {
        let state = state.lock();
        state
            .opencode()
            .live()
            .is_some_and(|live| live.role != Role::Orchestrated)
            && state.is_ephemeral(&session.0)
            && state.subagent_route(&session.0).is_none()
    };
    if !temporary {
        return;
    }
    let name = redact_session_id(&session.0);
    let delete = cx
        .send_request(DeleteSessionRequest::new(session))
        .block_task();
    match tokio::time::timeout(CANCEL_GRACE, delete).await {
        Ok(Ok(_)) => log::info!("[acp-opencode] deleted temporary session {name}"),
        Ok(Err(error)) => {
            log::warn!("[acp-opencode] temporary session {name} was not deleted: {error}");
        }
        Err(_) => log::warn!("[acp-opencode] deleting temporary session {name} timed out"),
    }
}

/// While this lives, the reopen of `chat` moves it off a model or mode that
/// OpenCode no longer has.
pub(crate) fn mend_gone_choices(agent: &AgentId, chat: &SessionId) -> Option<relink::Mending> {
    opencode::live(&agent.0)?;
    Some(relink::shared(&agent.0)?.mend(&chat.0))
}

/// The outcome of putting back a saved model or mode. One that OpenCode no
/// longer offers is skipped. The mode that asks first is never given up.
pub(crate) fn skip_gone_choice(
    agent: &AgentId,
    chat: &SessionId,
    value: &str,
    set: Result<(), String>,
) -> Result<(), String> {
    match set {
        Err(error)
            if value != opencode::ASK_MODE
                && opencode::is_gone_choice(&error)
                && opencode::live(&agent.0).is_some() =>
        {
            log::warn!(
                "[acp-opencode] chat {} reopens without a saved setting OpenCode no longer offers: {}",
                redact_session_id(&chat.0),
                stderr_ring::redact_line(&error)
            );
            Ok(())
        }
        set => set,
    }
}

impl AcpManager {
    /// Delete the session of a one-shot run in OpenCode before its process
    /// stops.
    pub(crate) async fn drop_oneshot_session(&self, agent: &AgentId, session: &SessionId) {
        if !opencode::live(&agent.0).is_some_and(|live| live.role == Role::Headless) {
            return;
        }
        let name = redact_session_id(&session.0);
        let delete = self.delete_agent_session(agent, session.clone());
        match tokio::time::timeout(CANCEL_GRACE, delete).await {
            Ok(Ok(())) => log::info!("[acp-opencode] deleted one-shot session {name}"),
            Ok(Err(error)) => {
                log::warn!("[acp-opencode] one-shot session {name} was not deleted: {error}");
            }
            Err(_) => log::warn!("[acp-opencode] deleting one-shot session {name} timed out"),
        }
    }

    /// A chat that just got a new OpenCode session takes its mode again, and
    /// its transcript says what happened.
    pub(super) async fn settle_fresh_session(
        &self,
        agent: &AgentId,
        chat: &SessionId,
        outcome: &mut SessionReopenOutcome,
    ) {
        let Some(fresh) = relink::shared(&agent.0).and_then(|shared| shared.take_made(&chat.0))
        else {
            return;
        };
        if let Some(mode) = fresh.mode {
            self.keep_fresh_mode(agent, chat, &mode, outcome).await;
        }
        if let Some(summary) = fresh.summary {
            let id = format!("handoff-{}", uuid::Uuid::new_v4().simple());
            let id = session_trace::id(Kind::Info, &id);
            let detail = format!(
                "OpenCode no longer had this conversation. The next message carries this summary.\n\n{}",
                handoff::body(&summary)
            );
            let carrier = session_trace::carrier(&id, NOTICE, &detail, false, false);
            match serde_json::from_value(carrier) {
                Ok(tool_call) => events::fan_out(
                    &self.sinks,
                    Some(chat.0.as_str()),
                    events::EVENT_TOOL_CALL,
                    &events::ToolCallEvent {
                        agent_id: agent.clone(),
                        session_id: chat.clone(),
                        tool_call,
                    },
                ),
                Err(error) => log::warn!("[acp-opencode] the notice was not shown: {error}"),
            }
        }
    }

    async fn keep_fresh_mode(
        &self,
        agent: &AgentId,
        chat: &SessionId,
        mode: &str,
        outcome: &mut SessionReopenOutcome,
    ) {
        let options = json!(outcome.config_options);
        let Some(option) = options
            .as_array()
            .and_then(|all| all.iter().find(|o| is_mode_option(o)))
        else {
            return;
        };
        let name = redact_session_id(&chat.0);
        if option["currentValue"] == mode {
            return;
        }
        let Some(id) = option["id"].as_str() else {
            return;
        };
        if !super::option_restore::offers(option, &json!(mode)) {
            log::warn!("[acp-opencode] chat {name} goes on without its saved mode");
            return;
        }
        let value = ConfigOptionValue::Text(mode.to_string());
        let set = self.switch_option(agent, chat.clone(), id.to_string(), value);
        match tokio::time::timeout(MODE_WAIT, set).await {
            Ok(Ok(set)) => {
                if let Some(options) = set.options {
                    outcome.config_options = Some(options);
                }
                let now = mode_option_value(&json!(outcome.config_options))
                    .unwrap_or(mode)
                    .to_string();
                if let Some(modes) = outcome.modes.as_mut() {
                    modes.current_mode_id = now.into();
                }
            }
            Ok(Err(error)) => {
                log::warn!("[acp-opencode] chat {name} did not take its saved mode: {error}");
            }
            Err(_) => log::warn!("[acp-opencode] chat {name} did not take its saved mode in time"),
        }
    }
}

#[cfg(test)]
#[path = "opencode_sessions_tests.rs"]
mod tests;
