//! Crew inside Code: Crew's page and the hire as tabs that no shared record knows, a hire from a
//! sub-agent profile, and the first chat as a Code tab.

use client::link::Status;
use client::ws::{Command, Output};
use model::crew::WorkspaceMode;
use model::crew_groups::CrewGroupView;
use model::crew_requests::APPROVE_NOT_ALLOWED;
use model::workspace::{CrewTab, Event};
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsEvent, WsEventType, WsRequestType, WsWatchName};

use crate::crew::code_hire::{Profiles, Start};
use crate::crew::code_tabs::Shown;
use crate::crew::members::Call;
use crate::crew::routines::{Act, RunsOf};
use crate::new_chat::QuickView;
use crate::sync::Pending;
use crate::tests::{present, runtime_with, showing_alpha, tap, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 1000.0);
const PHONE: (f32, f32) = (390.0, 844.0);
/// Room for the whole hire form, so nothing a test presses is under the fold.
const TALL: (f32, f32) = (1440.0, 1800.0);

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

/// The page of Crew that Code has in front, by its tab.
fn front(s: &State) -> Option<&'static str> {
    match s.code_crew_in_front()? {
        Shown::Page(page) => Some(page.tab_id()),
        Shown::Group(_) => None,
    }
}

const HOME: &str = "crew-home";
const HIRE: &str = "crew-hire";

