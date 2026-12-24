//! The About tabs: the Job role saves once on blur with the whole member, the Abilities
//! toggles upsert id lists, and the memory commands settle every list state — including the
//! fallback for a host that does not know them yet.

use client::ws::{Command, Output};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::crew::about_state::{AboutTab, MemoryStatus};
use crate::tests::{present, runtime_with};

/// Mia on her member page with About open, the role seeded from the host watch.
pub(crate) fn about() -> State {
    let mut s = State::default();
    crate::crew::simple_scene(&mut s);
    s.open_crew_about("mia");
    s
}

pub(crate) fn upserts(s: &State) -> Vec<Value> {
    s.session
        .sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call {
                kind: WsRequestType::CrewMemberUpsert,
                payload,
                ..
            } => Some(payload.clone()),
            _ => None,
        })
        .collect()
}

fn raw_calls(s: &State, want: &str) -> Vec<(u64, Value, Option<String>)> {
    s.session
        .sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::RawCall {
                call,
                kind,
                payload,
                command_id,
                ..
            } if kind == want => Some((*call, payload.clone(), command_id.clone())),
            _ => None,
        })
        .collect()
}

pub(crate) fn last_upsert_call(s: &State) -> u64 {
    s.session
        .sync
        .sent
        .iter()
        .rev()
        .find_map(|c| match c {
            Command::Call {
                call,
                kind: WsRequestType::CrewMemberUpsert,
                ..
            } => Some(*call),
            _ => None,
        })
        .expect("an upsert is in flight")
}

/// Settle the last CrewMemberUpsert the state sent with the view the host would answer:
/// the upserted member replacing its row, and a sent role replacing that member's ROLE.md.
pub(crate) fn settle_last_upsert(s: &mut State) {
    let (call, payload) = s
        .session
        .sync
        .sent
        .iter()
        .rev()
        .find_map(|c| match c {
            Command::Call {
                call,
                kind: WsRequestType::CrewMemberUpsert,
                payload,
                ..
            } => Some((*call, payload.clone())),
            _ => None,
        })
        .expect("an upsert is in flight");
    let member = payload.get("member").cloned().expect("an upsert carries its member");
    let id = member["id"].as_str().expect("a member id").to_owned();
    let mut members: Vec<Value> = s
        .crew
        .members
        .iter()
        .map(|m| serde_json::to_value(m).expect("crew member serializes"))
        .collect();
    if let Some(row) = members.iter_mut().find(|row| row["id"].as_str() == Some(id.as_str())) {
        *row = member;
    } else {
        members.push(member);
    }
    let mut roles = serde_json::to_value(&s.crew.roles).expect("roles serialize");
    if let Some(role) = payload.get("role").and_then(Value::as_str) {
        roles[id.as_str()] = json!(role);
    }
    let view = json!({
        "members": members,
        "groups": s.crew.groups.clone(),
        "roles": roles,
        "truncatedRoles": s.crew.truncated_roles.clone(),
        "pausedUntil": s.crew.paused_until,
        "readOnly": s.crew.read_only,
        "readOnlyReason": s.crew.read_only_reason.clone(),
    });
    s.apply(Output::Reply { call, result: Ok(Some(view)) });
}

#[test]
fn the_role_saves_on_blur_with_the_whole_member() {
    let mut s = about();
    assert_eq!(
        s.crew_ui.role.edit.text, "Help customers. Ask before sending replies.",
        "the field starts from the host role"
    );
    s.crew_ui.role.edit = rune::TextEdit::new("Help customers. Always be kind.");
    s.crew_about_tick(Some("crew-about-role"));
    assert!(s.crew_ui.role.focused);
    s.crew_about_tick(Some("crew-about-tab-brain"));
    let sent = upserts(&s);
    assert_eq!(sent.len(), 1, "the blur saves once");
    assert_eq!(sent[0]["role"], json!("Help customers. Always be kind."));
    assert_eq!(sent[0]["member"]["id"], json!("mia"));
    assert_eq!(sent[0]["member"]["brain"]["agentId"], json!("assistant"));
    settle_last_upsert(&mut s);
    assert!(!s.crew_ui.mutation_pending);
    assert_eq!(s.crew_ui.role.opened, "Help customers. Always be kind.");
    // A second blur of the same text writes nothing more.
    s.crew_about_tick(Some("crew-about-role"));
    s.crew_about_tick(None);
    assert_eq!(upserts(&s).len(), 1);
}

