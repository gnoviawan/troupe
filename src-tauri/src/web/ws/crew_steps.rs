//! `crew_turn_steps`: the tools a member used in one turn of a group
//! (`crate::crew::rooms`), read from its chat when somebody opens the turn.

use super::*;
use crate::crew::rooms::model::RoomError;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StepsPayload {
    turn_id: String,
}

pub(super) async fn handle_crew_turn_steps(id: String, payload: &Value) -> WsReply {
    match turn_steps(payload).await {
        Ok(value) => WsReply::ok(id, Some(value)),
        Err(error) => {
            info!("[crew-rooms] crew_turn_steps refused: {}", error.code());
            WsReply::err_with_code(id, error.code(), error.to_string())
        }
    }
}

async fn turn_steps(payload: &Value) -> Result<Value, RoomError> {
    let parsed = StepsPayload::deserialize(payload)
        .map_err(|error| RoomError::Invalid(format!("malformed payload (want turnId): {error}")))?;
    let rooms = crate::crew::rooms::installed().ok_or(RoomError::Unavailable)?;
    let steps = rooms.turn_steps(&parsed.turn_id).await?;
    Ok(json!({ "steps": steps }))
}
