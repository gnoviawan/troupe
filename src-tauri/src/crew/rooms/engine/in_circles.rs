//! What the host does about a member that goes in circles
//! ([`crate::crew::circles`]): it tells the member, and then stops its turn.

use std::sync::Arc;

use agent_client_protocol::schema::v1::{ContentBlock, TextContent};

use super::RoomsEngine;
use crate::acp::chat_turn::live_owner;
use crate::acp::manager::STEERING_UNSUPPORTED;
use crate::acp::{AcpManager, AgentId, SessionId, SteerResult};
use crate::crew::another_ai::works_beside;
use crate::crew::circles::Again;
use crate::crew::rooms::text::same_step;
use crate::web::steer_turn::STEER_REPLY_TIMEOUT;

impl RoomsEngine {
    /// The person wrote into the turn that `chat` runs. What the member does
    /// from here on is an answer to that, and no longer the same again.
    pub(crate) fn person_adds(&self, chat: &str) {
        self.sink.begins_anew(chat);
    }

    /// The turn that `chat` runs now did the same step again and again. Nothing
    /// happens when something else works there too: it may wait for that.
    pub(in crate::crew::rooms) fn same_again(&self, chat: &str, again: Again) {
        let turn = self.sink.running_turn(chat);
        let (Some(turn), Some(runtime)) = (turn, self.runtime.get()) else {
            return;
        };
        let (acp, sink) = (self.acp.clone(), Arc::clone(&self.sink));
        let chat = SessionId(chat.to_string());
        runtime.spawn(async move {
            let Some(agent) = works_alone(&acp, &chat).await else {
                return;
            };
            // Another turn has nothing to do with it.
            if sink.running_turn(&chat.0).as_ref() != Some(&turn) {
                return;
            }
            match again {
                Again::Tell => tell_same_step(&acp, &agent, chat, turn).await,
                Again::Stop(times) => match acp.stop_in_circles(&agent, chat, turn, times).await {
                    Ok(true) => log::info!("[crew-rooms] the same step {times} times: stopped"),
                    Ok(false) => {}
                    Err(_) => log::warn!("[crew-rooms] the same step again and again: not stopped"),
                },
            }
        });
    }
}

/// Tells the member in the middle of `turn`, which `chat` runs, when its AI can
/// hear it there. These are no words of the person: nothing of it is saved, and
/// the count goes on.
async fn tell_same_step(acp: &AcpManager, agent: &AgentId, chat: SessionId, turn: String) {
    let words = vec![ContentBlock::Text(TextContent::new(same_step()))];
    let told = acp.steer_prompt(agent, chat, Some(turn), words);
    let told = tokio::time::timeout(STEER_REPLY_TIMEOUT, told).await;
    match told.unwrap_or_else(|_| Err("no reply".to_string())) {
        Ok(SteerResult::Injected { .. }) => {
            log::info!("[crew-rooms] the same step again: the member was told");
        }
        Ok(SteerResult::PromptRequired { .. }) => {}
        Err(error) if error.starts_with(STEERING_UNSUPPORTED) => {}
        Err(_) => log::warn!("[crew-rooms] the same step again: the member was not told"),
    }
}

/// The agent of `chat`, unless something works there beside the turn.
async fn works_alone(acp: &AcpManager, chat: &SessionId) -> Option<AgentId> {
    let agent = live_owner(acp, chat).await?;
    let now = acp.agent_activity(&agent).await;
    if now.is_ok_and(|now| works_beside(&now)) {
        log::info!("[crew-rooms] the same step again: something works beside");
        return None;
    }
    Some(agent)
}