#[test]
fn a_reconnect_keeps_about_and_a_dirty_role_draft() {
    let mut s = about();
    s.crew_ui.role.edit = rune::TextEdit::new("A draft typed before the link dropped.");
    s.crew_ui.about_tab = AboutTab::Brain;
    let host = s.host_switcher.active_host_id.clone();
    s.crew.host = Some(host);

    s.begin();
    assert!(s.crew_ui.about, "About stays open across the reconnect");
    assert!(
        matches!(&s.crew.crew_page, model::crew::CrewPage::Member { id } if id.as_str() == "mia"),
        "the same member page survives the same-host reconnect"
    );
    assert_eq!(s.crew_ui.about_tab, AboutTab::Brain);
    assert_eq!(s.crew_ui.role.edit.text, "A draft typed before the link dropped.");
    assert_eq!(s.crew_ui.role.opened, "Help customers. Ask before sending replies.");
}

#[test]
fn a_reconnect_requeues_an_unanswered_role_save_for_the_fresh_watch() {
    let mut s = about();
    s.crew_ui.role.edit = rune::TextEdit::new("A draft typed before the link dropped.");
    s.crew_about_tick(Some("crew-about-role"));
    s.crew_about_tick(None);
    assert_eq!(upserts(&s).len(), 1, "the blur started the first save");
    assert!(s.crew_ui.role.sending.is_some());

    let host = s.host_switcher.active_host_id.clone();
    s.crew.host = Some(host);
    s.begin();
    assert!(s.crew_ui.role.sending.is_none(), "the old link's send marker cannot block a retry");
    assert_eq!(
        s.crew_ui.role.queued.keys().map(String::as_str).collect::<Vec<_>>(),
        ["mia"],
        "the unanswered save is queued instead"
    );

    s.crew_watched(json!({
        "members": [
            {"id":"mia","name":"Mia","avatar":"face2:1.3.0.0.4","title":"Customer chat","brain":{"agentId":"assistant"},"chatId":"crew-mia"}
        ],
        "roles":{"mia":"Help customers. Ask before sending replies."}
    }));
    let sent = upserts(&s);
    assert_eq!(sent.len(), 2, "the fresh Crew view releases the queued save");
    assert_eq!(sent[1]["role"], json!("A draft typed before the link dropped."));
    assert!(!s.crew_ui.role.flush_queued_after_watch);
}

#[test]
fn a_dirty_role_blurred_while_the_fresh_watch_loads_still_saves() {
    let mut s = about();
    s.crew_ui.role.edit = rune::TextEdit::new("A draft typed before the link dropped.");
    s.crew_about_tick(Some("crew-about-role"));

    let host = s.host_switcher.active_host_id.clone();
    s.crew.host = Some(host);
    s.begin();
    s.crew_about_tick(None);
    assert!(upserts(&s).is_empty(), "the member row is not back yet, so nothing goes on the wire");
    assert_eq!(
        s.crew_ui.role.queued.keys().map(String::as_str).collect::<Vec<_>>(),
        ["mia"],
        "the blur queues its save for the fresh Crew view"
    );

    s.crew_watched(json!({
        "members": [
            {"id":"mia","name":"Mia","avatar":"face2:1.3.0.0.4","title":"Customer chat","brain":{"agentId":"assistant"},"chatId":"crew-mia"}
        ],
        "roles":{"mia":"Help customers. Ask before sending replies."}
    }));
    let sent = upserts(&s);
    assert_eq!(sent.len(), 1, "the fresh Crew view releases the blur's save");
    assert_eq!(sent[0]["role"], json!("A draft typed before the link dropped."));
}

#[test]
fn a_pristine_role_never_writes() {
    let mut s = about();
    s.crew_about_tick(Some("crew-about-role"));
    s.crew_about_tick(None);
    assert!(upserts(&s).is_empty(), "focus alone is not an edit");
}

