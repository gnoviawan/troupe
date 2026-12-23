//! What happens in a member's chat during a turn: whether its group has the
//! member ask first, the question it waits on, and the steps it took.

use serde_json::{json, Value};

use super::{RoomError, RoomsEngine};
use crate::acp::host_mcp::chat_reader::{turn_records, ReadChatError};
use crate::acp::orchestrator::SubagentApprovals;
use crate::crew::follow_up::EDIT_TURN;
use crate::crew::rooms::installed;
use crate::crew::rooms::model::turn_of_chat_turn;
use crate::crew::rooms::steps::{steps, Step};

/// Whether a member asks in the chat turn `turn_id` even when it is allowed
/// everything: the turn is for a group that has its members ask first, or
/// what the group says cannot be read.
#[must_use]
pub fn asks_first(turn_id: &str) -> bool {
    // An edited draft goes to the member as the user's own message.
    if turn_id.starts_with(EDIT_TURN) {
        return false;
    }
    turn_of_chat_turn(turn_id)
        .is_some_and(|turn| installed().is_none_or(|rooms| rooms.turn_asks_first(turn)))
}

/// The id of the turn `chat` runs. A sub-agent that outlives the turn it was
/// started in gets the one its chat is on now.
#[must_use]
pub fn chat_turn_of(chat: &str) -> Option<String> {
    installed()?.sink.running_turn(chat)
}

impl RoomsEngine {
    fn turn_asks_first(&self, id: &str) -> bool {
        let turn = match self.store.turn(id) {
            Ok(Some(turn)) => turn,
            Ok(None) => {
                log::warn!("[crew-rooms] turn {id} is not there; its member asks");
                return true;
            }
            Err(error) => {
                log::warn!("[crew-rooms] turn {id} could not be read; its member asks: {error}");
                return true;
            }
        };
        let Some(group) = turn.group_id else {
            return false;
        };
        self.crew
            .state()
            .group(&group)
            .is_none_or(|group| group.approvals != SubagentApprovals::AllowAll)
    }

    /// A question was raised, answered or withdrawn in `chat`: the turn it
    /// runs shows the oldest one that waits.
    pub(crate) fn question_changed(&self, chat: &str) {
        let Some(running) = self.sink.running_turn(chat) else {
            return;
        };
        let Some(turn) = turn_of_chat_turn(&running) else {
            return;
        };
        let changed = {
            // Whoever stores last has read last.
            let _one_at_a_time = self.questions.lock();
            let waiting = self
                .relay
                .question_rendezvous()
                .and_then(|questions| questions.pending_requests(chat).into_iter().next());
            let question = waiting.as_ref().map(question);
            self.store.set_question(turn, question.as_ref())
        };
        match changed {
            Ok(Some(changed)) => self.send_changes(&[changed]),
            Ok(None) => {}
            Err(error) => {
                log::warn!("[crew-rooms] the question of turn {turn} was not saved: {error}");
            }
        }
    }

    /// The tools the member used in the turn `id`, oldest first, as far as
    /// its chat has saved them. None when the chat is gone.
    pub async fn turn_steps(&self, id: &str) -> Result<Vec<Step>, RoomError> {
        let turn = self.store.turn(id)?.ok_or(RoomError::TurnNotFound)?;
        let (Some(chat), Some(chat_turn), Some(persistence)) =
            (turn.chat_id, turn.chat_turn_id, self.acp.persistence())
        else {
            return Ok(Vec::new());
        };
        match turn_records(&persistence, &chat, &chat_turn).await {
            Ok(records) => Ok(steps(&records)),
            Err(ReadChatError::NotFound) => Ok(Vec::new()),
            Err(ReadChatError::Failed(error)) => {
                log::warn!("[crew-rooms] the steps of turn {id} could not be read: {error}");
                Err(RoomError::Unavailable)
            }
        }
    }
}

/// A `question_request` as a turn shows it. An option has a `value` when that
/// is not its label: it is what an answer sends.
fn question(request: &Value) -> Value {
    let options = request["options"].as_array();
    let options = options.map_or(&[][..], Vec::as_slice);
    let several = request["multiSelect"].as_bool().unwrap_or(false)
        || options
            .iter()
            .any(|option| option["cardinality"] == "multi");
    let shown: Vec<Value> = options
        .iter()
        .map(|option| {
            let mut shown = json!({ "label": option["label"] });
            if option["description"].is_string() {
                shown["description"] = option["description"].clone();
            }
            if option["value"].is_string() && option["value"] != option["label"] {
                shown["value"] = option["value"].clone();
            }
            shown
        })
        .collect();
    json!({
        "questionId": request["questionId"],
        "agentId": request["agentId"],
        "text": request["question"],
        "options": shown,
        "multiSelect": several,
        "allowFreeText": request["allowFreeText"].as_bool().unwrap_or(false),
    })
}

#[cfg(test)]
#[path = "in_chat_tests.rs"]
mod tests;
