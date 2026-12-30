//! Stops the turn of a member that goes in circles ([`crate::crew::circles`]).

use super::RoomsEngine;
use crate::acp::chat_turn::live_owner;
use crate::acp::SessionId;
use crate::crew::another_ai::works_beside;

impl RoomsEngine {
    /// The person wrote into the turn that `chat` runs. What the member does
    /// from here on is an answer to that, and no longer the same again.
    pub(crate) fn person_adds(&self, chat: &str) {
        self.sink.begins_anew(chat);
    }

    /// Ends the turn that `chat` runs now, where the member did the same step
    /// `times` times in a row, unless something else works there too. Its end says why, and everyone reads it from that.
    pub(in crate::crew::rooms) fn stop_in_circles(&self, chat: &str, times: u32) {
        let turn = self.sink.running_turn(chat);
        let (Some(turn), Some(runtime)) = (turn, self.runtime.get()) else {
            return;
        };
        let acp = self.acp.clone();
        let chat = SessionId(chat.to_string());
        runtime.spawn(async move {
            let Some(agent) = live_owner(&acp, &chat).await else {
                return;
            };
            // It may wait for that.
            let now = acp.agent_activity(&agent).await;
            if now.is_ok_and(|now| works_beside(&now)) {
                log::info!("[crew-rooms] the same step {times} times: something works beside");
                return;
            }
            match acp.stop_in_circles(&agent, chat, turn, times).await {
                Ok(true) => log::info!("[crew-rooms] the same step {times} times: stopped"),
                Ok(false) => {}
                Err(_) => log::warn!("[crew-rooms] the same step again and again: not stopped"),
            }
        });
    }
}
