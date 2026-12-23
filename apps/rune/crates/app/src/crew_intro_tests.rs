//! The first message a member's chat gets: a hire speaks first and once, Today's field waits for
//! the chat, and the hire form's apps reach the host.

use client::ws::{Command, Output};
use model::crew::CrewPage;
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::{DeviceAccess, WsError, WsRequestType};

use crate::crew::members::Call;
use crate::sync::Pending;
use crate::tests::{connected, present, runtime_with, tap};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 1000.0);
const PHONE: (f32, f32) = (390.0, 844.0);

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

fn prompts(s: &State) -> Vec<Value> {
    payloads(s, WsRequestType::SendPrompt)
}

fn opens(s: &State) -> Vec<Value> {
    payloads(s, WsRequestType::CrewMemberOpenChat)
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

fn open_answered(s: &mut State, member: &str, result: Result<&str, &str>) {
    let result = result.map(|chat| json!({"memberId": member, "chatId": chat}));
    answer(s, |p| matches!(p, Pending::Crew(Call::Open(id, _)) if id == member), result);
}

fn view() -> Value {
    json!({"members": [
        {"id": "leo", "name": "Leo", "title": "Inbox", "brain": {"agentId": "assistant"}},
        {"id": "sari", "name": "Sari", "title": "Writer", "brain": {"agentId": "assistant"},
         "createdAt": crate::ids::now_ms() as u64}
    ]})
}

/// Sari was hired from the page and her chat is opening.
fn hired() -> State {
    let mut s = connected();
    crew::hire_scene(&mut s);
    s.save_crew_member(false);
    answer(&mut s, |p| matches!(p, Pending::Crew(Call::Save { .. })), Ok(view()));
    s
}

/// Sari's chat opened and its empty transcript arrived.
fn chat_loaded(s: &mut State) {
    open_answered(s, "sari", Ok("crew-sari"));
    s.install_new_chat("crew-sari", "agent-1");
}

fn said(role: &str, words: &str) -> model::acp::types::ChatMessage {
    serde_json::from_value(json!({
        "id": "m-1", "role": role, "streaming": false, "timestamp": 1.0,
        "blocks": [{"type": "text", "text": words}]
    }))
    .expect("a message")
}

/// Today with Leo and Sari on the crew, neither started.
fn today() -> State {
    let mut s = connected();
    crew::members_scene(&mut s);
    s.crew.apply_watch(view()).expect("a crew view");
    s.rail.live.activity.sessions.clear();
    s.open_crew_page(CrewPage::Today);
    s
}

#[test]
fn a_hire_speaks_first_once_with_the_marker_on_record() {
    let mut s = hired();
    assert_eq!(s.crew.crew_page, CrewPage::Member { id: "sari".into() });
    s.crew_intro_tick();
    assert!(prompts(&s).is_empty(), "the chat has not opened");
    open_answered(&mut s, "sari", Ok("crew-sari"));
    s.crew_intro_tick();
    assert!(prompts(&s).is_empty(), "the chat has not loaded");
    s.install_new_chat("crew-sari", "agent-1");
    s.crew_intro_tick();
    s.crew_intro_tick();
    let sent = prompts(&s);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["sessionId"], "crew-sari");
    assert_eq!(sent[0]["content"][0]["text"], json!(model::crew_intro::first_prompt("Writer")));
    assert_eq!(sent[0]["displayContent"], json!([{"type": "text", "text": "Hired · Writer"}]));

    let bubble = &s.session.chat.acp.messages["crew-sari"][0];
    let marker = format!("crew-hired-marker-{}", bubble.id);
    assert_eq!(bubble.blocks, [json!({"type": "text", "text": "Hired · Writer"})]);
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, &marker), "the marker is a work row");
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Hired today")));
}

#[test]
fn an_edit_sends_no_hello() {
    let mut s = connected();
    crew::members_scene(&mut s);
    s.edit_crew_member(Some("leo"));
    s.save_crew_member(false);
    answer(&mut s, |p| matches!(p, Pending::Crew(Call::Save { .. })), Ok(view()));
    assert_eq!(s.crew_ui.intro.pending, None);
}