/// What was written to the host, but for this device's own place in Crew.
fn shared_writes(s: &State) -> Vec<Value> {
    let mut writes = payloads(s, WsRequestType::StoreWrite);
    writes.retain(|write| !write["key"].to_string().contains(model::crew::KEY));
    writes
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
        {"id": "planner", "agentId": "assistant", "agentName": "Assistant", "mode": "plan", "approvals": "ask", "description": ""},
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

fn says(rt: &rune::Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

/// The member the only hire sent.
fn hire(s: &State) -> Value {
    payloads(s, WsRequestType::CrewMemberUpsert).pop().expect("a hire")["member"].clone()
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
    let writes = shared_writes(&s);
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "code-crew-home");
    assert_eq!(front(&rt.state), Some(HOME));
    assert!(present(&rt, "code-crew-members") && present(&rt, "tab-crew-home"));
    assert!(present(&rt, "tab-chat-chat-1"), "the tab beside it stays in reach");
    tap(&mut rt, "tab-close-crew-home");
    assert!(!present(&rt, "code-crew-members"));

    tap_settled(&mut rt, "code-crew-add");
    tap_settled(&mut rt, "code-crew-add-menu-item0");
    assert_eq!(front(&rt.state), Some(HIRE));
    tap_settled(&mut rt, "crew-start");
    tap_settled(&mut rt, "crew-start-menu-item1");
    assert!(says(&rt, "Start from: Writer"));
    tap(&mut rt, "crew-hire-cancel");
    assert!(rt.state.crew_ui.editor.is_none());
    assert!(!present(&rt, "crew-hire-dialog") && !present(&rt, "tab-crew-hire"));

    rt.state.persist_workspace();
    assert_eq!(record(&rt.state), before);
    assert_eq!(shared_writes(&rt.state), writes, "no shared record was written");
}

#[test]
fn another_tab_leaves_crews_page_and_a_half_filled_hire_open() {
    let mut rt = runtime_with(code(), DESKTOP);
    tap(&mut rt, "code-crew-home");
    tap(&mut rt, "tab-chat-chat-1");
    assert_eq!(front(&rt.state), None);
    tap(&mut rt, "tab-crew-home");
    assert_eq!(front(&rt.state), Some(HOME));

    let mut s = rt.state;
    s.open_code_hire(Start::Job);
    s.crew_ui.editor.as_mut().expect("the form").name = TextEdit::new("Sari");
    s.session.workspace.step(Event::AddEditorTab("/w/alpha/a.md".into(), None));
    s.crew_code_tick();
    assert_eq!(front(&s), None);
    s.open_code_hire(Start::Job);
    assert_eq!(front(&s), Some(HIRE));
    assert_eq!(s.crew_ui.editor.as_ref().expect("the form").name.text, "Sari", "as it was left");

}

/// One tick, as the app's poll does between two presses.
fn polled(s: &mut State) {
    s.crew_code_tick();
    s.run_workspace_requests();
}

fn kept_said(s: &State) -> usize {
    s.toasts.visible().iter().filter(|t| t.title == "Your changes are kept").count()
}

fn hired_name(s: &State) -> Option<&str> {
    s.crew_ui.editor.as_ref().map(|e| e.name.text.as_str())
}

/// Typed words never go by one press. The ✕ of the hire's tab threw them away until 2026-12, and a
/// test here asked for that.
#[test]
fn every_way_to_close_the_hires_tab_asks_first() {
    type Way = (&'static str, fn(&mut State));
    let ways: [Way; 4] = [
        ("the ✕", |s| s.session.workspace.close(HIRE)),
        ("Close tab", |s| s.close_active_tab()),
        ("Close All of it alone", |s| s.session.workspace.close_many(vec![HIRE.into()])),
        ("the ✕ while another tab is in front", |s| {
            s.session.workspace.step(Event::AddEditorTab("/w/alpha/a.md".into(), None));
            s.session.workspace.close(HIRE);
        }),
    ];
    for (way, press) in ways {
        let mut s = hiring(Start::Job);
        polled(&mut s);
        press(&mut s);
        polled(&mut s);
        assert_eq!((front(&s), hired_name(&s)), (Some(HIRE), Some("Sari")), "{way}");
        let mut rt = runtime_with(s, DESKTOP);
        rt.settle_all();
        rt.frame(0.016);
        assert!(says(&rt, "Throw this away?"), "{way}");
        tap_settled(&mut rt, "confirm");
        polled(&mut rt.state);
        assert!(rt.state.crew_ui.editor.is_none() && !present(&rt, "tab-crew-hire"), "{way}");
        assert_eq!(kept_said(&rt.state), 0, "{way}: they said so themselves");
    }

    let mut s = code();
    s.open_code_hire(Start::Job);
    polled(&mut s);
    s.session.workspace.close(HIRE);
    polled(&mut s);
    assert!(s.crew_ui.editor.is_none() && s.crew_ui.throw_away.is_none(), "nothing was typed");
}

#[test]
fn close_others_leaves_a_filled_hire_open() {
    let mut s = hiring(Start::Job);
    s.open_code_page(CrewTab::Activity);
    polled(&mut s);
    s.session.workspace.close_many(vec!["chat-chat-1".into(), HIRE.into()]);
    polled(&mut s);
    assert_eq!((front(&s), hired_name(&s)), (Some("crew-activity"), Some("Sari")));
    assert!(!s.open_chat_tabs().contains(&"chat-1".to_owned()));
    assert!(s.crew_ui.throw_away.is_none(), "nobody asked to close it");
    s.open_code_hire(Start::Job);
    assert_eq!((front(&s), hired_name(&s)), (Some(HIRE), Some("Sari")));
}

#[test]
fn a_filled_hire_whose_page_went_waits_for_hire_someone() {
    let mut s = hiring(Start::Job);
    s.session.workspace.step(Event::RemoveTab(HIRE.into()));
    polled(&mut s);
    polled(&mut s);
    assert_eq!((hired_name(&s), kept_said(&s)), (Some("Sari"), 1));
    s.open_code_hire(Start::Job);
    polled(&mut s);
    assert_eq!((front(&s), hired_name(&s), kept_said(&s)), (Some(HIRE), Some("Sari"), 0));

    let mut s = code();
    s.open_code_hire(Start::Job);
    s.session.workspace.step(Event::RemoveTab(HIRE.into()));
    polled(&mut s);
    assert!(s.crew_ui.editor.is_none() && kept_said(&s) == 0, "nothing was in it");
}

#[test]
fn close_tab_closes_crews_page() {
    let mut s = code();
    let before = record(&s);
    s.open_crew_home();
    s.close_active_tab();
    assert_eq!(front(&s), None);
    assert_eq!(record(&s), before);
}

#[test]
fn a_page_and_a_half_filled_hire_outlive_a_lost_link() {
    let mut s = picked();
    relink(&mut s);
    s.crew_code_tick();
    assert_eq!(front(&s), Some(HIRE));
    let e = s.crew_ui.editor.as_ref().expect("the form");
    assert_eq!(e.name.text, "Sari");
    assert_eq!(e.profile.as_ref().map(|p| p.id.as_str()), Some("reviewer"));

    let mut s = hiring(Start::Job);
    s.save_crew_member(false);
    s.begin();
    s.apply(Output::Status(Status::Live));
    let without = json!({"members": [{"id": "leo", "name": "Leo", "title": "Inbox", "brain": {"agentId": "assistant"}}]});
    s.apply(Output::WatchState { watch: WsWatchName::Crew, scope: String::new(), state: without });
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
    assert_eq!((e.agent.as_str(), e.model.as_str(), e.role.text.as_str()), ("assistant", "large", "Review every change."));
    let rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "Not copied: allow everything, the bypassPermissions mode. This teammate is set to Ask me first."));
    let mut s = rt.state;
    s.save_crew_member(false);
    let member = &payloads(&s, WsRequestType::CrewMemberUpsert)[0]["member"];
    assert_eq!(member["fromProfile"], "reviewer");
    assert_eq!(member["brain"], json!({"agentId": "assistant", "model": "large", "mode": null, "configOptions": {"effort": "high"}}));
    assert!(member.get("approvals").is_none());
}

/// A copy of a profile whose lax mode stays behind, on an agent that starts in `agent`'s mode.
fn copying(agent: &str, name: &str) -> State {
    let mut s = hiring(Start::Profile);
    s.session.composer.agents =
        vec![crate::composer::AgentConfig { id: agent.into(), name: name.into(), raw: json!({"id": agent, "name": name}) }];
    let profile = json!({"id": "reviewer", "agentId": agent, "agentName": name, "mode": "bypassPermissions", "approvals": "ask"});
    profiles_answered(&mut s, Ok(json!({"profiles": [profile]})));
    s.pick_hire_profile("reviewer");
    s
}

