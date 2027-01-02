//! What the Claude wire adapter (`acp::vendor::claude`) tells the driver.

use super::*;
use crate::acp::session_trace::SIGNAL;
use crate::acp::vendor::claude::Claude;

/// The wire adapter for `config`, when it launches Claude Agent ACP.
pub(super) fn adapter(
    config: &AgentConfig,
    agent_id: &AgentId,
    persistence: Option<&Arc<SessionPersistence>>,
) -> Option<Claude> {
    Claude::of(
        config,
        &agent_id.0,
        persistence.cloned(),
        stable_agent_namespace(config),
    )
}

/// What the OpenCode adapter knows of this launch.
pub(super) fn launch(
    config: &AgentConfig,
    agent_id: &AgentId,
    profile: &AgentRuntimeProfile,
    persistence: Option<&Arc<SessionPersistence>>,
) -> crate::acp::vendor::opencode::Launch {
    use crate::acp::vendor::opencode::{Launch, Role};
    Launch {
        agent_id: agent_id.0.clone(),
        role: if profile.headless {
            Role::Headless
        } else if profile.orchestrated {
            Role::Orchestrated
        } else {
            Role::Chat
        },
        store: persistence.cloned(),
        namespace: stable_agent_namespace(config),
        allowlist: None,
    }
}

/// Claim `params` when they carry a signal. Any other update costs one lookup.
pub(super) async fn deliver(
    state: &Mutex<DriverState>,
    persistence: Option<&Arc<SessionPersistence>>,
    sinks: &[Arc<dyn EventSink>],
    agent_id: &AgentId,
    params: &Value,
) -> Result<bool, agent_client_protocol::Error> {
    let Some(signal) = params
        .get("update")
        .and_then(|update| update.get("_meta"))
        .and_then(|meta| meta.get(SIGNAL))
    else {
        return Ok(false);
    };
    let Some(session) = params.get("sessionId").and_then(Value::as_str) else {
        return Ok(true);
    };
    if let Some(body) = signal.get("opencode") {
        return super::opencode::deliver(state, persistence, sinks, agent_id, session, body).await;
    }
    let shown = {
        let mut state = state.lock();
        if state.subagent_route(session).is_some() {
            return Ok(true);
        }
        if signal.get("ended").is_some() {
            state.signal_idle(session);
            state
                .unprompted()
                .finish(session, tokio::time::Instant::now());
            return Ok(true);
        }
        // Only a chat keeps traces. In a one-shot run a tool call is a failure.
        state.is_import_window(session)
            || (state.session_root(session).is_some() && !state.is_ephemeral(session))
    };
    if let (true, Some(trace)) = (shown, signal.get("trace")) {
        let update = serde_json::json!({ "sessionId": session, "update": trace });
        super::native_subagents::deliver_routed(state, persistence, sinks, agent_id, vec![update])
            .await?;
    }
    Ok(true)
}