#[test]
fn leaving_the_job_tab_saves_a_dirty_role() {
    let mut s = about();
    s.crew_ui.role.edit = rune::TextEdit::new("Own the inbox.");
    s.select_about_tab(AboutTab::Abilities);
    assert_eq!(upserts(&s).len(), 1, "the tab switch flushes the draft");
}

#[test]
fn opening_another_member_saves_the_role_first() {
    let mut s = about();
    s.crew_ui.role.edit = rune::TextEdit::new("Own the inbox.");
    s.open_crew_member("leo");
    let sent = upserts(&s);
    assert_eq!(sent.len(), 1, "sidebar navigation flushes the draft");
    assert_eq!(sent[0]["role"], json!("Own the inbox."));
    assert_eq!(sent[0]["member"]["id"], json!("mia"));
}

#[test]
fn a_blur_during_another_save_queues_the_role() {
    let mut s = about();
    s.set_member_field("mia", "notify", json!("quiet"));
    assert_eq!(upserts(&s).len(), 1);
    s.crew_ui.role.edit = rune::TextEdit::new("Own the inbox.");
    s.select_about_tab(AboutTab::Abilities);
    assert_eq!(upserts(&s).len(), 1, "one member mutation stays in flight at a time");
    settle_last_upsert(&mut s);
    let sent = upserts(&s);
    assert_eq!(sent.len(), 2, "the queued role save follows the settled mutation");
    assert_eq!(sent[1]["role"], json!("Own the inbox."));
}

#[test]
fn an_unacknowledged_role_draft_survives_visiting_another_member() {
    let mut s = about();
    s.crew_ui.role.edit = rune::TextEdit::new("Keep this draft.");
    s.open_crew_member("leo");
    let save = last_upsert_call(&s);
    s.open_crew_about("leo");
    assert_eq!(s.crew_ui.role.edit.text, "", "Leo's empty role is on screen");
    s.apply(Output::Reply {
        call: save,
        result: Err(WsError { code: "io".into(), message: "The file could not be written.".into(), details: None }),
    });
    s.open_crew_member("mia");
    s.open_crew_about("mia");
    assert_eq!(s.crew_ui.role.edit.text, "Keep this draft.", "the refused text is still there to save again");
}

#[test]
fn an_external_role_change_cancels_a_queued_autosave() {
    let mut s = about();
    s.set_member_field("mia", "notify", json!("quiet"));
    s.crew_ui.role.edit = rune::TextEdit::new("Mine.");
    s.select_about_tab(AboutTab::Abilities);
    s.crew
        .apply_watch(json!({
            "members":[{"id":"mia","name":"Mia","title":"Care","brain":{"agentId":"assistant"}}],
            "roles":{"mia":"Their saved job."}
        }))
        .unwrap();
    settle_last_upsert(&mut s);
    assert_eq!(upserts(&s).len(), 1, "the conflicted queued text is not sent");
    assert!(s.about_role_conflict());
}

#[test]
fn an_external_role_change_waits_for_the_operators_choice() {
    let mut s = about();
    s.crew_ui.role.edit = rune::TextEdit::new("Mine.");
    s.crew
        .apply_watch(json!({
            "members":[{"id":"mia","name":"Mia","title":"Care","brain":{"agentId":"assistant"}}],
            "roles":{"mia":"Their saved job."}
        }))
        .unwrap();
    s.select_about_tab(AboutTab::Abilities);
    assert!(upserts(&s).is_empty(), "a newer host role is not overwritten on blur");
    assert!(s.about_role_conflict());

    s.use_saved_about_role();
    assert_eq!(s.crew_ui.role.edit.text, "Their saved job.");
    assert!(!s.about_role_conflict());
}

#[test]
fn keeping_a_conflicted_role_sends_it_explicitly() {
    let mut s = about();
    s.crew_ui.role.edit = rune::TextEdit::new("Mine.");
    s.crew
        .apply_watch(json!({
            "members":[{"id":"mia","name":"Mia","title":"Care","brain":{"agentId":"assistant"}}],
            "roles":{"mia":"Their saved job."}
        }))
        .unwrap();
    assert!(s.about_role_conflict());
    s.overwrite_about_role();
    let sent = upserts(&s);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["role"], json!("Mine."));
}