#[test]
fn a_chat_with_messages_gets_no_hello() {
    let mut s = hired();
    chat_loaded(&mut s);
    s.session.chat.acp.messages.insert("crew-sari".into(), vec![said("agent", "Hi")]);
    s.crew_intro_tick();
    assert!(prompts(&s).is_empty());
    assert_eq!(s.crew_ui.intro.pending, None, "and none later");
}

#[test]
fn paused_and_read_only_get_no_hello() {
    let blocks: [fn(&mut State); 4] = [
        |s| s.crew.members.iter_mut().for_each(|m| m.paused = true),
        |s| s.crew.paused_until = Some(crate::ids::now_ms() as u64 + 60_000),
        |s| s.crew.read_only = true,
        |s| s.device_trust.list.current_device_access = Some(DeviceAccess::ViewOnly),
    ];
    for (n, block) in blocks.into_iter().enumerate() {
        let mut s = hired();
        chat_loaded(&mut s);
        block(&mut s);
        s.crew_intro_tick();
        assert!(prompts(&s).is_empty(), "case {n}");
        assert_eq!(s.crew_ui.intro.pending, None, "case {n}");
    }
}

#[test]
fn leaving_before_the_chat_loads_sends_nothing() {
    let mut s = hired();
    s.open_crew_page(CrewPage::Today);
    s.crew_intro_tick();
    s.open_crew_member("sari");
    chat_loaded(&mut s);
    s.crew_intro_tick();
    assert!(prompts(&s).is_empty());
}

#[test]
fn a_relink_never_sends_a_second_hello() {
    let mut s = hired();
    chat_loaded(&mut s);
    s.crew_intro_tick();
    let turn = prompts(&s)[0]["turnId"].clone();
    relink(&mut s);
    s.crew_intro_tick();
    assert!(prompts(&s).iter().all(|p| p["turnId"] == turn), "only the ledger may resend that turn");
}

#[test]
fn a_hello_that_waited_through_a_relink_goes_out_once() {
    let mut s = hired();
    relink(&mut s);
    assert!(prompts(&s).is_empty());
    s.install_new_chat("crew-sari", "agent-1");
    s.crew_intro_tick();
    s.crew_intro_tick();
    assert_eq!(prompts(&s).len(), 1);
}

/// The link comes back and Sari's chat opens again.
fn relink(s: &mut State) {
    s.begin();
    s.apply(Output::Status(client::link::Status::Live));
    s.apply(Output::WatchState {
        watch: troupe_protocol::ws::WsWatchName::Crew,
        scope: String::new(),
        state: view(),
    });
    open_answered(s, "sari", Ok("crew-sari"));
}

#[test]
fn a_refused_hello_leaves_an_empty_chat_with_a_way_to_try_again() {
    let mut s = hired();
    chat_loaded(&mut s);
    s.crew_intro_tick();
    answer(&mut s, |p| matches!(p, Pending::Prompt { .. }), Err("internal"));
    s.crew_intro_tick();
    assert_eq!(prompts(&s).len(), 1, "it never loops");
    assert!(s.session.chat.acp.messages["crew-sari"].is_empty());
    assert_eq!(s.session.chat.acp.sessions["crew-sari"].last_error, None);
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "crew-say-hello");
    let sent = prompts(&rt.state);
    assert_eq!(sent.len(), 2);
    assert_ne!(sent[0]["turnId"], sent[1]["turnId"]);
}

#[test]
fn today_starts_a_member_only_when_pressed() {
    let mut rt = runtime_with(today(), DESKTOP);
    rt.update(|s, _| {
        s.crew_intro_tick();
    });
    assert!(present(&rt, "crew-today-hello-leo"));
    assert!(present(&rt, "crew-today-hello-sari"));
    assert!(opens(&rt.state).is_empty());
    tap(&mut rt, "crew-today-hello-sari");
    let mut s = rt.state;
    assert_eq!(opens(&s), [json!({"memberId": "sari"})], "and only the one pressed");
    assert!(prompts(&s).is_empty());
    chat_loaded(&mut s);
    s.crew_intro_tick();
    assert_eq!(prompts(&s).len(), 1);
}

