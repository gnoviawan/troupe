//! Crew WS handlers: read the record (`crew_list`) and change it
//! (`crew_member_upsert`, `crew_member_let_go`, `crew_group_upsert`,
//! `crew_group_delete`, `crew_set_paused`). Each answers the Crew view;
//! each change also reaches every `crew` watcher (see [`crate::crew`]).
//! `crew_member_open_chat` answers the member's home chat, opening it
//! first when there is none.

use super::*;
use crate::crew::another_ai::{go_on_with, GoOn};
use crate::crew::chat::OpenMemberChatError;
use crate::crew::memory::{MemoryChange, MemoryView};
use crate::crew::{CrewError, CrewGroupEdit, CrewMemberEdit, CrewStore, CrewView};
use troupe_protocol::ws::CrewRememberedSetPayload;

pub(super) fn no_crew(id: String) -> WsReply {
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
            let mut reply = WsReply::err_with_code(id, error.code(), error.to_string());
            if let (CrewError::RevisionConflict { current }, Some(err)) = (error, &mut reply.err) {
                err.details = Some(json!({ "currentRevision": current }));
            }
            reply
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
    member: CrewMemberEdit,
    /// The new ROLE.md text; omitted keeps the file as it is.
    #[serde(default)]
    role: Option<String>,
}

/// `crew_member_upsert` `{ member, role? }` → the view. `refusal` is the
/// reply of a device that may not approve: it answers a change that lets the
/// member ask less, and nothing of that change is saved.
pub(super) async fn handle_crew_member_upsert(
    id: String,
    payload: &Value,
    acp: &Arc<AcpManager>,
    refusal: Option<WsReply>,
) -> WsReply {
    let parsed: MemberUpsertPayload =
        match parse(&id, payload, "crew_member_upsert", "member, role?") {
            Ok(parsed) => parsed,
            Err(reply) => return *reply,
        };
    let Some(store) = crate::crew::installed() else { return no_crew(id); };
    let member_id = parsed.member.member.id.clone();
    let result = if refusal.is_some() {
        store.upsert_member_keeping_approvals(parsed.member, parsed.role)
    } else {
        store.upsert_member(parsed.member, parsed.role)
    };
    if let (Err(CrewError::ApproveNotAllowed), Some(refusal)) = (&result, refusal) {
        info!("[crew] crew_member_upsert refused: the device may not approve");
        return refusal;
    }
    let member = store.state().member(&member_id).cloned();
    if result.is_ok() {
        if let Some(member) = member {
            crate::crew::picks::member_changed(acp, &store, &member).await;
        }
    }
    view_reply(id, result, "crew_member_upsert")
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
        let (result, ended) = store.let_go_dated(&parsed.member_id);
        if let Some(ended) = ended {
            stop_routines(&parsed.member_id, ended);
        }
        result
    })
}

/// The member is gone, so its routines from before `ended` stop and are
/// deleted. One left behind would only fail `member_gone` at its next slot.
fn stop_routines(member: &str, ended: u64) {
    let (Some(service), Ok(member)) = (
        crate::automation::service::installed(),
        crate::crew::MemberId::parse(member),
    ) else {
        return;
    };
    if let Err(error) = service.delete_member_routines(&member, ended) {
        log::warn!("[crew] the routines of a let-go member were not all deleted: {error}");
    }
}

