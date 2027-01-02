//! `fork_session`: copy a Claude chat into a new chat (see
//! `crate::acp::session_fork`).

use super::*;
use crate::acp::session_fork::{fork_session, ForkError, ForkRequest};
use crate::acp::session_persistence::SessionKind;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ForkSessionPayload {
    session_id: String,
    #[serde(default)]
    before_message_id: Option<String>,
}

pub(super) async fn handle_fork_session(
    id: String,
    payload: &Value,
    acp: &Arc<AcpManager>,
    relay: &Arc<WsRelaySink>,
    registry: &Arc<ProjectRegistry>,
    history_mode: HistoryMode,
    command_id: Option<String>,
) -> WsReply {
    let parsed: ForkSessionPayload =
        match serde_json::from_value(payload.clone()) {
            Ok(parsed) => parsed,
            Err(error) => return WsReply::err(
                id,
                WsErrorCode::Unsupported,
                format!(
                    "malformed fork_session payload (want sessionId, beforeMessageId?): {error}"
                ),
            ),
        };
    let persistence = match relay.persistence() {
        Some(persistence) if history_mode == HistoryMode::Server => persistence,
        _ => {
            return WsReply::err(
                id,
                WsErrorCode::Unsupported,
                "persisted history is unavailable",
            )
        }
    };
    // As for `create_session`, only a project that stays takes a new chat.
    let mut project = None;
    if let Ok(source) = persistence.metadata(&parsed.session_id) {
        if let (SessionKind::Project, Some(project_id)) = (source.kind, source.project_id) {
            if project_id != crate::acp::session_persistence::UNASSIGNED_PROJECT_ID {
                if !registry.contains(&project_id) {
                    return WsReply::err(id, WsErrorCode::NotFound, "This chat's project is gone.");
                }
                if registry.is_removing(&project_id) {
                    return leaving(id);
                }
                if !registry.is_active(&project_id) {
                    return WsReply::err(
                        id,
                        WsErrorCode::Unsupported,
                        "This chat's project is archived.",
                    );
                }
                project = Some(project_id);
            }
        }
    }
    let left = || {
        project
            .as_ref()
            .is_some_and(|project| registry.project_left_while_starting(project, true))
    };
    let request = ForkRequest {
        session_id: parsed.session_id,
        before_message_id: parsed.before_message_id,
        command_id,
    };
    let result = fork_session(acp, &persistence, request, || {
        if left() {
            Err(ForkError::Busy(LEAVING))
        } else {
            Ok(())
        }
    })
    .await;
    match result {
        Ok(fork) => {
            if left() {
                warn!(target: "termul::web::ws", "fork_session: the project left while the fork was saved");
                if let Err(error) = acp
                    .delete_persisted_session(&persistence, &fork.session_id)
                    .await
                {
                    warn!(target: "termul::web::ws", "fork_session: the fork was not removed: {error}");
                }
                return leaving(id);
            }
            crate::web::watch::publish_chat_history(relay, &[fork.session_id.as_str()]);
            ok_with_payload(id, &crate::acp::SessionIndexEntry::from(&fork))
        }
        Err(ForkError::Busy(LEAVING)) => leaving(id),
        Err(error) => refusal(id, error),
    }
}

const LEAVING: &str = "This chat's project is being removed or archived.";

fn leaving(id: String) -> WsReply {
    WsReply::err(id, WsErrorCode::ProjectBusy, LEAVING)
}

fn refusal(id: String, error: ForkError) -> WsReply {
    match error {
        ForkError::NotFound(why) => WsReply::err(id, WsErrorCode::NotFound, why),
        ForkError::Refused(why) => WsReply::err(id, WsErrorCode::Unsupported, why),
        ForkError::Busy(why) => WsReply::err_with_code(id, "FORK_BUSY", why),
        ForkError::Failed(why) => WsReply::err_with_code(id, "FORK_FAILED", why),
        ForkError::Agent(error) => acp_err_to_reply(id, error),
    }
}

#[cfg(test)]
#[path = "fork_session_tests.rs"]
mod tests;
