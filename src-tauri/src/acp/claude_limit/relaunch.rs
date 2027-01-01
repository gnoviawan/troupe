//! Moving one chat to a new agent. The other chats of its old agent stay
//! where they are.

use std::time::SystemTime;

use super::supervisor::{epoch_secs, scrub, Supervisor};
use super::{AccountRef, ClaudeLimitAction};
use crate::acp::claude_limit::schedule::ScheduledResume;
use crate::acp::config::{AgentId, SessionId};
use crate::acp::limit_runtime::{next_step, NextStep, NotTaken};
use crate::acp::manager::{HostMove, PromptAcceptHook};
use crate::logging::redact_session_id;

pub(super) use crate::acp::limit_runtime::Relaunch;

const LABEL: &str = "claude-limit";

impl Supervisor {
    pub(super) async fn move_chat(
        &mut self,
        session_id: &SessionId,
        project_id: &str,
        old_agent: &AgentId,
        from: AccountRef,
        to: AccountRef,
        notice: String,
    ) {
        let chat = redact_session_id(&session_id.0);
        let turn_mark = self.clock.now();
        let account_id = Some(to.id.clone());
        let moving = self.acp.begin_host_move(session_id).await;
        match self.relaunch(&moving, session_id, Some(old_agent)).await {
            Ok(Relaunch::Done(agent_id)) => {
                self.emit(
                    session_id,
                    project_id,
                    ClaudeLimitAction::Switched {
                        from,
                        to,
                        from_agent_id: old_agent.0.clone(),
                        new_agent_id: agent_id.0.clone(),
                    },
                );
                let taken = self.send_notice(&agent_id, session_id, &notice, None).await;
                if let Err(why) = taken {
                    let resume = ScheduledResume {
                        session_id: session_id.0.clone(),
                        project_id: project_id.to_string(),
                        at: epoch_secs(SystemTime::now()),
                        account_id,
                        window: None,
                        turn_mark,
                        retry: None,
                    };
                    self.did_not_go_on(resume, notice, why);
                }
            }
            Ok(Relaunch::HeldElsewhere(holder)) => {
                log::info!("[claude-limit] chat {chat} is open on agent {holder} now; left there")
            }
            Err(reason) => {
                log::warn!(
                    "[claude-limit] chat {chat} did not continue on the new account: {}",
                    scrub(&reason, session_id)
                );
                self.emit(session_id, project_id, ClaudeLimitAction::Failed { reason });
            }
        }
        drop(moving);
    }

    /// Take the chat off `old_agent` and open it on a new agent started from
    /// its recipe with the chat's Account. `moving` holds the chat.
    pub(super) async fn relaunch(
        &self,
        moving: &HostMove,
        session_id: &SessionId,
        old_agent: Option<&AgentId>,
    ) -> Result<Relaunch, String> {
        crate::acp::limit_runtime::relaunch(&self.acp, moving, session_id, old_agent, LABEL).await
    }

    /// Start the continuation turn and return once the agent accepted it, so
    /// a client that waited for the move finds the chat busy on the new agent.
    pub(super) async fn send_notice(
        &self,
        agent_id: &AgentId,
        session_id: &SessionId,
        notice: &str,
        on_taken: Option<PromptAcceptHook>,
    ) -> Result<(), NotTaken> {
        crate::acp::limit_runtime::send_notice(
            &self.acp,
            &self.relay,
            agent_id,
            session_id,
            notice,
            LABEL,
            on_taken,
        )
        .await
    }

    /// The chat of `resume` did not take the turn with `notice`: it is tried
    /// again, or its clients are told why it does not go on.
    pub(super) fn did_not_go_on(&mut self, resume: ScheduledResume, notice: String, why: NotTaken) {
        let session_id = SessionId(resume.session_id.clone());
        let project_id = resume.project_id.clone();
        let action = match next_step(resume, notice, why, epoch_secs(SystemTime::now())) {
            NextStep::TryAgain(resume) => {
                let at = resume.at * 1000;
                self.hold_recipe(&session_id.0);
                self.schedule.insert(resume);
                ClaudeLimitAction::ResumeScheduled { at }
            }
            NextStep::Cancelled => {
                self.release_recipe(&session_id.0);
                ClaudeLimitAction::ResumeCancelled
            }
            NextStep::Failed(reason) => {
                self.release_recipe(&session_id.0);
                ClaudeLimitAction::Failed { reason }
            }
        };
        self.emit(&session_id, &project_id, action);
    }
}