#[test]
fn the_form_says_what_a_hire_is_set_to_and_when_its_agent_acts_unasked() {
    const SET: &str = "Not copied: the bypassPermissions mode. This teammate is set to Ask me first.";
    const ACTS: &str = "Codex starts out doing some things without asking you.";
    for size in [TALL, (390.0, 2400.0)] {
        let rt = runtime_with(copying("acp-registry:claude-acp", "Claude"), size);
        assert!(says(&rt, SET) && !present(&rt, "crew-hire-acting-note"), "{size:?}");

        let rt = runtime_with(copying("acp-registry:codex-acp", "Codex"), size);
        assert!(says(&rt, SET) && says(&rt, ACTS), "{size:?}");

        let mut s = copying("acp-registry:claude-acp", "Claude");
        s.crew_ui.editor.as_mut().expect("the form").allow = true;
        let rt = runtime_with(s, size);
        assert!(says(&rt, "Not copied: the bypassPermissions mode."), "Without asking at {size:?}");
        assert!(present(&rt, "crew-hire-acting-note"));
    }
    // Crew's own form has no Before acting, and says it too.
    let mut s = copying("acp-registry:codex-acp", "Codex");
    let agents = s.session.composer.agents.clone();
    s.leave_code_tab(HIRE);
    s.crew.mode = WorkspaceMode::Crew;
    s.edit_crew_member(None);
    s.session.composer.agents = agents;
    s.crew_ui.editor.as_mut().expect("the form").agent = "acp-registry:codex-acp".into();
    let rt = runtime_with(s, TALL);
    let acts = "ChatGPT starts out doing some things without asking you.";
    assert!(says(&rt, acts) && !present(&rt, "crew-hire-acting"));
}

#[test]
fn the_hire_card_follows_the_agent_and_the_choice() {
    let tag = |s: State, words: &str| assert!(says(&runtime_with(s, TALL), words), "{words}");
    tag(copying("acp-registry:claude-acp", "Claude"), "Ask me first");
    tag(copying("acp-registry:codex-acp", "Codex"), "Asks sometimes");
    let mut s = copying("acp-registry:codex-acp", "Codex");
    s.crew_ui.editor.as_mut().expect("the form").allow = true;
    tag(s, "Without asking");
}

#[test]
fn a_hire_a_view_only_device_may_not_make_does_not_blame_a_careful_mode() {
    let mut s = hiring(Start::Profile);
    profiles_answered(&mut s, Ok(listed()));
    s.pick_hire_profile("planner");
    s.save_crew_member(false);
    assert_eq!(hire(&s)["brain"]["mode"], "plan");
    saved(&mut s, Err(APPROVE_NOT_ALLOWED));
    let error = s.crew_ui.editor.as_ref().and_then(|e| e.error.as_deref());
    assert_eq!(error, Some("This device can't approve, so hire Sari from one that can."));
}

#[test]
fn a_profile_start_needs_a_profile() {
    let mut s = hiring(Start::Profile);
    profiles_answered(&mut s, Ok(listed()));
    s.save_crew_member(false);
    assert!(payloads(&s, WsRequestType::CrewMemberUpsert).is_empty());
    assert!(s.crew_ui.editor.as_ref().is_some_and(|e| e.error.is_some() && !e.saving));
    s.pick_hire_profile("reviewer");
    s.save_crew_member(false);
    assert_eq!(hire(&s)["fromProfile"], "reviewer");
}

#[test]
fn a_profile_read_that_fails_can_be_tried_again() {
    let mut s = hiring(Start::Profile);
    profiles_answered(&mut s, Err("internal"));
    assert_eq!(s.crew_ui.profiles, Profiles::Failed);
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "crew-profiles-retry");
    rt.update(|s, _| profiles_answered(s, Ok(listed())));
    rt.frame(0.016);
    assert!(present(&rt, "crew-profile-reviewer"));
}

#[test]
fn the_list_of_profiles_fits_a_phone_and_takes_a_thumb() {
    let mut s = code();
    s.crew.mode = WorkspaceMode::Crew;
    s.edit_crew_member(None);
    s.crew_code_tick();
    profiles_answered(&mut s, Ok(listed()));
    let mut rt = runtime_with(s, PHONE);
    tap_settled(&mut rt, "crew-start-profile");
    for id in ["reviewer", "planner", "gone"] {
        let key = format!("crew-profile-{id}");
        let elements = rt.elements();
        let row = elements.iter().find(|e| e.key.as_deref() == Some(key.as_str())).expect("a row");
        assert!(row.rect[0] >= 0.0 && row.rect[0] + row.rect[2] <= PHONE.0, "{id} is inside the screen: {:?}", row.rect);
        assert!(row.rect[3] >= 44.0, "{id} is tall enough: {:?}", row.rect);
    }
    assert!(says(&rt, "missing is not installed on your computer"));
    tap(&mut rt, "crew-profile-gone");
    assert!(rt.state.crew_ui.editor.as_ref().is_some_and(|e| e.profile.is_none()), "its agent is not here");
    tap(&mut rt, "crew-profile-planner");
    let e = rt.state.crew_ui.editor.as_ref().expect("the form");
    assert_eq!(e.profile.as_ref().map(|p| p.id.as_str()), Some("planner"));
}

#[test]
fn what_a_hire_may_do_think_and_ask_is_saved() {
    let mut s = hiring(Start::Job);
    let effort = json!({"id": "effort", "category": "thought_level", "type": "select", "currentValue": "low",
        "options": [{"value": "low", "name": "Quick"}, {"value": "high", "name": "Deep"}]});
    let mut rt = runtime_with(s, TALL);
    assert!(!present(&rt, "crew-hire-thinking"), "no chat has shown this agent's levels");
    rt.update(|s, _| {
        s.session.chat.acp.agent_options_cache.insert("assistant".into(), json!({ "configOptions": [effort] }));
    });
    // The rows under the new one slide down to make room.
    rt.settle_all();
    rt.frame(0.048);
    tap(&mut rt, "crew-hire-thinking-high");
    tap(&mut rt, "crew-hire-just-do-it");
    assert!(present(&rt, "crew-hire-acting-note"));
    tap_settled(&mut rt, "crew-hire-can-ask");
    let leo = rt.state.crew.members.iter().position(|m| m.id == "leo").expect("Leo");
    tap_settled(&mut rt, &format!("crew-can-ask-menu-item{leo}"));
    assert!(present(&rt, "crew-hire-can-ask-leo"));
    s = rt.state;
    s.save_crew_member(false);
    let member = hire(&s);
    assert_eq!(member["brain"]["configOptions"], json!({"effort": "high"}));
    assert_eq!((&member["approvals"], &member["canAsk"]), (&json!("allowAll"), &json!(["leo"])));
    saved(&mut s, Err(APPROVE_NOT_ALLOWED));
    let error = s.crew_ui.editor.as_ref().and_then(|e| e.error.clone()).expect("an error");
    assert!(error.contains("so pick Ask me first"), "{error}");
}

