//! Group conversations over `/ws` (`crate::crew::rooms`): a page of a
//! transcript, a person's message, the hand-offs between members, and
//! stopping, repeating or continuing a turn. Changes reach watchers through
//! the `groups` and `group:<id>` scopes of the `crew` watch.

use troupe_crew_words::talks::{Talk, UnseenTalk};

use super::*;
use crate::crew::rooms::model::{Entry, RoomError, Turn, Wrote, DEFAULT_PAGE, MAX_PAGE};
use crate::crew::rooms::{RoomsEngine, Upload};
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
    /// The ids of files sent before with `crew_group_file`.
    #[serde(default)]
    files: Vec<String>,
    /// The person begins a new topic with it.
    #[serde(default)]
    new_topic: bool,
    /// Who wrote the words, if not the person. A value that is not known here
    /// says that as well.
    #[serde(default)]
    written_by: Option<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FilePayload {
    group_id: String,
    file_id: String,
    name: String,
    mime_type: String,
    size: u64,
    offset: u64,
    data: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MarkReadPayload {
    group_id: String,
    rev: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TalkSeenPayload {
    member_id: Option<String>,
    group_id: Option<String>,
    rev: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StopPayload {
    turn_id: Option<String>,
    request_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TakeBackPayload {
    group_id: String,
    message_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TurnPayload {
    turn_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HandOffsPayload {
    member_id: Option<String>,
    before: Option<i64>,
    limit: Option<usize>,
}

/// The reply when the transcripts did not open on this host.
pub(super) fn unavailable(id: String) -> WsReply {
    let error = RoomError::Unavailable;
    WsReply::err_with_code(id, error.code(), error.to_string())
}

fn no_crew(id: String) -> WsReply {
    let message = "Crew is not available on this host";
    WsReply::err(id, WsErrorCode::Unsupported, message)
}

/// `crew_group_messages`, `crew_group_send`, `crew_group_mark_read`,
/// `crew_talk_seen`, `crew_message_take_back`, `crew_turn_stop`, `crew_turn_retry`,
/// `crew_turn_continue` and `crew_handoffs`. What a command stored keeps its id, so a resend after a
/// restart does nothing twice.
pub(super) fn handle_crew_rooms(id: String, request: &WsRequest) -> WsReply {
    let (payload, command) = (&request.payload, request.command_id.as_deref());
    let request = request.type_.as_str();
    let Some(crew) = crate::crew::installed() else {
        return no_crew(id);
    };
    let Some(rooms) = crate::crew::rooms::installed() else {
        return unavailable(id);
    };
    let answer = match request {
        "crew_group_messages" => messages(&crew, &rooms, payload),
        "crew_group_send" => send(&rooms, payload, command),
        "crew_group_mark_read" => mark_read(&rooms, payload),
        "crew_talk_seen" => talk_seen(&rooms, payload),
        "crew_message_take_back" => take_back(&rooms, payload),
        "crew_turn_stop" => stop(&rooms, payload),
        "crew_turn_retry" => parse(payload, "turnId")
            .and_then(|turn: TurnPayload| turn_value(rooms.retry(&turn.turn_id, command)?)),
        "crew_turn_continue" => parse(payload, "turnId")
            .and_then(|turn: TurnPayload| turn_value(rooms.go_on(&turn.turn_id, command)?)),
        "crew_handoffs" => hand_offs(&rooms, payload),
        _ => {
            return WsReply::err(
                id,
                WsErrorCode::Unsupported,
                format!("unknown request `{request}`"),
            )
        }
    };
    reply(id, request, answer)
}

/// `crew_group_file`, on a thread that may wait: a part is decoded and written,
/// and with the last one the whole file is looked at, up to 10 MB.
pub(super) async fn take_group_file(id: String, payload: Value) -> WsReply {
    if crate::crew::installed().is_none() {
        return no_crew(id);
    }
    let Some(rooms) = crate::crew::rooms::installed() else {
        return unavailable(id);
    };
    let taking = tokio::task::spawn_blocking(move || take_file(&rooms, &payload));
    let answer = taking.await.unwrap_or_else(|error| {
        log::error!("[crew-rooms] a file was not taken: {error}");
        Err(RoomError::Unavailable)
    });
    reply(id, "crew_group_file", answer)
}

fn reply(id: String, request: &str, answer: Result<Value, RoomError>) -> WsReply {
    match answer {
        Ok(value) => WsReply::ok(id, Some(value)),
        Err(error) => {
            info!("[crew-rooms] {request} refused: {}", error.code());
            match &error {
                RoomError::Store(cause) => log::warn!("[crew-rooms] the store failed: {cause}"),
                RoomError::Disk(cause) => {
                    log::warn!("[crew-rooms] a file was not saved: {}", cause.kind());
                }
                _ => {}
            }
            WsReply::err_with_code(id, error.code(), error.to_string())
        }
    }
}

fn parse<T: serde::de::DeserializeOwned>(payload: &Value, want: &str) -> Result<T, RoomError> {
    T::deserialize(payload)
        .map_err(|error| RoomError::Invalid(format!("malformed payload (want {want}): {error}")))
}

fn messages(
    crew: &crate::crew::CrewStore,
    rooms: &RoomsEngine,
    payload: &Value,
) -> Result<Value, RoomError> {
    let parsed: MessagesPayload = parse(payload, "groupId, before?, limit?")?;
    let limit = page_limit(parsed.limit)?;
    if crew.state().group(&parsed.group_id).is_none() {
        return Err(CrewError::UnknownGroup(parsed.group_id).into());
    }
    let page = rooms.store().page(&parsed.group_id, parsed.before, limit)?;
    Ok(json!({
        "entries": page.entries,
        "hasMore": page.has_more,
        "olderTurns": page.older_turns,
    }))
}

fn page_limit(asked: Option<usize>) -> Result<usize, RoomError> {
    let limit = asked.unwrap_or(DEFAULT_PAGE);
    if !(1..=MAX_PAGE).contains(&limit) {
        return Err(RoomError::Invalid(format!(
            "limit must be between 1 and {MAX_PAGE}"
        )));
    }
    Ok(limit)
}

fn hand_offs(rooms: &RoomsEngine, payload: &Value) -> Result<Value, RoomError> {
    let parsed: HandOffsPayload = parse(payload, "memberId?, before?, limit?")?;
    let limit = page_limit(parsed.limit)?;
    let turns = rooms
        .store()
        .hand_offs(parsed.member_id.as_deref(), parsed.before, limit)?;
    let turns: Vec<Entry> = turns.into_iter().map(entry).collect();
    Ok(json!({ "turns": turns }))
}

fn send(rooms: &RoomsEngine, payload: &Value, command: Option<&str>) -> Result<Value, RoomError> {
    let parsed: SendPayload = parse(
        payload,
        "groupId, text, mentions, files?, newTopic?, writtenBy?",
    )?;
    let entries = rooms.send_message(Wrote {
        group: &parsed.group_id,
        text: &parsed.text,
        mentions: &parsed.mentions,
        files: &parsed.files,
        command,
        via: None,
        new_topic: parsed.new_topic,
        of_ai: parsed.written_by.is_some(),
    })?;
    Ok(json!({ "entries": entries }))
}

fn take_file(rooms: &RoomsEngine, payload: &Value) -> Result<Value, RoomError> {
    let want = "groupId, fileId, name, mimeType, size, offset, data";
    let parsed: FilePayload = parse(payload, want)?;
    let received = rooms.take_part(&Upload {
        group: &parsed.group_id,
        id: &parsed.file_id,
        name: &parsed.name,
        mime_type: &parsed.mime_type,
        size: parsed.size,
        offset: parsed.offset,
        data: &parsed.data,
    })?;
    let mut answer = json!({ "received": received.bytes });
    if let Some(file) = received.file {
        answer["file"] = json!(file);
    }
    Ok(answer)
}

/// The reply of a command that ran before, from what it stored.
pub(super) fn stored_reply(request: &str, payload: &Value, command: &str) -> Option<Value> {
    let rooms = crate::crew::rooms::installed()?;
    let id = |key: &str| payload.get(key).and_then(Value::as_str);
    if request == "crew_group_send" {
        let entries = rooms.store().sent(id("groupId")?, command).ok()?;
        return (!entries.is_empty()).then(|| json!({ "entries": entries }));
    }
    if request == "crew_work_answer" {
        return super::crew_works::stored_answer(&rooms, id("workId")?, command);
    }
    let turn = id("turnId")?;
    let turn = match request {
        "crew_turn_continue" => rooms.store().went_on(turn, command),
        _ => rooms.store().retried(turn, command),
    };
    Some(json!({ "turn": entry(turn.ok()??) }))
}

fn mark_read(rooms: &RoomsEngine, payload: &Value) -> Result<Value, RoomError> {
    let parsed: MarkReadPayload = parse(payload, "groupId, rev")?;
    let read_rev = rooms.mark_read(&parsed.group_id, parsed.rev)?;
    Ok(json!({ "groupId": parsed.group_id, "readRev": read_rev }))
}

fn talk_seen(rooms: &RoomsEngine, payload: &Value) -> Result<Value, RoomError> {
    let what = "rev and one of memberId, groupId";
    let parsed: TalkSeenPayload = parse(payload, what)?;
    let talk = match (parsed.member_id, parsed.group_id) {
        (Some(member), None) => Talk::Member(member),
        (None, Some(group)) => Talk::Group(group),
        _ => return Err(RoomError::Invalid(format!("send {what}"))),
    };
    let at = UnseenTalk::up_to(talk, parsed.rev);
    Ok(json!({ "seen": rooms.talk_seen(&at)? }))
}

fn take_back(rooms: &RoomsEngine, payload: &Value) -> Result<Value, RoomError> {
    let parsed: TakeBackPayload = parse(payload, "groupId, messageId")?;
    let read_by: Vec<Value> = rooms
        .take_back(&parsed.group_id, &parsed.message_id)?
        .into_iter()
        .map(|by| json!({ "memberId": by.id, "memberName": by.name }))
        .collect();
    Ok(json!({ "takenBack": read_by.is_empty(), "readBy": read_by }))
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

/// A turn with its `kind`, as in a transcript.
fn entry(turn: Turn) -> Entry {
    Entry::Turn(Box::new(turn.as_told()))
}

fn turn_value(turn: Turn) -> Result<Value, RoomError> {
    Ok(json!({ "turn": entry(turn) }))
}

#[cfg(test)]
#[path = "crew_rooms_tests.rs"]
mod tests;
