//! A turn whose agent had lost the chat's session before it took the prompt, as
//! Claude does when its process died between two turns. Nothing of it ran, so it
//! is posted once more: that opens the chat again.

use std::sync::Arc;

use tokio_util::sync::CancellationToken;

use super::deliver::Went;
use super::{Outcome, RoomsEngine};
use crate::acp::host_mcp::chat_reader::saved_records;
use crate::acp::manager::strip_lost_tag;
use crate::crew::rooms::model::{chat_turn_again, End, Turn};

/// The records that a turn has which its agent did nothing for.
const ENDS: [&str; 5] = [
    "agent_error",
    "prompt_complete",
    "session_closed",
    "session_info_update",
    "local_title_generated",
];

impl RoomsEngine {
    /// Whether it is certain that nothing of `turn` ran, which `chat` had as
    /// `chat_turn` and which ended with `error`. The agent says so, and the chat
    /// has nothing of it. Not for the round of a job, which the job knows by the
    /// id it has in the chat: the job tries a failed round again by itself.
    pub(super) async fn never_ran(
        &self,
        turn: &Turn,
        (chat, chat_turn): (&str, &str),
        error: &str,
        cancel: &CancellationToken,
    ) -> bool {
        let is_over = || cancel.is_cancelled() || self.is_shutting_down();
        if strip_lost_tag(error).is_none() || turn.work_id.is_some() || is_over() {
            return false;
        }
        let Some(persistence) = self.acp.persistence() else {
            return false;
        };
        let records = match saved_records(&persistence, chat).await {
            Ok(records) => records,
            Err(error) => {
                log::warn!(
                    "[crew-rooms] whether turn {} ran is not known: {error:?}",
                    turn.id
                );
                return false;
            }
        };
        let prompt = records
            .iter()
            .rposition(|one| one.type_ == "user_prompt" && one.payload["turnId"] == chat_turn);
        prompt.is_some_and(|at| {
            let mut rest = records[at + 1..].iter();
            rest.all(|one| ENDS.contains(&one.type_.as_str())) && !is_over()
        })
    }

    /// Posts `turn`, which never ran, once more and no second time. The chat gets
    /// it under another id, because the first one is over there.
    pub(super) async fn once_more(
        self: &Arc<Self>,
        turn: &Turn,
        cancel: &CancellationToken,
    ) -> Outcome {
        if let Some(active) = self.active.lock().get_mut(&turn.id) {
            active.unsaved = None;
        }
        match self.store.never_ran(&turn.id) {
            Ok(Some(_)) => {}
            // Stopped meanwhile, which is saved already.
            Ok(None) => return Outcome::Ended(End::Stopped),
            Err(error) => {
                log::warn!("[crew-rooms] turn {} is not sent again: {error}", turn.id);
                return Outcome::Ended(End::Failed("turn_failed"));
            }
        }
        log::info!(
            "[crew-rooms] turn {} is posted once more: its agent had lost the chat",
            turn.id
        );
        let again = chat_turn_again(&turn.id);
        match self.try_in_chat(turn, &again, cancel).await {
            Went::Over(Outcome::Ended(end)) => Outcome::Ended(end),
            // Back in the queue it would be sent a third time.
            Went::Over(Outcome::Wait(_)) | Went::NeverRan => {
                Outcome::Ended(End::Failed("turn_failed"))
            }
        }
    }
}