#[test]
fn a_device_that_may_not_approve_cannot_pick_just_do_it() {
    let mut s = hiring(Start::Job);
    s.crew_ui.approvals.view_only = true;
    let mut rt = runtime_with(s, TALL);
    tap(&mut rt, "crew-hire-just-do-it");
    assert!(!rt.state.crew_ui.editor.as_ref().expect("the form").allow);
}

#[test]
fn a_hire_that_lands_after_its_page_was_left_opens_nothing() {
    let mut s = hiring(Start::Job);
    s.save_crew_member(false);
    s.session.workspace.step(Event::AddEditorTab("/w/alpha/a.md".into(), None));
    let before = record(&s);
    saved(&mut s, Ok(view()));
    assert!(s.crew_ui.editor.is_none());
    assert!(payloads(&s, WsRequestType::CrewMemberOpenChat).is_empty());
    assert_eq!(record(&s), before);
    assert!(s.toasts.visible().iter().any(|t| t.title == "Sari joined your crew"));
}

#[test]
fn a_first_chat_still_opening_does_not_follow_the_user_to_another_project() {
    let mut s = hiring(Start::Job);
    s.save_crew_member(false);
    saved(&mut s, Ok(view()));
    s.select_project("p-b");
    answer(
        &mut s,
        |p| matches!(p, Pending::Crew(Call::Open(id, _)) if id == "sari"),
        Ok(json!({"memberId": "sari", "chatId": "crew-sari"})),
    );
    assert!(!s.open_chat_tabs().contains(&"crew-sari".to_owned()));
}

#[test]
fn a_hire_that_landed_before_the_link_closed_opens_that_member() {
    let mut s = hiring(Start::Job);
    s.save_crew_member(false);
    relink(&mut s);
    assert!(s.crew_ui.editor.is_none(), "she is on the crew, so nothing asks to hire her again");
    assert_eq!(payloads(&s, WsRequestType::CrewMemberUpsert).len(), 1);
    assert_eq!(payloads(&s, WsRequestType::CrewMemberOpenChat).len(), 1);
}

#[test]
fn going_back_from_crews_page_shows_the_quick_chat_again() {
    let chat = Some(QuickView::Chat("chat-1".into()));
    let mut s = code();
    s.new_chat.quick = chat.clone();
    s.open_crew_home();
    assert_eq!(front(&s), Some(HOME));
    assert!(s.viewing().is_empty(), "nobody is reading it now");
    let mut rt = runtime_with(s, PHONE);
    tap(&mut rt, "code-crew-close");
    assert_eq!(front(&rt.state), None);
    assert_eq!(rt.state.new_chat.quick, chat);
}

#[test]
fn closing_the_page_closes_its_routine_dialog() {
    let mut s = code();
    s.open_crew_home();
    s.new_routine("leo");
    s.crew_code_tick();
    assert!(s.crew_ui.routines.dialog.is_some());
    s.leave_code_tab(HOME);
    s.crew_code_tick();
    assert!(s.crew_ui.routines.dialog.is_none());
    assert!(!s.toasts.visible().iter().any(|t| t.title == "Your changes are kept"), "nothing was in it");
}

#[test]
fn a_filled_routine_waits_when_its_page_is_closed() {
    let mut s = code();
    s.open_crew_home();
    s.new_routine("leo");
    s.crew_ui.routines.dialog.as_mut().expect("the dialog").message = TextEdit::new("Post the weekend promo.");
    s.leave_code_tab(HOME);
    s.crew_code_tick();
    assert!(s.crew_ui.routines.dialog.is_none());
    let toast = s.toasts.visible().last().and_then(|t| t.description.clone());
    assert_eq!(toast.as_deref(), Some("Start a new routine for Leo to go on where you were."));
    s.open_crew_home();
    s.new_routine("leo");
    assert_eq!(s.crew_ui.routines.dialog.as_ref().map(|d| d.message.text.as_str()), Some("Post the weekend promo."));
}

#[test]
fn the_card_says_how_the_member_really_acts() {
    let cases = [
        ("allowAll", "plan", "Without asking"),
        // This host does not say that it holds anybody to it.
        ("ask", "plan", "Ask me first"),
        ("ask", "", "Ask me first"),
        ("ask", "brand-new", "Ask me first"),
        ("ask", "acceptEdits", "Asks sometimes"),
        ("ask", "bypassPermissions", "Never asks"),
    ];
    for (approvals, mode, words) in cases {
        for size in [DESKTOP, PHONE] {
            let mut s = State::default();
            crew::code_first_chat_scene(&mut s);
            let sari = s.crew.members.iter_mut().find(|m| m.id == "sari").expect("Sari");
            sari.rest.insert("approvals".into(), json!(approvals));
            sari.rest.insert("brain".into(), json!({"agentId": "assistant", "mode": mode}));
            // A phone's header names them and has the rest in its menu, so there it is only what is unusual.
            let is_said = size == DESKTOP || words != "Ask me first";
            assert_eq!(says(&runtime_with(s, size), words), is_said, "{words} at {size:?}");
        }
    }
}

