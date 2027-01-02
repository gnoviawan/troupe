//! A Claude session whose Claude Code process died. The adapter lives on but
//! drops the session, and answers every later prompt with `-32002`. The host
//! lets go of the session then, as after a close, so that the next send or
//! reopen resumes it from its transcript. The launch recipe stays for that.

use super::*;
use crate::acp::session::ClosingReservation;

/// The code of the reply to a prompt that the agent refused because it had
/// lost the session before. Nothing of that prompt ran, so a client may send
/// it again once the chat is reopened.
pub(crate) const ACP_SESSION_LOST: &str = "ACP_SESSION_LOST";

/// What the client is told instead of "Resource not found".
const LOST_MESSAGE: &str = "The agent stopped this chat before it took the message.";

const NOT_FOUND: i32 = -32002;
/// The adapter keeps the session but cannot use it any more.
const ENDED: &str = "The Claude Agent session has ended";
/// The process died during the turn.
const DIED: &str = "The Claude Agent process exited unexpectedly";
/// Older adapters' answer for a session they do not hold.
const OLD_NOT_FOUND: &str = "Session not found";

/// How the agent lost the session of a failed turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Loss {
    /// Before the turn: the prompt did not run.
    Before,
    /// During the turn.
    During,
}

pub(super) fn loss_of(detail: &events::AcpErrorDetail) -> Option<Loss> {
    let code = detail.code.filter(|_| !detail.connection_closed)?;
    let message = detail.rpc_message();
    let message = message.strip_prefix("Internal error: ").unwrap_or(message);
    if code == NOT_FOUND || message.starts_with(ENDED) || message == OLD_NOT_FOUND {
        Some(Loss::Before)
    } else if message.starts_with(DIED) {
        Some(Loss::During)
    } else {
        None
    }
}

/// The message of a reply tagged [`ACP_SESSION_LOST`].
pub(crate) fn strip_lost_tag(error: &str) -> Option<&str> {
    error.strip_prefix(ACP_SESSION_LOST)?.strip_prefix(": ")
}

/// A session to release once its turn's terminator is out.
pub(super) struct LostSession {
    loss: Loss,
    reserved: ClosingReservation,
}

impl LostSession {
    /// Call when turn `number` ended with `outcome`, before the turn is
    /// cleared: no other turn starts in the session from here on.
    pub(super) fn of(
        state: &Arc<Mutex<DriverState>>,
        persistence: Option<&Arc<SessionPersistence>>,
        session_id: &str,
        number: u64,
        outcome: &Result<StopReason, events::AcpErrorDetail>,
    ) -> Option<Self> {
        let loss = loss_of(outcome.as_ref().err()?)?;
        // Without a saved chat there is nothing to resume from.
        persistence?.metadata(session_id).ok()?;
        let reserved = DriverState::reserve_lost_session(state, session_id, number)?;
        Some(Self { loss, reserved })
    }
}

/// What releasing a session needs.
pub(super) struct Holder<'a> {
    pub(super) cx: &'a ConnectionTo<Agent>,
    pub(super) state: &'a Mutex<DriverState>,
    pub(super) persistence: Option<&'a Arc<SessionPersistence>>,
    pub(super) plan_server: &'a crate::acp::host_mcp::parent::HostPlanServer,
    pub(super) sinks: &'a [Arc<dyn EventSink>],
    pub(super) agent_id: &'a AgentId,
    pub(super) session_id: &'a SessionId,
}

/// Release `lost`, if there is one, and answer what the caller of the failed
/// turn hears. `message` is the turn's error.
pub(super) async fn release(
    lost: Option<LostSession>,
    holder: Holder<'_>,
    message: String,
) -> String {
    let Some(LostSession { loss, reserved }) = lost else {
        return message;
    };
    let Holder {
        cx,
        state,
        persistence,
        plan_server,
        sinks,
        agent_id,
        session_id,
    } = holder;
    let chat = crate::logging::redact_session_id(&session_id.0);
    log::warn!(
        "[acp] agent {agent_id} lost session {chat} ({loss:?} the turn); releasing it so that the next send resumes it"
    );
    // The adapter may keep what is left of the session.
    let close = cx
        .send_request(CloseSessionRequest::new(session_id))
        .block_task();
    match tokio::time::timeout(CANCEL_GRACE, close).await {
        Ok(Ok(_)) => {}
        Ok(Err(error)) => log::debug!("[acp] lost session {chat} close: {error}"),
        Err(_) => log::warn!("[acp] lost session {chat}: the agent did not answer its close"),
    }
    let (was_ephemeral, cleared) =
        close_session_locally(state, plan_server, agent_id, &session_id.0).await;
    if let Err(error) =
        finalize_closed_session_if_durable(persistence, agent_id, &session_id.0, was_ephemeral)
            .await
    {
        log::warn!("[acp] lost session {chat}: {error}");
    }
    announce_session_closed(sinks, agent_id, session_id, cleared);
    drop(reserved);
    match loss {
        Loss::Before => format!("{ACP_SESSION_LOST}: {LOST_MESSAGE}"),
        Loss::During => message,
    }
}

#[cfg(test)]
#[path = "lost_session_tests.rs"]
mod tests;
