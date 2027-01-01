//! `Crew`, `CrewLookBack` and `CrewProjects` frames, answered by the host's group
//! conversations and its crew for the member whose chat is calling. Logs hold ids
//! and codes, never what is handed off, looked for or found.

use serde_json::{json, Value};

use super::HostPlanServer;
use crate::acp::host_mcp::crew_tools::{HandOffInput, LookBackInput, ProjectsInput};
use crate::acp::host_mcp::FrameReply;
use crate::crew::projects::AskError;
use crate::crew::rooms::model::{HandedOff, RoomError};
use crate::crew::rooms::{HandOffError, LookBack, LookBackError};

/// What the asker is told when its hand-off is queued.
const NOTE: &str =
    "You get the answer in a new turn. Finish your reply now. Do not wait or ask again.";

/// `crew_hand_off` from the chat `session_id`.
pub(super) async fn hand_off(session_id: &str, input: Option<HandOffInput>) -> FrameReply {
    let Some(input) = input else {
        return FrameReply::err("a crew frame needs who to ask, a title and a message");
    };
    let chat = session_id.to_string();
    // SQLite may wait for the disk, and this thread serves every chat.
    let answered = tokio::task::spawn_blocking(move || {
        let is_member =
            crate::crew::installed().is_some_and(|crew| crew.member_working_in(&chat).is_some());
        if !is_member {
            return Err(HandOffError::NotAMemberChat);
        }
        let rooms = crate::crew::rooms::installed().ok_or(RoomError::Unavailable)?;
        rooms.hand_off(&chat, &input.to, &input.title, &input.message)
    })
    .await;
    let session = crate::logging::redact_session_id(session_id);
    match answered {
        Ok(Ok(handed)) => reply(&handed),
        Ok(Err(error)) => {
            log::warn!(
                "[host-mcp] crew_hand_off refused for session {session}: {}",
                error.code()
            );
            if let HandOffError::Room(RoomError::Store(cause)) = &error {
                log::warn!("[host-mcp] the crew's store failed: {cause}");
            }
            refusal(error.code(), &error.to_string())
        }
        Err(error) => {
            log::error!("[host-mcp] crew_hand_off stopped for session {session}: {error}");
            refusal("internal", "the hand-off stopped")
        }
    }
}

impl HostPlanServer {
    /// Whether the chat `session_id` is the only one its agent works in. An
    /// agent may call with the tools of an earlier chat of its own. With more
    /// than one at work nobody can say which of them asks.
    pub(super) fn is_only_one_at_work(&self, agent_id: &str, session_id: &str) -> bool {
        let at_work = self.active_turns.routable(agent_id);
        at_work.len() == 1 && at_work.contains(session_id)
    }

    /// `crew_look_back` from the chat `session_id`.
    pub(super) async fn look_back(
        &self,
        agent_id: &str,
        session_id: &str,
        input: Option<LookBackInput>,
    ) -> FrameReply {
        let input = input.unwrap_or_default();
        let ask = LookBack {
            place: input.place,
            query: input.query,
            turn: input.turn,
            before: input.before,
        };
        // The answer of one chat is not for the others.
        let found = if self.is_only_one_at_work(agent_id, session_id) {
            look_back(session_id, ask).await
        } else {
            Err(LookBackError::NoTurn)
        };
        match found {
            Ok(text) => FrameReply::ok_with(Value::String(text)),
            Err(error) => {
                let session = crate::logging::redact_session_id(session_id);
                let code = error.code();
                log::warn!("[host-mcp] crew_look_back refused for session {session}: {code}");
                if let LookBackError::Room(RoomError::Store(cause)) = &error {
                    log::warn!("[host-mcp] the crew's store failed: {cause}");
                }
                refusal(code, &error.to_string())
            }
        }
    }

    /// `crew_projects` from the chat `session_id`.
    pub(super) async fn crew_projects(
        &self,
        agent_id: &str,
        session_id: &str,
        input: Option<ProjectsInput>,
    ) -> FrameReply {
        let found = match crate::crew::installed() {
            // The answer of one chat is not for the others.
            Some(_) if !self.is_only_one_at_work(agent_id, session_id) => Err(AskError::NoTurn),
            Some(crew) => {
                let asked = input.unwrap_or_default().project;
                crew.look_at_projects(session_id, asked).await
            }
            None => Err(AskError::NotAMemberChat),
        };
        match found {
            Ok(text) => FrameReply::ok_with(Value::String(text)),
            Err(error) => {
                let session = crate::logging::redact_session_id(session_id);
                let code = error.code();
                log::warn!("[host-mcp] crew_projects refused for session {session}: {code}");
                refusal(code, &error.to_string())
            }
        }
    }
}

async fn look_back(chat: &str, ask: LookBack) -> Result<String, LookBackError> {
    let is_member =
        crate::crew::installed().is_some_and(|crew| crew.member_working_in(chat).is_some());
    if !is_member {
        return Err(LookBackError::NotAMemberChat);
    }
    let rooms = crate::crew::rooms::installed().ok_or(RoomError::Unavailable)?;
    rooms.look_back(chat, ask).await
}

fn reply(handed: &HandedOff) -> FrameReply {
    if let Some(refused) = handed.refused {
        return refusal(
            &crate::automation::model::wire_name(&refused),
            refused.advice(),
        );
    }
    let Some(turn) = &handed.turn else {
        return refusal("internal", "the hand-off was not stored");
    };
    FrameReply::ok_with(json!({
        "turnId": turn.id,
        "to": turn.member_id,
        "state": turn.state,
        "hop": turn.hop,
        "hopCap": turn.hop_cap,
        "handOffsLeft": handed.left,
        "note": NOTE,
    }))
}

/// A refused call: the code, and `{code, message}` as the tool text.
pub(super) fn refusal(code: &str, message: &str) -> FrameReply {
    let text: Value = json!({ "code": code, "message": message });
    FrameReply {
        result: Some(text),
        ..FrameReply::err_code(code, message)
    }
}

#[cfg(test)]
#[path = "crew_tests.rs"]
mod tests;
