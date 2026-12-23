//! Crew inside Code: the page over the panes that no record knows, a hire from a sub-agent
//! profile, and the first chat as a Code tab.

use client::link::Status;
use client::ws::{Command, Output};
use model::crew::WorkspaceMode;
use model::workspace::Event;
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsEvent, WsEventType, WsRequestType, WsWatchName};

use crate::crew::code_hire::{Profiles, Start};
use crate::crew::code_page_title;
use crate::crew::members::Call;
use crate::sync::Pending;
use crate::tests::{present, runtime_with, showing_alpha, tap, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 1000.0);
const PHONE: (f32, f32) = (390.0, 844.0);

/// Code with alpha's workspace read, one chat open in it, and Mia and Leo on the crew.
fn code() -> State {
    let mut s = showing_alpha();
    for call in [8, 9] {
        s.apply(Output::Reply { call, result: Ok(None) });
    }
    crew::code_expanded_scene(&mut s);
    s.session.composer.agents = vec![crate::composer::AgentConfig {
        id: "assistant".into(),
        name: "Assistant".into(),
        raw: json!({"id": "assistant", "name": "Assistant"}),
    }];
    s.install_new_chat("chat-1", "agent-1");
    s.session.workspace.step(Event::AddAgentChatTab("chat-1".into(), None));
    s.persist_workspace();
    s
}

fn payloads(s: &State, want: WsRequestType) -> Vec<Value> {
    s.session
        .sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind, payload, .. } if *kind == want => Some(payload.clone()),
            _ => None,
        })
        .collect()
}

/// Answers the newest pending call `want` picks.
fn answer(s: &mut State, want: impl Fn(&Pending) -> bool, result: Result<Value, &str>) {
    let call = s.session.sync.pending.iter().filter(|(_, p)| want(p)).map(|(call, _)| *call).max();
    let result = result.map(Some).map_err(|code| WsError {
        code: code.into(),
        message: "The host said no".into(),
        details: None,
    });
    s.apply(Output::Reply { call: call.expect("a pending call"), result });
}

fn profiles_answered(s: &mut State, result: Result<Value, &str>) {
    answer(s, |p| matches!(p, Pending::Crew(Call::Profiles)), result);
}

fn saved(s: &mut State, result: Result<Value, &str>) {
    answer(s, |p| matches!(p, Pending::Crew(Call::Save { .. })), result);
}

fn record(s: &State) -> String {
    serde_json::to_string(&s.session.workspace.record().expect("a workspace on screen")).expect("a record")
}

fn view() -> Value {
    json!({"members": [
        {"id": "leo", "name": "Leo", "title": "Inbox", "brain": {"agentId": "assistant"}},
        {"id": "sari", "name": "Sari", "title": "Writer", "brain": {"agentId": "assistant"},
         "fromProfile": "reviewer", "createdAt": crate::ids::now_ms() as u64}
    ]})
}

fn listed() -> Value {
    json!({"profiles": [
        {"id": "reviewer", "agentId": "assistant", "agentName": "Assistant", "model": "large", "mode": "bypassPermissions",
         "configOptions": {"effort": "high"}, "approvals": "allowAll", "description": "Review every change."},
        {"id": "gone", "agentId": "missing", "agentName": null, "approvals": "ask", "description": "Never runs."}
    ]})
}

/// The hire form in Code with a name in it.
fn hiring(start: Start) -> State {
    let mut s = code();
    s.open_code_hire(start);
    s.crew_ui.editor.as_mut().expect("the form").name = TextEdit::new("Sari");
    s
}

fn picked() -> State {
    let mut s = hiring(Start::Profile);
    profiles_answered(&mut s, Ok(listed()));
    s.pick_hire_profile("reviewer");
    s
}

fn relink(s: &mut State) {
    s.begin();
    s.apply(Output::Status(Status::Live));
    s.apply(Output::WatchState { watch: WsWatchName::Crew, scope: String::new(), state: view() });
}

#[test]
fn the_page_and_a_cancelled_hire_leave_every_record_as_it_was() {
    let s = code();
    let before = record(&s);
    let writes = payloads(&s, WsRequestType::StoreWrite);
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "code-crew-home");
    assert_eq!(code_page_title(&rt.state), Some("Crew"));
    assert!(present(&rt, "code-crew-members"));
    assert!(present(&rt, "code-crew-under-chat-chat-1"), "the tab under the page stays in reach");
    tap(&mut rt, "code-crew-close");
    assert!(!present(&rt, "code-crew-page"));

    tap_settled(&mut rt, "code-crew-add");
    tap_settled(&mut rt, "code-crew-add-menu-item0");
    assert_eq!(code_page_title(&rt.state), Some("New member"));
    tap(&mut rt, "crew-job-Writer");
    tap(&mut rt, "crew-hire-cancel");
    assert!(rt.state.crew_ui.editor.is_none());
    assert!(!present(&rt, "code-crew-page"));

    rt.state.persist_workspace();
    assert_eq!(record(&rt.state), before);
    assert_eq!(payloads(&rt.state, WsRequestType::StoreWrite), writes, "no record was written");
}