/// The host's own word on two agents and two members.
fn host_asks() -> Option<model::crew_asks::AsksView> {
    model::crew_asks::AsksView::read(Some(&json!({
        "members": {"sari": {"level": "never"}},
        "agents": {"claude-acp": {"level": "never"}, "codex-acp": {"level": "first", "mode": "ask", "readOnly": true}},
        "groups": {},
        "ownModeNotSet": {"sari": {"mode": "ask", "wanted": "agent"}},
    })))
}

#[test]
fn the_form_and_the_card_say_what_the_host_says_of_an_agent() {
    let mut s = copying("acp-registry:claude-acp", "Claude");
    s.crew.asks = host_asks();
    let rt = runtime_with(s, TALL);
    assert!(says(&rt, "Claude can't ask you first, so a message would never reach them. Pick another one, or Without asking."));
    let mut s = copying("acp-registry:codex-acp", "Codex");
    s.crew.asks = host_asks();
    let rt = runtime_with(s, TALL);
    assert!(says(&rt, "Codex only answers while it has to ask first. It changes nothing.") && says(&rt, "Only answers"));

    let card = |approvals: &str| {
        let mut s = State::default();
        crew::code_first_chat_scene(&mut s);
        let sari = s.crew.members.iter_mut().find(|m| m.id == "sari").expect("Sari");
        sari.rest.insert("approvals".into(), json!(approvals));
        s.crew.asks = host_asks();
        runtime_with(s, DESKTOP)
    };
    assert!(says(&card("ask"), "Can't ask first") && !present(&card("ask"), "crew-held-tag"));
    for (reach, words) in [(json!({"level": "first"}), "Ask me first"), (json!({"level": "first", "readOnly": true}), "Only answers")] {
        let mut s = State::default();
        crew::code_first_chat_scene(&mut s);
        s.crew.members.iter_mut().find(|m| m.id == "sari").expect("Sari").rest.insert("approvals".into(), json!("ask"));
        s.crew.asks = model::crew_asks::AsksView::read(Some(&json!({"members": {"sari": reach}})));
        assert!(says(&runtime_with(s, DESKTOP), words), "{words}");
    }
    assert!(says(&card("allowAll"), "Without asking") && says(&card("allowAll"), "Still in ask mode"));
}

#[test]
fn the_profile_card_says_whose_agent_cannot_ask() {
    let mut s = State::default();
    crew::code_home_empty_scene(&mut s);
    s.crew.asks = model::crew_asks::AsksView::read(Some(&json!({"agents": {"other-agent": {"level": "never"}}})));
    let mut rt = runtime_with(s, TALL);
    let said = |rt: &rune::Runtime<State>| {
        rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains("can't ask you first")))
    };
    assert!(said(&rt));
    rt.update_if(|s, _| {
        s.crew.asks = None;
        true
    });
    rt.frame(0.1);
    assert!(!said(&rt), "a host that does not say so");
}

#[test]
fn each_answer_in_a_members_chat_in_code_says_who_and_when() {
    for size in [DESKTOP, PHONE] {
        let mut s = State::default();
        crew::code_first_chat_scene(&mut s);
        let acp = &mut s.session.chat.acp;
        acp.pending_questions.clear();
        acp.sessions.get_mut("crew-sari").expect("her chat").active_turn = false;
        let messages = acp.messages.get_mut("crew-sari").expect("her messages");
        let hello = messages.last().expect("hello").timestamp;
        for (id, role, words) in [("more", "agent", "Send me one you like."), ("ask", "user", "The last one."), ("ok", "agent", "On it.")] {
            let message = json!({"id": id, "role": role, "streaming": false, "timestamp": hello, "blocks": [{"type": "text", "text": words}]});
            messages.push(serde_json::from_value(message).expect("a message"));
        }
        let rt = runtime_with(s, size);
        let time = |words: &str| words.len() == 5 && words.as_bytes()[2] == b':';
        let said: Vec<String> = rt
            .elements()
            .into_iter()
            .filter(|e| !e.exiting && e.path.contains("speaker-"))
            .filter_map(|e| e.text)
            .map(|words| if time(&words) { "time".to_owned() } else { words })
            .collect();
        assert_eq!(said, ["Sari", "time", "Sari", "time"], "once per answer at {size:?}");
    }
}

/// The first chat in Code with these messages in it: (id, role, words).
fn chatting(messages: &[(&str, &str, &str)], running: bool) -> State {
    let mut s = State::default();
    crew::code_first_chat_scene(&mut s);
    let acp = &mut s.session.chat.acp;
    acp.pending_questions.clear();
    acp.sessions.get_mut("crew-sari").expect("her chat").active_turn = running;
    let messages: Vec<Value> = messages
        .iter()
        .map(|(id, role, words)| json!({"id": id, "role": role, "streaming": false, "timestamp": 1.0, "blocks": [{"type": "text", "text": words}]}))
        .collect();
    acp.messages.insert("crew-sari".into(), serde_json::from_value(json!(messages)).expect("messages"));
    s
}

