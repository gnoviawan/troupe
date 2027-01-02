//! Moving one chat to a new agent. The other chats of its old agent stay
//! where they are.

use super::supervisor::{scrub, Supervisor};
use super::{AccountRef, AntigravityLimitAction};
use crate::acp::config::{AgentId, SessionId};
use crate::acp::manager::HostMove;
use crate::acp::AntigravitySignInCheck;
use crate::logging::redact_session_id;

pub(super) use crate::acp::limit_runtime::Relaunch;

const LABEL: &str = "antigravity-limit";

/// One move of a chat to another account.
pub(super) struct Move {
    pub(super) from: AccountRef,
    pub(super) to: AccountRef,
    pub(super) notice: String,
    /// The chat's own choice before the supervisor saved `to` (`Some(None)`:
    /// it followed its project). `None` when the supervisor saved nothing.
    pub(super) undo: Option<Option<String>>,
}

impl Supervisor {
    pub(super) async fn move_chat(
        &mut self,
        session_id: &SessionId,
        project_id: &str,
        old_agent: &AgentId,
        change: Move,
    ) {
        let Move {
            from,
            to,
            notice,
            undo,
        } = change;
        let chat = redact_session_id(&session_id.0);
        let moving = self.acp.begin_host_move(session_id).await;
        match self.relaunch(&moving, session_id, Some(old_agent)).await {
            Ok(Relaunch::Done(agent_id)) => {
                self.emit(
                    session_id,
                    project_id,
                    AntigravityLimitAction::Switched {
                        from,
                        to,
                        from_agent_id: old_agent.0.clone(),
                        new_agent_id: agent_id.0.clone(),
                    },
                );
                self.send_notice(&agent_id, session_id, &notice).await;
            }
            Ok(Relaunch::HeldElsewhere(holder)) => {
                log::info!(
                    "[antigravity-limit] chat {chat} is open on agent {holder} now; left there"
                )
            }
            Err(reason) => {
                log::warn!(
                    "[antigravity-limit] chat {chat} did not continue on the new account: {}",
                    scrub(&reason, session_id)
                );
                if let Some(previous) = undo {
                    self.restore_choice(session_id, project_id, previous.as_deref(), &to.id)
                        .await;
                }
                self.emit(
                    session_id,
                    project_id,
                    AntigravityLimitAction::Failed { reason },
                );
            }
        }
        drop(moving);
    }

    /// Put back the chat's choice, unless someone changed it since the
    /// supervisor saved `saved`.
    pub(super) async fn restore_choice(
        &self,
        session_id: &SessionId,
        project_id: &str,
        previous: Option<&str>,
        saved: &str,
    ) {
        let chat = redact_session_id(&session_id.0);
        let restored = self
            .acp
            .antigravity_agent()
            .set_chat_account(
                project_id,
                &session_id.0,
                previous,
                Some(saved),
                AntigravitySignInCheck::Skip,
            )
            .await;
        match restored {
            Ok(true) => log::info!("[antigravity-limit] chat {chat} has its account back"),
            Ok(false) => {
                log::info!("[antigravity-limit] chat {chat} changed its account meanwhile; kept");
            }
            Err(error) => log::warn!(
                "[antigravity-limit] chat {chat} did not get its account back: {}",
                scrub(&error, session_id)
            ),
        }
    }

    pub(super) async fn relaunch(
        &self,
        moving: &HostMove,
        session_id: &SessionId,
        old_agent: Option<&AgentId>,
    ) -> Result<Relaunch, String> {
        crate::acp::limit_runtime::relaunch(&self.acp, moving, session_id, old_agent, LABEL).await
    }

    pub(super) async fn send_notice(
        &mut self,
        agent_id: &AgentId,
        session_id: &SessionId,
        notice: &str,
    ) {
        self.guard.continuing(&session_id.0);
        crate::acp::limit_runtime::send_notice(
            &self.acp,
            &self.relay,
            agent_id,
            session_id,
            notice,
            LABEL,
        )
        .await
    }
}