#[test]
fn the_app_toggle_sends_the_member_id_list() {
    let mut s = about();
    s.crew
        .apply_watch(json!({"members":[{"id":"mia","name":"Mia","title":"Care","brain":{"agentId":"assistant"},"mcpServers":["email"],"future":{"keep":1}}]}))
        .unwrap();
    s.toggle_member_list("mia", "mcpServers", "calendar", true);
    let sent = upserts(&s);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["member"]["mcpServers"], json!(["email", "calendar"]));
    assert_eq!(sent[0]["member"]["future"], json!({"keep":1}), "unknown fields ride along");
    assert_eq!(sent[0].get("role"), None, "a preference save carries no role");
    settle_last_upsert(&mut s);
    s.toggle_member_list("mia", "mcpServers", "email", false);
    let sent = upserts(&s);
    assert_eq!(sent[1]["member"]["mcpServers"], json!(["calendar"]));
}

#[test]
fn the_teammate_toggle_edits_can_ask() {
    let mut s = about();
    s.crew
        .apply_watch(json!({"members":[{"id":"mia","name":"Mia","title":"Care","brain":{"agentId":"assistant"},"canAsk":["leo"]}]}))
        .unwrap();
    s.toggle_member_list("mia", "canAsk", "leo", false);
    let sent = upserts(&s);
    assert_eq!(sent[0]["member"]["canAsk"], json!([]), "the empty list reaches the host");
}

#[test]
fn the_thinking_pick_preserves_the_rest_of_the_brain() {
    let mut s = about();
    s.crew
        .apply_watch(json!({"members":[{"id":"mia","name":"Mia","title":"Care","brain":{"agentId":"assistant","model":"big","configOptions":{"thought_level":"low"}}}]}))
        .unwrap();
    s.set_member_brain_config("mia", "thought_level", "high");
    let sent = upserts(&s);
    assert_eq!(sent[0]["member"]["brain"]["configOptions"]["thought_level"], json!("high"));
    assert_eq!(sent[0]["member"]["brain"]["agentId"], json!("assistant"));
    assert_eq!(sent[0]["member"]["brain"]["model"], json!("big"));
}

#[test]
fn abilities_retry_reads_the_app_catalog_again() {
    let reads = |s: &State| {
        s.session
            .sync
            .sent
            .iter()
            .filter(|c| matches!(c, Command::Call { kind: WsRequestType::StoreRead, .. }))
            .count()
    };
    let mut s = about();
    s.select_about_tab(AboutTab::Abilities);
    s.crew_about_tick(None);
    assert!(s.crew_ui.abilities_requested);
    assert_eq!(reads(&s), 1, "opening Abilities reads the registry");

    // The model clears `mcp_read_pending` when that read fails; Retry starts it over.
    s.session.chat.acp.mcp_read_pending = false;
    s.retry_about_abilities();
    assert!(s.crew_ui.abilities_requested);
    assert!(s.session.chat.acp.mcp_read_pending);
    assert_eq!(reads(&s), 2);
}

#[test]
fn the_notify_pick_is_a_one_field_upsert() {
    let mut s = about();
    s.set_member_field("mia", "notify", json!("quiet"));
    let sent = upserts(&s);
    assert_eq!(sent[0]["member"]["notify"], json!("quiet"));
    assert_eq!(sent[0]["member"]["brain"]["agentId"], json!("assistant"));
}

#[test]
fn saving_the_editor_from_brain_keeps_about_open() {
    let mut s = about();
    s.select_about_tab(AboutTab::Brain);
    s.edit_crew_member(Some("mia"));
    assert!(s.crew_ui.editor.is_some());
    s.save_crew_member(false);
    settle_last_upsert(&mut s);
    assert!(s.crew_ui.editor.is_none(), "the editor closes after its save");
    assert!(s.crew_ui.about, "About does not close behind the editor");
    assert_eq!(s.crew_ui.about_tab, AboutTab::Brain);
}

