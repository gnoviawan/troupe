//! Group conversations over `/ws` (`crate::crew::rooms`): a page of a
//! transcript, a person's message, and stopping or repeating a turn. Changes
//! reach watchers through the `groups` and `group:<id>` scopes of the `crew`
//! watch.

use super::*;
use crate::crew::rooms::model::{Entry, RoomError, DEFAULT_PAGE, MAX_PAGE};
use crate::crew::rooms::RoomsEngine;
use crate::crew::CrewError;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MessagesPayload {
    group_id: String,
    before: Option<i64>,
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SendPayload {
    group_id: String,
    text: String,
    mentions: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StopPayload {
    turn_id: Option<String>,
    request_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RetryPayload {
    turn_id: String,
}

/// The reply when the transcripts did not open on this host.
pub(super) fn unavailable(id: String) -> WsReply {
    let error = RoomError::Unavailable;
    WsReply::err_with_code(id, error.code(), error.to_string())
}

/// `crew_group_messages`, `crew_group_send`, `crew_turn_stop` and
/// `crew_turn_retry`. What a command stored keeps its id, so a resend after a
/// restart does nothing twice.
pub(super) fn handle_crew_rooms(id: String, request: &WsRequest) -> WsReply {
    let (payload, command) = (&request.payload, request.command_id.as_deref());
    let request = request.type_.as_str();
    let Some(crew) = crate::crew::installed() else {
        return WsReply::err(
            id,
            WsErrorCode::Unsupported,
            "Crew is not available on this host",
        );
    };
    let Some(rooms) = crate::crew::rooms::installed() else {
        return unavailable(id);
    };
    let answer = match request {
        "crew_group_messages" => messages(&crew, &rooms, payload),
        "crew_group_send" => send(&rooms, payload, command),
        "crew_turn_stop" => stop(&rooms, payload),
        "crew_turn_retry" => retry(&rooms, payload, command),
        _ => {
            return WsReply::err(
                id,
                WsErrorCode::Unsupported,
                format!("unknown request `{request}`"),
            )
        }
    };
    match answer {
        Ok(value) => WsReply::ok(id, Some(value)),
        Err(error) => {
            info!("[crew-rooms] {request} refused: {}", error.code());
            if let RoomError::Store(cause) = &error {
                log::warn!("[crew-rooms] the store failed: {cause}");
            }
            WsReply::err_with_code(id, error.code(), error.to_string())
        }
    }
}

fn parse<T: serde::de::DeserializeOwned>(payload: &Value, want: &str) -> Result<T, RoomError> {
    serde_json::from_value(payload.clone())
        .map_err(|error| RoomError::Invalid(format!("malformed payload (want {want}): {error}")))
}

fn messages(
    crew: &crate::crew::CrewStore,
    rooms: &RoomsEngine,
    payload: &Value,
) -> Result<Value, RoomError> {
    let parsed: MessagesPayload = parse(payload, "groupId, before?, limit?")?;
    let limit = parsed.limit.unwrap_or(DEFAULT_PAGE);
    if !(1..=MAX_PAGE).contains(&limit) {
        return Err(RoomError::Invalid(format!(
            "limit must be between 1 and {MAX_PAGE}"
        )));
    }
    if crew.state().group(&parsed.group_id).is_none() {
        return Err(CrewError::UnknownGroup(parsed.group_id).into());
    }
    let page = rooms.store().page(&parsed.group_id, parsed.before, limit)?;
    Ok(json!({ "entries": page.entries, "hasMore": page.has_more }))
}

fn send(rooms: &RoomsEngine, payload: &Value, command: Option<&str>) -> Result<Value, RoomError> {
    let parsed: SendPayload = parse(payload, "groupId, text, mentions")?;
    let entries = rooms.send(&parsed.group_id, &parsed.text, &parsed.mentions, command)?;
    Ok(json!({ "entries": entries }))
}

/// The reply of a send or retry that ran before, from what it stored.
pub(super) fn stored_reply(request: &str, payload: &Value, command: &str) -> Option<Value> {
    let rooms = crate::crew::rooms::installed()?;
    let id = |key: &str| payload.get(key).and_then(Value::as_str);
    if request == "crew_group_send" {
        let entries = rooms.store().sent(id("groupId")?, command).ok()?;
        return (!entries.is_empty()).then(|| json!({ "entries": entries }));
    }
    let turn = rooms.store().retried(id("turnId")?, command).ok()??;
    Some(json!({ "turn": Entry::Turn(Box::new(turn)) }))
}

fn stop(rooms: &RoomsEngine, payload: &Value) -> Result<Value, RoomError> {
    let parsed: StopPayload = parse(payload, "one of turnId, requestId")?;
    let stopped = match (parsed.turn_id, parsed.request_id) {
        (Some(turn), None) => rooms.stop_turn(&turn)?,
        (None, Some(request)) => rooms.stop_request(&request)?,
        _ => {
            return Err(RoomError::Invalid(
                "send exactly one of turnId and requestId".to_string(),
            ))
        }
    };
    Ok(json!({ "stopped": stopped }))
}

fn retry(rooms: &RoomsEngine, payload: &Value, command: Option<&str>) -> Result<Value, RoomError> {
    let parsed: RetryPayload = parse(payload, "turnId")?;
    let turn = Entry::Turn(Box::new(rooms.retry(&parsed.turn_id, command)?));
    Ok(json!({ "turn": turn }))
}

#[cfg(test)]
#[path = "crew_rooms_tests.rs"]
mod tests;