fn speakers(rt: &rune::Runtime<State>) -> usize {
    rt.elements().iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(|key| key.starts_with("speaker-"))).count()
}

#[test]
fn a_running_answer_has_one_name_and_a_part_of_one_has_none() {
    let rt = runtime_with(chatting(&[("ask", "user", "Write it."), ("a", "agent", "On it.")], true), DESKTOP);
    assert_eq!(speakers(&rt), 1);
    // The history before it is not loaded, so it can be the middle of an answer.
    let rt = runtime_with(chatting(&[("a", "agent", "On it.")], false), DESKTOP);
    assert_eq!(speakers(&rt), 0);
}

#[test]
fn a_chat_that_is_no_members_home_has_no_names() {
    let mut s = chatting(&[("ask", "user", "Write it."), ("a", "agent", "On it.")], false);
    s.crew.member_chat = model::crew::MemberChat::Idle;
    s.crew.members.iter_mut().for_each(|m| m.chat_id = None);
    let rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "Write it."), "the chat is on screen");
    assert_eq!(speakers(&rt), 0);
}

#[test]
fn a_hosts_post_in_code_is_not_the_persons_message() {
    let asked = "From Nina · Shop team\n\nStock\n\nCount the beans.";
    for size in [DESKTOP, PHONE] {
        let rt = runtime_with(chatting(&[("turn:crew-1", "user", asked), ("a", "agent", "14 kg.")], false), size);
        assert!(present(&rt, "crew-post-turn:crew-1"), "{size:?}");
        assert!(says(&rt, "From Nina · Shop team") && says(&rt, "Stock\n\nCount the beans."), "{size:?}");
        assert_eq!(speakers(&rt), 1);
        let rt = runtime_with(chatting(&[("mine", "user", asked), ("a", "agent", "14 kg.")], false), size);
        assert!(!present(&rt, "crew-post-mine"), "a person can write that too");
        // The other actions on it are Copy's alone: there is nothing of the person's to edit.
        assert!(labelled(&rt, "Edit"), "{size:?}");
        let rt = runtime_with(chatting(&[("turn:crew-1", "user", asked)], false), size);
        assert!(present(&rt, "copy:message:crew-sari:turn:crew-1-action") && !labelled(&rt, "Edit"), "{size:?}");
    }
}

/// What a person wrote in a group can answer a message there.
#[test]
fn a_reply_in_a_groups_post_in_code_is_drawn_as_a_quote() {
    let asked = |typed: &str| format!("Group · Shop team\n\n> Bima: 14 kg are roasted.{typed}");
    for size in [DESKTOP, PHONE] {
        let rt = runtime_with(chatting(&[("turn:crew-1", "user", &asked("\n\nKeep ten.")), ("a", "agent", "Done.")], false), size);
        assert!(says(&rt, "Bima: 14 kg are roasted.") && says(&rt, "Keep ten."), "{size:?}");
        let rt = runtime_with(chatting(&[("turn:crew-1", "user", &asked("")), ("a", "agent", "Done.")], false), size);
        assert!(says(&rt, "Bima: 14 kg are roasted."), "{size:?}: only files went with it");
    }
}

#[test]
fn a_started_idea_in_code_is_the_hosts_post() {
    let idea = "Idea · Answer Pak Budi\n\nSee https://example.com/a";
    // The second start of an idea whose first one was stopped.
    for id in ["turn:idea-7f", "turn:idea-7f-1"] {
        let rt = runtime_with(chatting(&[(id, "user", idea), ("a", "agent", "Done.")], false), DESKTOP);
        assert!(present(&rt, &format!("crew-post-{id}")), "{id}");
        assert!(says(&rt, "Idea · Answer Pak Budi") && says(&rt, "See https://example.com/a"), "{id}: plain text");
        assert!(!labelled(&rt, "Edit"), "{id}");
    }
}

#[test]
fn a_long_idea_title_wraps_in_code() {
    let title = "Answer the forty customers who asked about the Gayo Wine promo before Saturday 10";
    let idea = format!("Idea · {title}\n\nStart with the oldest.");
    let rt = runtime_with(chatting(&[("turn:idea-7f", "user", &idea), ("a", "agent", "Done.")], false), PHONE);
    let words = format!("Idea · {title}");
    let row = rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some(words.as_str())).expect("the title");
    assert!(row.rect[3] > 40.0, "it takes the lines it needs: {:?}", row.rect);
    assert!(row.rect[0] + row.rect[2] <= PHONE.0, "inside the screen: {:?}", row.rect);
}

fn labelled(rt: &rune::Runtime<State>, label: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.label.as_deref() == Some(label))
}

#[test]
fn an_agent_switch_keeps_the_hosts_posts_in_code() {
    let rt = runtime_with(chatting(&[("switch-splice:old:turn:crew-1", "user", "From Nina\n\nStock"), ("a", "agent", "14 kg.")], false), DESKTOP);
    assert!(present(&rt, "crew-post-switch-splice:old:turn:crew-1"));
}

#[test]
fn a_limit_notice_is_a_post_only_in_a_members_chat() {
    let moved = "Troupe moved this chat from Claude account Work to Home because Work reached its weekly limit. Continue the task.";
    let messages = [("turn:claude-limit-1", "user", moved), ("a", "agent", "Done.")];
    let rt = runtime_with(chatting(&messages, false), DESKTOP);
    assert!(present(&rt, "crew-post-turn:claude-limit-1") && says(&rt, "Troupe moved this chat from Claude account Work to Home"));
    let mut s = chatting(&messages, false);
    s.crew.member_chat = model::crew::MemberChat::Idle;
    s.crew.members.iter_mut().for_each(|m| m.chat_id = None);
    assert!(!present(&runtime_with(s, DESKTOP), "crew-post-turn:claude-limit-1"));
}