#[test]
fn rehiring_after_letting_go_from_about_lands_on_the_chat() {
    let mut s = about();
    s.crew_ui.let_go = Some("mia".into());
    s.let_go_crew_member();
    let call = s.session.sync.last_call();
    s.apply(Output::Reply {
        call,
        result: Ok(Some(json!({"members": [], "groups": [], "roles": {}}))),
    });
    assert_eq!(s.crew.crew_page, model::crew::CrewPage::Today);
    assert!(!s.crew_ui.about, "leaving the member page closes About");

    s.edit_crew_member(None);
    {
        let editor = s.crew_ui.editor.as_mut().expect("the hire page opens");
        editor.name = rune::TextEdit::new("Ana");
        editor.title = rune::TextEdit::new("Writer");
        editor.agent = "assistant".into();
    }
    s.save_crew_member(false);
    settle_last_upsert(&mut s);

    assert!(
        matches!(&s.crew.crew_page, model::crew::CrewPage::Member { id } if id == "ana"),
        "the saved hire opens its member page"
    );
    assert!(!s.crew_ui.about, "a new hire starts on its chat, not stale About state");
    let open_call = s.session.sync.last_call();
    s.apply(Output::Reply {
        call: open_call,
        result: Ok(Some(json!({"memberId": "ana", "chatId": "home-ana"}))),
    });
    assert_eq!(s.crew.open_chat(), Some("home-ana"));
    let rt = runtime_with(s, (1280.0, 800.0));
    assert!(present(&rt, "crew-member-head"));
    assert!(!present(&rt, "crew-about-page"));
}

/// The memory tab's first read for Mia, still unanswered.
fn memory_reading() -> (State, u64) {
    let mut s = about();
    s.session.status = client::link::Status::Live;
    s.select_about_tab(AboutTab::Memory);
    s.crew_about_tick(None);
    let reads = raw_calls(&s, "crew_member_memory");
    assert_eq!(reads.len(), 1, "opening the tab reads the memory once");
    assert_eq!(reads[0].1["memberId"], json!("mia"));
    assert_eq!(reads[0].2, None, "the memory read stays unledgered");
    assert!(matches!(s.crew_ui.memory.status, MemoryStatus::Loading));
    (s, reads[0].0)
}

fn valid_command_id(id: &Option<String>) -> &str {
    let id = id.as_deref().expect("a write carries a commandId");
    assert!((1..=128).contains(&id.len()), "commandId length is 1..=128");
    assert!(
        id.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-')),
        "commandId uses the host's alphabet"
    );
    id
}

fn memory_payload() -> Value {
    json!({"notes":[
        {"id":"a","text":"Likes concise replies","addedAt":10.0},
        {"id":"b","text":"Never promise a date"}
    ],"file":"MEMORY.md","truncated":false})
}

#[test]
fn the_memory_read_settles_into_the_note_list() {
    let (mut s, call) = memory_reading();
    // The poll does not re-send while the first read is in flight.
    s.crew_about_tick(None);
    assert_eq!(raw_calls(&s, "crew_member_memory").len(), 1);
    s.apply(Output::Reply { call, result: Ok(Some(memory_payload())) });
    match &s.crew_ui.memory.status {
        MemoryStatus::Ready(view) => {
            assert_eq!(view.notes.len(), 2);
            assert_eq!(view.notes[0].added_at, Some(10_000.0));
        }
        other => panic!("the memory is ready, got {other:?}"),
    }
}

#[test]
fn a_host_without_the_memory_commands_marks_memory_unsupported() {
    for code in ["not_implemented", "unknown_command"] {
        let (mut s, call) = memory_reading();
        s.apply(Output::Reply {
            call,
            result: Err(WsError { code: code.into(), message: "Unknown command".into(), details: None }),
        });
        assert!(
            matches!(s.crew_ui.memory.status, MemoryStatus::Unsupported),
            "{code} means the host is too old"
        );
        let sent = raw_calls(&s, "crew_member_memory").len();
        s.crew_about_tick(None);
        assert_eq!(raw_calls(&s, "crew_member_memory").len(), sent, "an unsupported host is not retried every frame");
    }
}

