//! `Crew` frames, answered by the host's group conversations for the member
//! whose home chat is calling. Logs hold ids and codes, never what is handed
//! off.

use serde_json::{json, Value};

use crate::acp::host_mcp::crew_tools::HandOffInput;
use crate::acp::host_mcp::FrameReply;
use crate::crew::rooms::model::{HandedOff, RoomError};
use crate::crew::rooms::HandOffError;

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
            crate::crew::installed().is_some_and(|crew| crew.member_of_chat(&chat).is_some());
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
fn refusal(code: &str, message: &str) -> FrameReply {
    let text: Value = json!({ "code": code, "message": message });
    FrameReply {
        result: Some(text),
        ..FrameReply::err_code(code, message)
    }
}

#[cfg(test)]
#[path = "crew_tests.rs"]
mod tests;