#[test]
fn opening_any_tab_closes_the_page() {
    let mut rt = runtime_with(code(), DESKTOP);
    tap(&mut rt, "code-crew-home");
    // The tab that is already in front counts as opened too.
    tap(&mut rt, "code-crew-under-chat-chat-1");
    assert_eq!(code_page_title(&rt.state), None);

    let mut s = rt.state;
    s.open_code_hire(Start::Job);
    s.session.workspace.step(Event::AddEditorTab("/w/alpha/a.md".into(), None));
    assert_eq!(code_page_title(&s), None);
    assert!(s.crew_code_tick());
    assert!(s.crew_ui.code_page.is_none());
    assert!(s.crew_ui.editor.is_none(), "a hire nobody sent goes with its page");

    s.open_crew_home();
    s.select_project("p-b");
    assert!(s.crew_ui.code_page.is_none(), "and so does another project");
}

#[test]
fn close_tab_closes_the_page_before_the_tab_under_it() {
    let mut s = code();
    let before = record(&s);
    s.open_crew_home();
    s.close_active_tab();
    assert!(s.crew_ui.code_page.is_none());
    assert_eq!(record(&s), before);
}

#[test]
fn a_page_and_a_half_filled_hire_outlive_a_lost_link() {
    let mut s = picked();
    relink(&mut s);
    assert_eq!(code_page_title(&s), Some("New member"));
    let e = s.crew_ui.editor.as_ref().expect("the form");
    assert_eq!(e.name.text, "Sari");
    assert_eq!(e.profile.as_ref().map(|p| p.id.as_str()), Some("reviewer"));

    let mut s = hiring(Start::Job);
    s.save_crew_member(false);
    relink(&mut s);
    let e = s.crew_ui.editor.as_ref().expect("the form");
    assert!(!e.saving);
    assert!(e.error.is_some(), "the hire may have landed, and the form says so");
    runtime_with(s, DESKTOP);
}

#[test]
fn a_profile_is_copied_without_what_it_may_do_unasked() {
    let mut s = picked();
    assert_eq!(payloads(&s, WsRequestType::SubagentSettingsGet).len(), 1, "read when the choice opened");
    s.pick_hire_profile("gone");
    let e = s.crew_ui.editor.as_ref().expect("the form");
    assert_eq!(e.profile.as_ref().map(|p| p.id.as_str()), Some("reviewer"), "its agent is not installed");
    assert_eq!((e.agent.as_str(), e.model.text.as_str(), e.role.text.as_str()), ("assistant", "large", "Review every change."));
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-hire-not-copied"));
    let mut s = rt.state;
    s.save_crew_member(false);
    let member = &payloads(&s, WsRequestType::CrewMemberUpsert)[0]["member"];
    assert_eq!(member["fromProfile"], "reviewer");
    assert_eq!(member["brain"], json!({"agentId": "assistant", "model": "large", "mode": null, "configOptions": {"effort": "high"}}));
    assert!(member.get("approvals").is_none());
}

#[test]
fn a_typed_role_outlives_the_profile_and_a_job_drops_it() {
    let mut s = hiring(Start::Profile);
    profiles_answered(&mut s, Ok(listed()));
    s.crew_ui.editor.as_mut().expect("the form").role = TextEdit::new("Mine");
    s.pick_hire_profile("reviewer");
    assert_eq!(s.crew_ui.editor.as_ref().expect("the form").role.text, "Mine");
    s.crew_job("Writer");
    let e = s.crew_ui.editor.as_ref().expect("the form");
    assert_eq!((e.start, e.profile.is_none(), e.model.text.as_str()), (Start::Job, true, ""));
    s.save_crew_member(false);
    let member = &payloads(&s, WsRequestType::CrewMemberUpsert)[0]["member"];
    assert!(member.get("fromProfile").is_none());
}

#[test]
fn a_later_edit_keeps_where_the_member_came_from() {
    let mut s = code();
    s.crew.apply_watch(view()).expect("a crew view");
    s.edit_crew_member(Some("sari"));
    s.crew_ui.editor.as_mut().expect("the form").title = TextEdit::new("Editor");
    s.save_crew_member(false);
    let member = &payloads(&s, WsRequestType::CrewMemberUpsert)[0]["member"];
    assert_eq!((&member["title"], &member["fromProfile"]), (&json!("Editor"), &json!("reviewer")));
}

#[test]
fn a_host_that_refuses_the_profiles_hides_the_choice() {
    let mut s = hiring(Start::Profile);
    profiles_answered(&mut s, Err("unsupported"));
    assert_eq!(s.crew_ui.profiles, Profiles::Hidden);
    assert_eq!(s.crew_ui.editor.as_ref().expect("the form").start, Start::Job);
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-start-blank"));
    assert!(!present(&rt, "crew-start-profile"));
}