#[test]
fn a_memory_error_waits_for_the_retry_button() {
    let (mut s, call) = memory_reading();
    s.apply(Output::Reply {
        call,
        result: Err(WsError { code: "io".into(), message: "The file could not be read.".into(), details: None }),
    });
    match &s.crew_ui.memory.status {
        MemoryStatus::Error(message) => assert_eq!(message, "The file could not be read."),
        other => panic!("the error shows, got {other:?}"),
    }
    s.retry_about_memory();
    assert_eq!(raw_calls(&s, "crew_member_memory").len(), 2, "retry reads again");
}

#[test]
fn adding_a_note_validates_then_round_trips() {
    let (mut s, call) = memory_reading();
    s.apply(Output::Reply { call, result: Ok(Some(memory_payload())) });

    s.crew_ui.memory.add = rune::TextEdit::new("   ");
    s.add_about_memory("mia");
    assert_eq!(s.crew_ui.memory.add_error.as_deref(), Some("Write something first."));
    assert!(raw_calls(&s, "crew_member_memory_add").is_empty(), "nothing invalid goes on the wire");

    s.crew_ui.memory.add = rune::TextEdit::new("one\ntwo");
    s.add_about_memory("mia");
    assert_eq!(s.crew_ui.memory.add_error.as_deref(), Some("Keep it to one line."));

    s.crew_ui.memory.add = rune::TextEdit::new(&"n".repeat(501));
    s.add_about_memory("mia");
    assert_eq!(s.crew_ui.memory.add_error.as_deref(), Some("Keep it to 500 characters or fewer."));

    s.crew_ui.memory.add = rune::TextEdit::new("  Prefers morning stand-ups  ");
    s.add_about_memory("mia");
    let adds = raw_calls(&s, "crew_member_memory_add");
    assert_eq!(adds.len(), 1);
    assert_eq!(adds[0].1["text"], json!("Prefers morning stand-ups"), "the note is trimmed");
    valid_command_id(&adds[0].2);
    assert_eq!(s.crew_ui.memory.add_error, None);

    s.apply(Output::Reply {
        call: adds[0].0,
        result: Ok(Some(json!({"notes":[
            {"id":"a","text":"Likes concise replies"},
            {"id":"b","text":"Never promise a date"},
            {"id":"c","text":"Prefers morning stand-ups"}
        ],"file":"MEMORY.md"}))),
    });
    assert!(s.crew_ui.memory.add.text.is_empty(), "an accepted add clears the field");
    match &s.crew_ui.memory.status {
        MemoryStatus::Ready(view) => assert_eq!(view.notes.len(), 3),
        other => panic!("the memory is ready, got {other:?}"),
    }
}

#[test]
fn removing_a_note_sends_its_id() {
    let (mut s, call) = memory_reading();
    s.apply(Output::Reply { call, result: Ok(Some(memory_payload())) });
    s.remove_about_memory("mia", "a");
    let removes = raw_calls(&s, "crew_member_memory_remove");
    assert_eq!(removes.len(), 1);
    assert_eq!(removes[0].1["noteId"], json!("a"));
    assert_eq!(removes[0].1["memberId"], json!("mia"));
    valid_command_id(&removes[0].2);
}

#[test]
fn a_failed_memory_write_keeps_the_loaded_list() {
    let (mut s, call) = memory_reading();
    s.apply(Output::Reply { call, result: Ok(Some(memory_payload())) });
    s.remove_about_memory("mia", "a");
    let removes = raw_calls(&s, "crew_member_memory_remove");
    s.apply(Output::Reply {
        call: removes[0].0,
        result: Err(WsError { code: "io".into(), message: "The note could not be removed.".into(), details: None }),
    });
    match &s.crew_ui.memory.status {
        MemoryStatus::Ready(view) => assert_eq!(view.notes.len(), 2, "the loaded notes stay visible"),
        other => panic!("the list stays ready, got {other:?}"),
    }
    assert_eq!(s.crew_ui.memory.add_error.as_deref(), Some("The note could not be removed."));
    assert_eq!(
        raw_calls(&s, "crew_member_memory").len(),
        2,
        "a failed write re-reads the list behind the error"
    );
}