#[test]
fn a_members_chat_in_code_names_them_and_lines_up_with_their_card() {
    let mut s = State::default();
    crew::code_first_chat_scene(&mut s);
    // Her question has the composer's place while it waits.
    s.session.chat.acp.pending_questions.clear();
    let rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "Sari's folder") && !says(&rt, "Current checkout"));
    for part in ["agent", "connectors"] {
        assert!(!present(&rt, &format!("composer-chat-crew-sari-{part}")), "what she runs on and works with is in About Sari: {part}");
    }
    let rect = |key: &str| {
        let found = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting);
        found.unwrap_or_else(|| panic!("no element keyed {key}")).rect
    };
    let (card, composer) = (rect("code-crew-card-sari"), rect("composer-chat-crew-sari-tray"));
    assert!((card[0] - composer[0]).abs() <= 1.5 && (card[2] - composer[2]).abs() <= 1.5, "{card:?} over {composer:?}");
}

#[test]
fn the_members_table_counts_todays_runs_and_settings_open_in_crew() {
    let mut s = code();
    s.session.status = Status::Live;
    s.open_crew_home();
    s.crew_routines_tick();
    s.crew_routines_watched(&json!({"routines": []}));
    s.crew_routines_tick();
    let midnight = crate::ids::day_start(crate::ids::now_ms()) as i64;
    let run = |id: &str, member: &str, status: &str, at: i64| {
        json!({"runId": id, "routineId": "r", "memberId": member, "status": status, "startedAt": at})
    };
    answer(
        &mut s,
        |p| matches!(p, Pending::Crew(Call::Routine(Act::Runs(RunsOf::Today), _))),
        Ok(json!({"runs": [
            run("a", "leo", "succeeded", midnight), run("b", "leo", "failed", midnight + 1),
            run("c", "leo", "skipped", midnight + 1), run("d", "leo", "succeeded", midnight - 1)
        ]})),
    );
    let mut rt = runtime_with(s, DESKTOP);
    let runs = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("code-crew-runs-leo"));
    assert_eq!(runs.and_then(|e| e.text).as_deref(), Some("2 jobs"));
    tap(&mut rt, "code-crew-settings");
    assert!(rt.state.in_crew());
    assert_eq!(rt.state.crew.crew_page, model::crew::CrewPage::Settings);
}

/// What somebody did today and what they do now are apart, and the second ends where the row does.
#[test]
fn the_members_table_has_the_status_at_its_right_edge() {
    let mut s = State::default();
    crew::code_home_scene(&mut s);
    let rt = runtime_with(s, DESKTOP);
    let of = |key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).rect;
    let (row, jobs, status) = (of("code-crew-row-leo"), of("code-crew-runs-leo"), of("code-crew-status-leo"));
    assert!((status[0] + status[2] - (row[0] + row[2] - 16.0)).abs() <= 1.0, "{status:?} in {row:?}");
    assert!(status[0] - (jobs[0] + jobs[2]) >= 24.0, "{jobs:?}, then {status:?}");
}

#[test]
fn a_teammate_without_an_ai_is_not_set_up() {
    for (read, words) in [(true, "Not set up"), (false, "")] {
        let mut s = State::default();
        crew::code_home_scene(&mut s);
        s.session.composer.agents_read = read;
        s.crew.members.iter_mut().filter(|m| m.id == "leo").for_each(|m| drop(m.rest.remove("brain")));
        // Claude was taken off the computer.
        s.session.composer.agents.retain(|agent| agent.id != "claude-acp");
        let rt = runtime_with(s, DESKTOP);
        let ai = |id: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(id)).and_then(|e| e.text).unwrap_or_default();
        assert_eq!(ai("code-crew-ai-leo"), words, "the list of AIs was read: {read}");
        assert_eq!(ai("code-crew-ai-mia"), if read { "Not set up" } else { "Claude" }, "read: {read}");
    }
}

#[test]
fn a_phone_names_the_page_once() {
    for (size, titles) in [(DESKTOP, 1), (PHONE, 0)] {
        for scene in [crew::code_home_scene as fn(&mut State), crew::code_home_empty_scene] {
            let mut s = State::default();
            scene(&mut s);
            let rt = runtime_with(s, size);
            let large = |e: &rune::ElementInfo| e.text.as_deref() == Some("Crew") && e.text_style.as_ref().is_some_and(|style| style.size > 20.0);
            assert_eq!(rt.elements().iter().filter(|e| large(e)).count(), titles, "{size:?}");
        }
    }
}

#[test]
fn an_archived_group_is_not_listed_in_code() {
    let mut s = code();
    let team = vec!["mia".to_owned(), "leo".to_owned()];
    let mut old = CrewGroupView::new("old".into(), "Old".into(), team.clone());
    old.archived = true;
    s.crew.groups = vec![CrewGroupView::new("shop-team".into(), "Shop team".into(), team), old];
    s.open_crew_home();
    let rt = runtime_with(s, TALL);
    assert!(present(&rt, "code-crew-group-shop-team") && present(&rt, "crew-rail-group-shop-team"));
    assert!(!present(&rt, "code-crew-group-old") && !present(&rt, "crew-rail-group-old"));
}

