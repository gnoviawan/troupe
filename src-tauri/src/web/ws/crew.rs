//! Crew WS handlers: read the record (`crew_list`) and change it
//! (`crew_member_upsert`, `crew_member_let_go`, `crew_group_upsert`,
//! `crew_group_delete`, `crew_set_paused`). Each answers the Crew view;
//! each change also reaches every `crew` watcher (see [`crate::crew`]).
//! `crew_member_open_chat` answers the member's home chat, opening it
//! first when there is none.

use super::*;
use crate::crew::{CrewError, CrewGroup, CrewMember, CrewStore, CrewView};

fn no_crew(id: String) -> WsReply {
    WsReply::err(
        id,
        WsErrorCode::Unsupported,
        "Crew is not available on this host",
    )
}

fn view_reply(id: String, result: Result<CrewView, CrewError>, request: &str) -> WsReply {
    match result {
        Ok(view) => WsReply::ok(id, Some(crate::crew::view_value(&view))),
        Err(error) => {
            info!("[crew] {request} refused: {error}");
            WsReply::err_with_code(id, error.code(), error.to_string())
        }
    }
}

fn parse<T: serde::de::DeserializeOwned>(
    id: &str,
    payload: &Value,
    request: &str,
    want: &str,
) -> Result<T, Box<WsReply>> {
    serde_json::from_value(payload.clone()).map_err(|error| {
        Box::new(WsReply::err_with_code(
            id.to_string(),
            "VALIDATION_ERROR",
            format!("malformed {request} payload (want {want}): {error}"),
        ))
    })
}

/// Run `change` on the installed store and answer the view.
fn with_store(
    id: String,
    request: &str,
    change: impl FnOnce(&CrewStore) -> Result<CrewView, CrewError>,
) -> WsReply {
    let Some(store) = crate::crew::installed() else {
        return no_crew(id);
    };
    let result = change(&store);
    view_reply(id, result, request)
}

/// `crew_list` → the Crew view.
pub(super) fn handle_crew_list(id: String) -> WsReply {
    with_store(id, "crew_list", |store| Ok(store.view()))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct MemberUpsertPayload {
    member: CrewMember,
    /// The new ROLE.md text; omitted keeps the file as it is.
    #[serde(default)]
    role: Option<String>,
}

/// `crew_member_upsert` `{ member, role? }` → the view.
pub(super) fn handle_crew_member_upsert(id: String, payload: &Value) -> WsReply {
    let parsed: MemberUpsertPayload =
        match parse(&id, payload, "crew_member_upsert", "member, role?") {
            Ok(parsed) => parsed,
            Err(reply) => return *reply,
        };
    with_store(id, "crew_member_upsert", |store| {
        store.upsert_member(parsed.member, parsed.role)
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct MemberLetGoPayload {
    member_id: String,
}

/// `crew_member_let_go` `{ memberId }` → the view. An unknown member is
/// `not_found`.
pub(super) fn handle_crew_member_let_go(id: String, payload: &Value) -> WsReply {
    let parsed: MemberLetGoPayload = match parse(&id, payload, "crew_member_let_go", "memberId") {
        Ok(parsed) => parsed,
        Err(reply) => return *reply,
    };
    with_store(id, "crew_member_let_go", |store| {
        store.let_go(&parsed.member_id)
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct GroupUpsertPayload {
    group: CrewGroup,
}

/// `crew_group_upsert` `{ group }` → the view.
pub(super) fn handle_crew_group_upsert(id: String, payload: &Value) -> WsReply {
    let parsed: GroupUpsertPayload = match parse(&id, payload, "crew_group_upsert", "group") {
        Ok(parsed) => parsed,
        Err(reply) => return *reply,
    };
    with_store(id, "crew_group_upsert", |store| {
        store.upsert_group(parsed.group)
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct GroupDeletePayload {
    group_id: String,
}

/// `crew_group_delete` `{ groupId }` → the view. A group already gone is
/// not an error.
pub(super) fn handle_crew_group_delete(id: String, payload: &Value) -> WsReply {
    let parsed: GroupDeletePayload = match parse(&id, payload, "crew_group_delete", "groupId") {
        Ok(parsed) => parsed,
        Err(reply) => return *reply,
    };
    with_store(id, "crew_group_delete", |store| {
        store.delete_group(&parsed.group_id)
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct SetPausedPayload {
    /// Epoch ms; `null` resumes the crew.
    paused_until: Option<u64>,
}

/// `crew_set_paused` `{ pausedUntil }` → the view.
pub(super) fn handle_crew_set_paused(id: String, payload: &Value) -> WsReply {
    let parsed: SetPausedPayload = match parse(&id, payload, "crew_set_paused", "pausedUntil") {
        Ok(parsed) => parsed,
        Err(reply) => return *reply,
    };
    with_store(id, "crew_set_paused", |store| {
        store.set_paused_until(parsed.paused_until)
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct MemberOpenChatPayload {
    member_id: String,
}

/// `crew_member_open_chat` `{ memberId }` → `{ memberId, chatId }`. An
/// unknown or let-go member is `not_found`.
pub(super) async fn handle_crew_member_open_chat(
    id: String,
    payload: &Value,
    acp: &Arc<AcpManager>,
) -> WsReply {
    let parsed: MemberOpenChatPayload =
        match parse(&id, payload, "crew_member_open_chat", "memberId") {
            Ok(parsed) => parsed,
            Err(reply) => return *reply,
        };
    let Some(store) = crate::crew::installed() else {
        return no_crew(id);
    };
    let resolve = |agent: &str| crate::acp::orchestrator::installed()?.launch_config(agent);
    match crate::crew::chat::open_member_chat(acp, &store, &parsed.member_id, &resolve).await {
        Ok(chat_id) => WsReply::ok(
            id,
            Some(json!({ "memberId": parsed.member_id, "chatId": chat_id })),
        ),
        Err(error) => {
            info!("[crew] crew_member_open_chat refused: {error}");
            WsReply::err_with_code(id, error.code(), error.to_string())
        }
    }
}

#[cfg(test)]
#[path = "crew_tests.rs"]
mod crew_tests;