#[test]
fn what_is_typed_on_today_reaches_the_member_it_names() {
    let mut s = today();
    s.crew.last_member = Some("sari".into());
    s.crew_ui.intro.ask = TextEdit::new("  Write a caption  ");
    let mut rt = runtime_with(s, DESKTOP);
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Goes to Sari")));
    tap(&mut rt, "crew-today-ask-send");
    let mut s = rt.state;
    assert_eq!(opens(&s), [json!({"memberId": "sari"})]);
    assert_eq!(s.crew_ui.intro.ask.text.trim(), "Write a caption", "kept until it is sent");
    chat_loaded(&mut s);
    s.crew_intro_tick();
    let sent = prompts(&s);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["content"][0]["text"], "Write a caption");
    assert_eq!(sent[0].get("displayContent"), None);
    assert!(s.crew_ui.intro.ask.text.is_empty());

    answer(&mut s, |p| matches!(p, Pending::Prompt { .. }), Err("internal"));
    assert_eq!(s.crew_ui.intro.ask.text, "Write a caption", "a refusal gives the words back");
    assert!(s.crew_ui.intro.ask_failed);
}

#[test]
fn today_keeps_the_words_when_the_chat_cannot_open() {
    let mut s = today();
    s.crew_ui.intro.ask = TextEdit::new("Sort my email");
    s.send_today_ask();
    open_answered(&mut s, "leo", Err("internal"));
    s.crew_intro_tick();
    assert!(prompts(&s).is_empty());
    assert_eq!(s.crew_ui.intro.pending, None);
    s.open_crew_page(CrewPage::Today);
    let rt = runtime_with(s, DESKTOP);
    assert_eq!(rt.state.crew_ui.intro.ask.text, "Sort my email");
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Not sent. Your words are still here.")));
}

#[test]
fn an_idea_fills_the_field_and_sends_nothing() {
    let mut s = State::default();
    crew::today_first_day_scene(&mut s);
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "crew-today-try-0");
    assert_eq!(rt.state.crew_ui.intro.ask.text, "Sort this week's email");
    assert!(opens(&rt.state).is_empty());
}

#[test]
fn the_apps_picked_in_the_hire_form_are_saved_with_the_member() {
    let mut s = State::default();
    crew::hire_apps_scene(&mut s);
    s.crew_ui.editor.as_mut().expect("the form").apps.clear();
    let mut rt = runtime_with(s, (1440.0, 1200.0));
    assert!(present(&rt, "crew-hire-app-instagram-sign-in"));
    assert!(!present(&rt, "crew-hire-app-drive-sign-in"));
    tap(&mut rt, "crew-hire-app-instagram-switch");
    tap(&mut rt, "crew-hire-app-drive-switch");
    tap(&mut rt, "crew-hire-app-instagram-switch");
    rt.state.save_crew_member(false);
    let sent = payloads(&rt.state, WsRequestType::CrewMemberUpsert);
    assert_eq!(sent[0]["member"]["mcpServers"], json!(["drive"]));
}

#[test]
fn with_no_agent_the_hire_form_leads_to_the_agents_page() {
    let mut s = State::default();
    crew::hire_no_agent_scene(&mut s);
    let mut rt = runtime_with(s, (1440.0, 1200.0));
    tap(&mut rt, "crew-hire-install-agent");
    assert_eq!(rt.state.settings_ui.page, Some(model::settings::agents::PAGE));
}

#[test]
fn new_gives_way_to_a_badge_that_says_more() {
    let mut s = today();
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-member-sari-new"));
    assert!(!present(&rt, "crew-member-leo-new"), "Leo has no hire date");
    s = rt.state;
    s.crew.members[1].paused = true;
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-member-sari-paused"));
    assert!(!present(&rt, "crew-member-sari-new"));
}

#[test]
fn every_scene_draws_on_a_desktop_and_a_phone() {
    let scenes: [(fn(&mut State), &str); 5] = [
        (crew::hire_apps_scene, "crew-hire-app-drive"),
        (crew::hire_no_apps_scene, "crew-hire-browse-apps"),
        (crew::hire_no_agent_scene, "crew-hire-install-agent"),
        (crew::first_chat_scene, "crew-hired-marker-turn:hired"),
        (crew::today_first_day_scene, "crew-today-hello-nina"),
    ];
    for size in [DESKTOP, PHONE] {
        for (scene, key) in scenes {
            let mut s = State::default();
            scene(&mut s);
            assert!(present(&runtime_with(s, size), key), "{key} at {size:?}");
        }
    }
}
