//! Codex stores a thread with its first real turn. A chat that only ran local
//! commands (`/status`, `/skills`, `/mcp`, `/plan`) has none, and its reopen
//! fails with "not found". Such a chat goes on in a fresh session, linked to
//! the old one as an agent switch links them.

use super::turns::has_no_real_turn;
use super::*;
use crate::acp::session_persistence::{PersistedEventRecord, SessionKind, SessionMetadata};
use crate::logging::redact_session_id;

/// A client's reopen.
#[derive(Debug, Clone)]
pub(crate) struct ReopenCall {
    pub load: bool,
    pub agent_id: AgentId,
    pub session_id: SessionId,
    pub cwd: String,
    pub additional_directories: Vec<String>,
    pub mcp_servers: Option<Vec<McpServer>>,
}

/// The session a chat goes on in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Continued {
    pub session_id: String,
    pub config_id: String,
}

/// Why a reopen that may continue elsewhere did not open.
#[derive(Debug)]
pub(crate) enum NotReopened {
    Failed(String),
    Continued(Continued),
}

fn continuation(records: &[PersistedEventRecord]) -> Option<Continued> {
    let last = records.iter().rev().find(|r| r.type_ == "agent_switch")?;
    let field = |key: &str| {
        last.payload[key]
            .as_str()
            .filter(|v| !v.is_empty())
            .map(str::to_string)
    };
    Some(Continued {
        session_id: field("newSessionId")?,
        config_id: field("toConfigId")?,
    })
}

impl AcpManager {
    /// Reopen a chat, or continue it in a fresh session when the agent never
    /// stored one for it.
    pub(crate) async fn reopen_or_continue(
        &self,
        call: ReopenCall,
    ) -> Result<SessionReopenOutcome, NotReopened> {
        let ReopenCall {
            load,
            agent_id,
            session_id,
            cwd,
            additional_directories: dirs,
            mcp_servers: mcp,
        } = call.clone();
        let reopened = if load {
            self.load_session(&agent_id, session_id, cwd, dirs, mcp)
                .await
        } else {
            self.resume_session(&agent_id, session_id, cwd, dirs, mcp)
                .await
        };
        let error = match reopened {
            Ok(outcome) => return Ok(outcome),
            Err(error) => error,
        };
        if !error.starts_with(ACP_RESOURCE_NOT_FOUND_PREFIX) || !self.offers(&agent_id, "codex") {
            return Err(NotReopened::Failed(error));
        }
        match self.continue_fresh(&call).await {
            Ok(Some(next)) => Err(NotReopened::Continued(next)),
            Ok(None) => Err(NotReopened::Failed(error)),
            Err(why) => {
                log::warn!(
                    "[acp-sessions] chat {} could not go on in a fresh session: {why}",
                    redact_session_id(&call.session_id.0)
                );
                Err(NotReopened::Failed(error))
            }
        }
    }