#[test]
fn crews_own_hire_page_starts_from_a_profile_too() {
    let mut s = code();
    s.crew.mode = WorkspaceMode::Crew;
    s.edit_crew_member(None);
    let mut rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-job-Writer"));
    tap(&mut rt, "crew-start-profile");
    rt.update(|s, _| profiles_answered(s, Ok(listed())));
    rt.frame(0.016);
    assert!(!present(&rt, "crew-job-Writer"));
    tap(&mut rt, "crew-profile-reviewer");
    let e = rt.state.crew_ui.editor.as_ref().expect("the form");
    assert_eq!(e.profile.as_ref().map(|p| p.id.as_str()), Some("reviewer"));
}

#[test]
fn a_hire_from_code_opens_the_first_chat_as_a_tab_and_says_hello_once() {
    let mut s = hiring(Start::Job);
    s.crew_job("Writer");
    s.save_crew_member(false);
    saved(&mut s, Ok(view()));
    assert!(s.crew_ui.code_page.is_none());
    s.crew_intro_tick();
    answer(
        &mut s,
        |p| matches!(p, Pending::Crew(Call::Open(id, _)) if id == "sari"),
        Ok(json!({"memberId": "sari", "chatId": "crew-sari"})),
    );
    assert!(s.open_chat_tabs().contains(&"crew-sari".to_owned()));
    s.crew_intro_tick();
    assert!(payloads(&s, WsRequestType::SendPrompt).is_empty(), "the chat has not loaded");
    s.install_new_chat("crew-sari", "agent-1");
    s.crew_intro_tick();
    s.crew_intro_tick();
    let sent = payloads(&s, WsRequestType::SendPrompt);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["displayContent"], json!([{"type": "text", "text": "Hired · Writer"}]));
    assert_eq!(s.crew.mode, WorkspaceMode::Code);

    // The host puts the marker on record.
    s.chat_event(WsEvent {
        sid: Some("crew-sari".into()),
        seq: 1,
        kind: WsEventType::UserPrompt,
        payload: json!({
            "agentId": "agent-1", "sessionId": "crew-sari", "turnId": sent[0]["turnId"], "content": sent[0]["displayContent"]
        }),
    });
    let mut rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "code-crew-card-sari"));
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Hired today")), "the marker is a work row");
    tap(&mut rt, "code-crew-card-open");
    assert!(rt.state.in_crew());
    assert_eq!(rt.state.crew.crew_page, model::crew::CrewPage::Member { id: "sari".into() });
}

#[test]
fn a_refused_hire_reports_where_the_user_is() {
    let mut s = hiring(Start::Job);
    s.save_crew_member(false);
    saved(&mut s, Err("internal"));
    assert!(s.crew_ui.editor.as_ref().is_some_and(|e| e.error.is_some()), "the form is on screen");

    s.save_crew_member(false);
    s.close_code_page();
    assert!(s.crew_ui.editor.is_some(), "a hire on its way keeps its form");
    saved(&mut s, Err("internal"));
    assert!(s.crew_ui.editor.is_none());
    assert!(s.toasts.visible().iter().any(|t| t.title == "Could not update the member"));
}

#[test]
fn the_phone_drawer_has_the_same_menu_and_page() {
    let mut rt = runtime_with(code(), PHONE);
    rt.update(|s, _| s.open_drawer());
    rt.settle_all();
    rt.frame(0.016);
    tap_settled(&mut rt, "code-crew-add");
    tap_settled(&mut rt, "code-crew-add-menu-item0");
    assert!(!rt.state.overlays.is_open(crate::DRAWER));
    assert!(present(&rt, "crew-hire-dialog"));
    tap(&mut rt, "code-crew-close");
    assert!(!present(&rt, "code-crew-page"));
    assert!(rt.state.crew_ui.editor.is_none());
}

#[test]
fn every_scene_draws_on_a_desktop_and_a_phone() {
    let scenes: [(fn(&mut State), &str); 4] = [
        (crew::code_home_empty_scene, "code-crew-start-profile"),
        (crew::code_home_scene, "code-crew-row-leo"),
        (crew::code_hire_profile_scene, "crew-profile-reviewer"),
        (crew::code_first_chat_scene, "code-crew-card-sari"),
    ];
    for size in [DESKTOP, PHONE] {
        for (scene, key) in scenes {
            let mut s = State::default();
            scene(&mut s);
            assert!(present(&runtime_with(s, size), key), "{key} at {size:?}");
        }
    }
    let mut s = State::default();
    crew::code_menu_scene(&mut s);
    assert!(present(&runtime_with(s, DESKTOP), "code-crew-add-menu-item4"));
}