/// The group was deleted, so its routines stop and are deleted.
fn stop_group_routines(group: &str) {
    let Some(service) = crate::automation::service::installed() else {
        return;
    };
    let group = crate::automation::scope::Owner::Group(group.to_string());
    if let Err(error) = service.delete_routines_of(&group, u64::MAX) {
        log::warn!("[crew] the routines of a deleted group were not all deleted: {error}");
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct GroupUpsertPayload {
    group: CrewGroupEdit,
    /// The `revision` of the group the edit was made over.
    #[serde(default)]
    base_revision: Option<u64>,
}

/// `crew_group_upsert` `{ group, baseRevision? }` → the view. `refusal` is the
/// reply of a device that may not approve: it answers a change that lets the
/// group's members ask less, and nothing of that change is saved.
pub(super) fn handle_crew_group_upsert(
    id: String,
    payload: &Value,
    refusal: Option<WsReply>,
) -> WsReply {
    let want = "group, baseRevision?";
    let parsed: GroupUpsertPayload = match parse(&id, payload, "crew_group_upsert", want) {
        Ok(parsed) => parsed,
        Err(reply) => return *reply,
    };
    let edit = CrewGroupEdit {
        base_revision: parsed.base_revision,
        ..parsed.group
    };
    if let (Some(service), Some(crew)) = (
        crate::automation::service::installed(),
        crate::crew::installed(),
    ) {
        crate::crew::routine_watch::before_group(&service, &crew, &edit.group.id);
    }
    let Some(refusal) = refusal else {
        return with_store(id, "crew_group_upsert", |store| {
            store.upsert_group(edit)
        });
    };
    let Some(store) = crate::crew::installed() else {
        return no_crew(id);
    };
    match store.upsert_group_keeping_approvals(edit) {
        Err(CrewError::ApproveNotAllowed) => {
            info!("[crew] crew_group_upsert refused: the device may not approve");
            refusal
        }
        result => view_reply(id, result, "crew_group_upsert"),
    }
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
        let deleted = store.delete_group(&parsed.group_id);
        if deleted.is_ok() {
            stop_group_routines(&parsed.group_id);
        }
        deleted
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
    /// The member goes on with another AI, or with a new topic.
    #[serde(default)]
    go_on: Option<GoOnPayload>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct GoOnPayload {
    agent_id: String,
    /// The chat the person has on screen.
    instead_of: String,
    /// The member keeps its AI and begins a new topic.
    #[serde(default)]
    new_topic: bool,
}

/// `crew_member_open_chat` `{ memberId, goOn? }` → `{ memberId, chatId }`. An
/// unknown or let-go member is `not_found`. With `goOn` `{ agentId, insteadOf }`
/// the member goes on with that AI, in a new chat that takes the place of
/// `insteadOf`, and the reply has `changed`: whether this request did that, or
/// another one before it. With `newTopic: true` in it the member keeps its AI and
/// starts without what was said before. `refusal` is the reply of a device that may not approve, for an
/// AI with which the member would ask less.
pub(super) async fn handle_crew_member_open_chat(
    id: String,
    payload: &Value,
    acp: &Arc<AcpManager>,
    refusal: Option<WsReply>,
) -> WsReply {
    let parsed: MemberOpenChatPayload =
        match parse(&id, payload, "crew_member_open_chat", "memberId, goOn?") {
            Ok(parsed) => parsed,
            Err(reply) => return *reply,
        };
    let Some(store) = crate::crew::installed() else {
        return no_crew(id);
    };
    let resolve = |agent: &str| crate::acp::orchestrator::installed()?.launch_config(agent);
    let member = &parsed.member_id;
    let opened = match &parsed.go_on {
        None => crate::crew::chat::open_member_chat(acp, &store, member, &resolve)
            .await
            .map(|chat| json!({ "memberId": member, "chatId": chat })),
        Some(picked) => {
            let picked = GoOn {
                agent: &picked.agent_id,
                instead_of: &picked.instead_of,
                may_approve: refusal.is_none(),
                new_topic: picked.new_topic,
            };
            let went = go_on_with(acp, &store, member, &picked, resolve).await;
            went.map(|went| {
                json!({
                    "memberId": member,
                    "chatId": went.chat,
                    "changed": went.changed,
                    "stopped": went.stopped,
                })
            })
        }
    };
    if let (Err(OpenMemberChatError::Crew(CrewError::ApproveNotAllowed)), Some(refusal)) =
        (&opened, refusal)
    {
        info!("[crew] crew_member_open_chat refused: the device may not approve");
        return refusal;
    }
    match opened {
        Ok(answer) => WsReply::ok(id, Some(answer)),
        Err(error) => {
            info!("[crew] crew_member_open_chat refused: {error}");
            WsReply::err_with_code(id, error.code(), error.to_string())
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MemoryPayload {
    member_id: String,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    note_id: Option<String>,
}

/// The requests about a member's notes. They read and write MEMORY.md and
/// wait for whoever changes the crew, so they run where waiting is allowed.
pub(super) async fn handle_crew_member_memory(
    id: String,
    request: &str,
    payload: &Value,
) -> WsReply {
    let parsed: MemoryPayload = match parse(&id, payload, request, "memberId, text? or noteId?") {
        Ok(parsed) => parsed,
        Err(reply) => return *reply,
    };
    let Some(store) = crate::crew::installed() else { return no_crew(id); };
    let request = request.to_string();
    let result = tokio::task::spawn_blocking(move || member_memory(&store, &request, &parsed)).await;
    match result.unwrap_or_else(|_| Err(CrewError::Io("the request did not finish".into()))) {
        Ok(view) => WsReply::ok(id, Some(json!(view))),
        Err(error) => {
            info!("[crew] memory request refused ({})", error.code());
            WsReply::err_with_code(id, error.code(), error.to_string())
        }
    }
}

fn member_memory(
    store: &CrewStore,
    request: &str,
    asked: &MemoryPayload,
) -> Result<MemoryView, CrewError> {
    let member = &asked.member_id;
    match (request, asked.text.as_deref(), asked.note_id.as_deref()) {
        ("crew_member_memory", None, None) => store.member_memory(member),
        ("crew_member_memory_add", Some(text), None) => {
            store.change_memory(member, MemoryChange::Add(text))
        }
        ("crew_member_memory_everywhere", Some(text), Some(note)) => {
            store.note_everywhere(member, note, text)
        }
        ("crew_member_memory_remove", None, Some(note)) => {
            store.change_memory(member, MemoryChange::Remove(note))
        }
        _ => Err(CrewError::Invalid(
            "expected memberId and the command's text or noteId".into(),
        )),
    }
}

/// `crew_remembered_set`: take back a change of a member's notes, or put it in
/// place again.
pub(super) async fn handle_crew_remembered_set(id: String, payload: &Value) -> WsReply {
    let parsed: CrewRememberedSetPayload =
        match parse(&id, payload, "crew_remembered_set", "changeId, undone") {
            Ok(parsed) => parsed,
            Err(reply) => return *reply,
        };
    let Some(store) = crate::crew::installed() else {
        return no_crew(id);
    };
    let CrewRememberedSetPayload { change_id, undone } = parsed;
    let set = tokio::task::spawn_blocking(move || store.set_remembered(&change_id, undone)).await;
    match set.unwrap_or_else(|_| Err(CrewError::Io("the change did not finish".into()))) {
        Ok(change) => WsReply::ok(id, Some(json!(change))),
        Err(error) => {
            info!(
                "[crew] a change of the notes was not taken back ({})",
                error.code()
            );
            WsReply::err_with_code(id, error.code(), error.to_string())
        }
    }
}

#[cfg(test)]
#[path = "crew_tests.rs"]
mod crew_tests;