#[test]
fn reselecting_memory_rereads_while_the_old_list_stays_visible() {
    let (mut s, call) = memory_reading();
    s.apply(Output::Reply { call, result: Ok(Some(memory_payload())) });

    s.select_about_tab(AboutTab::Job);
    s.select_about_tab(AboutTab::Memory);
    s.crew_about_tick(None);
    let reads = raw_calls(&s, "crew_member_memory");
    assert_eq!(reads.len(), 2, "selecting the tab again reads it again");
    match &s.crew_ui.memory.status {
        MemoryStatus::Ready(view) => assert_eq!(view.notes.len(), 2, "the old list stays visible"),
        other => panic!("the reread does not flash back to loading, got {other:?}"),
    }
    s.apply(Output::Reply { call: reads[1].0, result: Ok(Some(memory_payload())) });
    assert!(matches!(s.crew_ui.memory.status, MemoryStatus::Ready(_)));
}

#[test]
fn reselecting_memory_while_a_read_is_pending_reads_again_after_it() {
    let (mut s, first) = memory_reading();

    s.select_about_tab(AboutTab::Job);
    s.select_about_tab(AboutTab::Memory);
    assert_eq!(
        raw_calls(&s, "crew_member_memory").len(),
        1,
        "the first read stays single while it is on the wire"
    );
    s.apply(Output::Reply { call: first, result: Ok(Some(memory_payload())) });
    s.crew_about_tick(None);
    assert_eq!(
        raw_calls(&s, "crew_member_memory").len(),
        2,
        "the answer that predated the second selection is followed by a fresh read"
    );
    assert!(
        matches!(s.crew_ui.memory.status, MemoryStatus::Ready(_)),
        "the first answer's list stays visible through the follow-up read"
    );
}

#[test]
fn closing_and_reopening_about_rereads_memory() {
    let (mut s, call) = memory_reading();
    s.apply(Output::Reply { call, result: Ok(Some(memory_payload())) });

    s.close_crew_about();
    s.open_crew_about("mia");
    s.select_about_tab(AboutTab::Memory);
    s.crew_about_tick(None);
    assert_eq!(
        raw_calls(&s, "crew_member_memory").len(),
        2,
        "the reopened Memory tab reads again"
    );
    assert!(
        matches!(s.crew_ui.memory.status, MemoryStatus::Ready(_)),
        "the previous notes stay visible through the reread"
    );
}

#[test]
fn a_memory_write_retried_after_a_reconnect_reuses_its_command_id() {
    let (mut s, call) = memory_reading();
    s.apply(Output::Reply { call, result: Ok(Some(memory_payload())) });
    s.crew_ui.memory.add = rune::TextEdit::new("Prefers morning stand-ups");
    s.add_about_memory("mia");
    let first_add = raw_calls(&s, "crew_member_memory_add")[0].clone();
    valid_command_id(&first_add.2);

    // Replacing the link keeps the write pending until its orphaned call settles `closed`.
    let host = s.host_switcher.active_host_id.clone();
    s.crew.host = Some(host);
    s.begin();
    assert!(s.crew_ui.memory.pending.is_some(), "the write survives long enough to settle");
    s.apply(Output::Reply {
        call: first_add.0,
        result: Err(WsError { code: "closed".into(), message: "the link closed".into(), details: None }),
    });
    assert_eq!(
        raw_calls(&s, "crew_member_memory").len(),
        1,
        "no memory read goes out before the new link is live"
    );

    s.session.status = client::link::Status::Live;
    s.crew_about_tick(None);
    let reads = raw_calls(&s, "crew_member_memory");
    assert_eq!(reads.len(), 2, "the uncertain write re-reads first");
    s.apply(Output::Reply { call: reads[1].0, result: Ok(Some(memory_payload())) });

    s.add_about_memory("mia");
    let adds = raw_calls(&s, "crew_member_memory_add");
    assert_eq!(adds.len(), 2, "the user can try the same note again");
    assert_eq!(adds[0].2, adds[1].2, "the retry reuses the first commandId");
}