    async fn continue_fresh(&self, call: &ReopenCall) -> Result<Option<Continued>, String> {
        let Some(persistence) = self.persistence() else {
            return Ok(None);
        };
        let id = call.session_id.0.as_str();
        // Two clients that reopen at once get the same continuation.
        let _held = self.hold_unless_moving(None, &call.session_id).await;
        let Ok(source) = persistence.metadata(id) else {
            return Ok(None);
        };
        let Some(config_id) = self.agent_config_id(&call.agent_id) else {
            return Ok(None);
        };
        let same_agent =
            self.stable_agent_namespace(&call.agent_id)? == source.stable_agent_namespace;
        let home = source.kind == SessionKind::Quick && source.quick_chat_id.is_none();
        if !same_agent || home || source.discovered {
            return Ok(None);
        }
        if !matches!(crate::crew::reopen_home(id, &source.cwd).await, Ok(None)) {
            return Ok(None);
        }
        let _ = persistence.flush_session(id).await;
        let records = persistence
            .replay_after_async(id.to_string(), 0)
            .await
            .map_err(|e| e.to_string())?;
        if let Some(next) = continuation(&records) {
            return Ok(persistence
                .metadata(&next.session_id)
                .is_ok()
                .then_some(next));
        }
        if !has_no_real_turn(&records) {
            return Ok(None);
        }
        log::info!(
            "[acp-sessions] chat {} has no stored turn; continuing in a fresh session",
            redact_session_id(id)
        );
        let mcp = match &call.mcp_servers {
            Some(list) => list.clone(),
            None => self
                .mcp_servers_for_chat(id, Some(&call.agent_id))
                .await
                .unwrap_or_default(),
        };
        let made = self
            .new_session_with_context(
                &call.agent_id,
                call.cwd.clone(),
                mcp,
                SessionCreationContext {
                    project_id: source.project_id.clone(),
                    worktree_path: source.worktree_path.clone(),
                    worktree_branch: source.worktree_branch.clone(),
                    additional_directories: call.additional_directories.clone(),
                    quick_chat_id: source.quick_chat_id.clone(),
                    started_by: source.started_by.clone(),
                    ..SessionCreationContext::default()
                },
            )
            .await?;
        let next = Continued {
            session_id: made.session_id.0.clone(),
            config_id,
        };
        if let Err(error) = self.link(&persistence, call, &source, &next, made).await {
            let session = SessionId(next.session_id.clone());
            let _ = self.close_session(&call.agent_id, session).await;
            self.codex_agent.forget_chat_account(&next.session_id);
            let _ = persistence.delete_session(&next.session_id).await;
            return Err(error);
        }
        log::info!(
            "[acp-sessions] chat {} goes on in {}",
            redact_session_id(id),
            redact_session_id(&next.session_id)
        );
        Ok(Some(next))
    }

    async fn link(
        &self,
        persistence: &Arc<SessionPersistence>,
        call: &ReopenCall,
        source: &SessionMetadata,
        next: &Continued,
        made: NewSessionOutcome,
    ) -> Result<(), String> {
        let id = source.session_id.as_str();
        persistence
            .inherit_from(&next.session_id, source, None)
            .await
            .map_err(|e| e.to_string())?;
        let launched = self.agent_launch(&call.agent_id).map(|l| l.codex);
        self.codex_agent.inherit_chat_account(
            source.project_id.as_deref(),
            id,
            &next.session_id,
            launched.as_ref(),
        )?;
        let saved = self.saved_options(id).await;
        if !saved.is_empty() {
            let mut outcome = SessionReopenOutcome {
                modes: made.modes,
                models: made.models,
                config_options: made.config_options,
                answered_by_host: false,
                recovered_cwd: None,
            };
            self.restore_options(&call.agent_id, &made.session_id, &saved, &mut outcome)
                .await;
        } else if let Some(model) = source.model_id.clone() {
            let set = self.set_model(&call.agent_id, made.session_id.clone(), model);
            if let Err(error) = set.await {
                log::info!("[acp-sessions] the fresh session keeps its own model: {error}");
            }
        }
        // The failed reopen gave the writer back, and the marker needs one.
        let owner = Some(call.agent_id.0.as_str());
        let claim = persistence
            .reopen_writer_for(id, owner)
            .await
            .map_err(|e| e.to_string())?;
        let record = AgentSwitchRecord {
            session_id: id.to_string(),
            from_config_id: next.config_id.clone(),
            to_config_id: next.config_id.clone(),
            new_session_id: next.session_id.clone(),
            summary_text: troupe_protocol::ws::FRESH_SESSION_SUMMARY.to_string(),
        };
        let recorded = record_agent_switch(
            persistence,
            &self.sinks,
            call.agent_id.clone(),
            id.to_string(),
            record,
        )
        .await;
        persistence.release_claim(id, owner, claim).await;
        recorded
    }
}