#[test]
fn a_crew_page_from_code_starts_nobodys_agent_and_leads_back_to_code() {
    use model::crew::CrewPage;
    for home in [true, false] {
        let mut s = code();
        s.crew.groups = vec![CrewGroupView::new("shop-team".into(), "Shop team".into(), vec!["mia".into(), "leo".into()])];
        s.crew.last_crew_page = CrewPage::Member { id: "mia".into() };
        if home {
            s.open_crew_home();
        }
        s.leave_code_for(CrewPage::Group { id: "shop-team".into() });
        assert!(payloads(&s, WsRequestType::CrewMemberOpenChat).is_empty(), "nobody asked for Mia");
        let mut rt = runtime_with(s, PHONE);
        tap(&mut rt, "crew-group-back");
        assert!(!rt.state.in_crew());
        assert_eq!(front(&rt.state), home.then_some(HOME), "where the group was opened from");

        // Another way to the same page leads to Today.
        let mut s = rt.state;
        s.switch_workspace(WorkspaceMode::Crew);
        assert_eq!(s.crew.crew_page, CrewPage::Group { id: "shop-team".into() });
        let mut rt = runtime_with(s, PHONE);
        tap(&mut rt, "crew-group-back");
        assert!(rt.state.in_crew());
        assert_eq!(rt.state.crew.crew_page, CrewPage::Today);
    }
}

#[test]
fn settings_and_a_new_group_from_code_start_nobodys_agent() {
    let goes: [(fn(&mut State), bool); 2] =
        [(|s| s.leave_code_for(model::crew::CrewPage::Settings), true), (State::new_group, false)];
    for (go, leaves) in goes {
        let mut s = code();
        s.crew.last_crew_page = model::crew::CrewPage::Member { id: "mia".into() };
        go(&mut s);
        assert_eq!(s.in_crew(), leaves);
        assert!(payloads(&s, WsRequestType::CrewMemberOpenChat).is_empty());
    }
}

#[test]
fn a_member_opened_from_code_leads_back_to_code() {
    let mut s = code();
    s.open_in_crew("leo");
    let mut rt = runtime_with(s, PHONE);
    tap(&mut rt, "crew-member-back");
    assert!(!rt.state.in_crew());

    let mut s = rt.state;
    s.open_in_crew("leo");
    s.open_crew_page(model::crew::CrewPage::Today);
    s.open_crew_member("leo");
    let mut rt = runtime_with(s, PHONE);
    tap(&mut rt, "crew-member-back");
    assert!(rt.state.in_crew(), "opened from Today since");

    let mut s = rt.state;
    s.switch_workspace(WorkspaceMode::Code);
    s.open_in_crew("leo");
    relink(&mut s);
    s.leave_crew_page();
    assert!(!s.in_crew(), "the way back outlives a lost link");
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
    assert_eq!((e.start, e.profile.is_none(), e.model.as_str()), (Start::Job, true, ""));
    assert_eq!(e.role.text, "Mine", "a job writes only a role nobody typed");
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
    let mut rt = runtime_with(s, DESKTOP);
    tap_settled(&mut rt, "crew-start");
    assert!(says(&rt, "Blank") && !says(&rt, "Sub-agent profile"));
}

#[test]
fn crews_own_hire_page_starts_from_a_profile_too() {
    let mut s = code();
    s.crew.mode = WorkspaceMode::Crew;
    s.edit_crew_member(None);
    assert!(s.crew_code_tick() && !s.crew_code_tick(), "the profiles are read once, as the page opens");
    let mut rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-job-Writer"));
    assert!(!present(&rt, "crew-start-profile"), "no link before there is something to copy");
    rt.update(|s, _| profiles_answered(s, Ok(listed())));
    rt.frame(0.016);
    tap(&mut rt, "crew-start-profile");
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
    assert_eq!(front(&s), None, "the hire's tab closed");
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
    tap_settled(&mut rt, "code-crew-card-more-sari");
    assert!(says(&rt, "Open in Crew"));
    tap_settled(&mut rt, "code-crew-card-menu-item0");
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
    s.leave_code_tab(HIRE);
    assert!(s.crew_ui.editor.is_some(), "a hire on its way keeps its form");
    saved(&mut s, Err("internal"));
    assert!(s.crew_ui.editor.is_none());
    assert!(s.toasts.visible().iter().any(|t| t.title == "Sari couldn't be hired"));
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
    assert!(!present(&rt, "code-crew-close"), "one way back, in the header");
    tap(&mut rt, "crew-job-Writer");
    assert!(present(&rt, "crew-hire-acting") && present(&rt, "crew-hire-can-ask"), "the phone form has them too");
    tap(&mut rt, "crew-phone-hire-back");
    tap(&mut rt, "crew-phone-hire-close");
    assert!(!present(&rt, "crew-hire-dialog"));
    assert!(rt.state.crew_ui.editor.is_none());
}

#[test]
fn every_scene_draws_on_a_desktop_and_a_phone() {
    let scenes: [(fn(&mut State), &str); 4] = [
        (crew::code_home_empty_scene, "code-crew-start-profile"),
        (crew::code_home_scene, "code-crew-row-leo"),
        // A phone goes on to the form once a profile is picked.
        (crew::code_hire_profile_scene, "crew-hire-copied"),
        (crew::code_first_chat_scene, "chat-transcript-crew-sari"),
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
