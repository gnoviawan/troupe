//! Password answers terminate here. Only a storage status crosses the MCP pipe.
use super::HostPlanServer;
use crate::acp::host_mcp::{
    secrets::{self, RequestInput},
    FrameReply,
};
use crate::acp::{
    config::{AgentId, SessionId},
    events,
};
use std::future::Future;

pub(super) struct PendingSecret {
    session: String,
    card_session: String,
    scope: String,
    name: String,
    sender: tokio::sync::oneshot::Sender<String>,
}
impl HostPlanServer {
    pub(super) async fn secret_operation(
        &self,
        session: &str,
        req: crate::acp::host_mcp::FrameRequest,
        hung_up: impl Future<Output = ()>,
    ) -> FrameReply {
        let result = match self.secret_scope(session) {
            Err(e) => Err(e),
            Ok((scope, cwd)) => {
                if matches!(req.kind, crate::acp::host_mcp::FrameKind::SecretList) {
                    secrets::list(&secrets::Keychain, &scope).map(|v| serde_json::json!(v))
                } else if let Some(input) = req.secret_exec {
                    tokio::select! {
                        result = secrets::exec(&secrets::Keychain, &scope, &cwd, input) => result,
                        () = hung_up => Err("secret_exec cancelled".into()),
                    }
                } else {
                    Err("secret_exec input required".into())
                }
            }
        };
        match result {
            Ok(v) => FrameReply::ok_with(v),
            Err(e) => {
                log::warn!("[agent-secrets] operation failed");
                FrameReply::err(e)
            }
        }
    }

    pub(super) fn secret_scope(&self, session: &str) -> Result<(String, String), String> {
        let metadata = self
            .persistence
            .as_ref()
            .ok_or("session context unavailable")?
            .metadata(session)
            .map_err(|_| "session context unavailable")?;
        Ok((
            metadata
                .project_id
                .filter(|s| {
                    !s.is_empty() && s != crate::acp::session_persistence::UNASSIGNED_PROJECT_ID
                })
                .unwrap_or_else(|| "global".into()),
            metadata.cwd,
        ))
    }
    pub(super) async fn secret_request(
        &self,
        agent: &str,
        session: &str,
        card_session: &str,
        input: Option<RequestInput>,
        hung_up: impl Future<Output = ()>,
    ) -> FrameReply {
        let Some(input) = input else {
            return FrameReply::err("secret_request input required");
        };
        if let Err(e) = secrets::validate_name(&input.name) {
            return FrameReply::err(e);
        }
        let (scope, _) = match self.secret_scope(card_session) {
            Ok(v) => v,
            Err(e) => return FrameReply::err(e),
        };
        let id = format!("secret:{}:{}", input.name, uuid::Uuid::new_v4());
        let (sender, receiver) = tokio::sync::oneshot::channel();
        self.pending_secrets.lock().insert(
            id.clone(),
            PendingSecret {
                session: session.into(),
                card_session: card_session.into(),
                scope,
                name: input.name.clone(),
                sender,
            },
        );
        events::fan_out(
            &self.sinks,
            Some(card_session),
            events::EVENT_QUESTION_REQUEST,
            &events::AskUserQuestionEvent {
                agent_id: AgentId(agent.into()),
                session_id: SessionId(card_session.into()),
                question_id: id.clone(),
                question: input.description,
                options: vec![],
                allow_free_text: Some(false),
                multi_select: Some(false),
            },
        );
        log::info!("[agent-secrets] request waiting");
        let idle = self.idle_signals.lock().get(agent).cloned();
        if let Some(signal) = &idle {
            signal(session);
        }
        let beat = super::ask::ask_idle_heartbeat(crate::acp::manager::turn_idle_timeout());
        tokio::pin!(receiver, hung_up);
        let result = loop {
            tokio::select! {
                answer = &mut receiver => break answer.unwrap_or_else(|_| "cancelled".into()),
                () = &mut hung_up => break "cancelled".into(),
                () = tokio::time::sleep(beat) => { if let Some(signal) = &idle { signal(session); } }
            }
        };
        self.pending_secrets.lock().remove(&id);
        events::fan_out(
            &self.sinks,
            Some(card_session),
            events::EVENT_QUESTION_CANCELLED,
            &events::QuestionCancelledEvent {
                agent_id: AgentId(agent.into()),
                session_id: SessionId(card_session.into()),
                question_id: id,
            },
        );
        FrameReply::ok_with(serde_json::json!(result))
    }
    pub fn answer_secret(
        &self,
        id: &str,
        session: &str,
        value: Option<&str>,
    ) -> Result<(), String> {
        self.answer_secret_with_vault(id, session, value, &secrets::Keychain)
    }
    fn answer_secret_with_vault(
        &self,
        id: &str,
        session: &str,
        value: Option<&str>,
        vault: &dyn secrets::SecretVault,
    ) -> Result<(), String> {
        let mut pending = self.pending_secrets.lock();
        let request = pending.get(id).ok_or("credential request expired")?;
        if request.card_session != session {
            return Err("credential session mismatch".into());
        }
        let result = match value {
            Some(value) => secrets::store(vault, &request.scope, &request.name, value)?,
            None => "cancelled".into(),
        };
        let request = pending.remove(id).unwrap();
        let _ = request.sender.send(result);
        Ok(())
    }
    pub(super) fn cancel_secrets(&self, session: &str) {
        self.pending_secrets
            .lock()
            .retain(|_, request| request.session != session);
    }
}

#[cfg(test)]
#[path = "secrets_tests.rs"]
mod tests;