#[test]
fn another_host_does_not_inherit_memory_or_about() {
    let (mut s, call) = memory_reading();
    s.apply(Output::Reply { call, result: Ok(Some(memory_payload())) });

    s.host_switcher.active_host_id = "this-host".into();
    s.crew.host = Some("another-host".into());
    s.begin();
    assert!(!s.crew_ui.about, "About is screen state of the old host's member page");
    assert_eq!(s.crew_ui.memory.member, None);
    assert!(matches!(s.crew_ui.memory.status, MemoryStatus::Idle));
}

#[test]
fn truncated_memory_refuses_writes_before_the_wire() {
    let (mut s, call) = memory_reading();
    let mut full = memory_payload();
    full["truncated"] = json!(true);
    s.apply(Output::Reply { call, result: Ok(Some(full)) });

    s.crew_ui.memory.add = rune::TextEdit::new("One more note");
    s.add_about_memory("mia");
    s.remove_about_memory("mia", "a");
    assert!(raw_calls(&s, "crew_member_memory_add").is_empty(), "add is off while the host has only the newest end");
    assert!(raw_calls(&s, "crew_member_memory_remove").is_empty(), "remove is off while the host has only the newest end");
}

#[test]
fn memory_writes_stop_when_the_crew_is_read_only() {
    let (mut s, call) = memory_reading();
    s.apply(Output::Reply { call, result: Ok(Some(memory_payload())) });
    s.crew.read_only = true;
    s.crew_ui.memory.add = rune::TextEdit::new("Prefers morning stand-ups");
    s.add_about_memory("mia");
    s.remove_about_memory("mia", "a");
    assert!(raw_calls(&s, "crew_member_memory_add").is_empty());
    assert!(raw_calls(&s, "crew_member_memory_remove").is_empty());
}

#[test]
fn a_late_reply_for_a_member_the_user_left_is_ignored() {
    let (mut s, mia_call) = memory_reading();
    // The user moves to Leo before Mia's read lands: the state starts over for Leo.
    s.crew.open_page(model::crew::CrewPage::Member { id: "leo".into() });
    s.crew_about_tick(None);
    assert_eq!(raw_calls(&s, "crew_member_memory").len(), 2, "Leo gets his own read");
    s.apply(Output::Reply { call: mia_call, result: Ok(Some(memory_payload())) });
    assert!(
        matches!(s.crew_ui.memory.status, MemoryStatus::Loading),
        "Mia's late reply does not fill Leo's list"
    );
}

#[test]
fn a_same_member_read_started_again_ignores_the_older_reply() {
    let (mut s, first_mia) = memory_reading();
    s.crew.open_page(model::crew::CrewPage::Member { id: "leo".into() });
    s.crew_about_tick(None);
    s.crew.open_page(model::crew::CrewPage::Member { id: "mia".into() });
    s.crew_about_tick(None);
    let reads = raw_calls(&s, "crew_member_memory");
    assert_eq!(reads.len(), 3, "Mia, Leo, then Mia each read once");
    let second_mia = reads[2].0;
    s.apply(Output::Reply { call: first_mia, result: Ok(Some(memory_payload())) });
    assert!(
        matches!(s.crew_ui.memory.status, MemoryStatus::Loading),
        "the first Mia reply does not settle the newer Mia read"
    );
    s.apply(Output::Reply { call: second_mia, result: Ok(Some(memory_payload())) });
    assert!(matches!(s.crew_ui.memory.status, MemoryStatus::Ready(_)));
}

#[test]
fn switching_members_starts_the_memory_over() {
    let (mut s, call) = memory_reading();
    s.apply(Output::Reply { call, result: Ok(Some(memory_payload())) });
    s.crew.open_page(model::crew::CrewPage::Member { id: "leo".into() });
    s.crew_about_tick(None);
    assert!(matches!(s.crew_ui.memory.status, MemoryStatus::Loading));
    assert!(s.crew_ui.memory.add.text.is_empty() && !s.crew_ui.memory.show_all);
}
