//! The first message a member's chat gets: a hire speaks first and once, Today's field waits for
//! the chat, and the hire form's apps reach the host.

use client::ws::{Command, Output};
use model::crew::CrewPage;
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::{DeviceAccess, WsError, WsEvent, WsEventType, WsRequestType};

use crate::composer::Host;
use crate::composer_attach::ReadFile;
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
    chat_opened(s, "sari", "crew-sari");
}

fn chat_opened(s: &mut State, member: &str, chat: &str) {
    open_answered(s, member, Ok(chat));
    s.install_new_chat(chat, "agent-1");
}

/// The host put the newest prompt on record and says so.
fn echo(s: &mut State) {
    let sent = prompts(s).pop().expect("a prompt");
    let content = sent.get("displayContent").unwrap_or(&sent["content"]).clone();
    s.chat_event(WsEvent {
        sid: Some("crew-sari".into()),
        seq: 1,
        kind: WsEventType::UserPrompt,
        payload: json!({
            "agentId": "agent-1", "sessionId": "crew-sari", "turnId": sent["turnId"], "content": content
        }),
    });
}

fn refuse(s: &mut State) {
    answer(s, |p| matches!(p, Pending::Prompt { .. }), Err("internal"));
}

/// Sari's hello is on record, and her first turn failed after that.
fn hello_failed_midway() -> State {
    let mut s = hired();
    chat_loaded(&mut s);
    s.crew_intro_tick();
    echo(&mut s);
    refuse(&mut s);
    s
}

fn hidden() -> Value {
    json!([{"type": "text", "text": model::crew_intro::first_prompt("Writer")}])
}

fn markers(rt: &rune::Runtime<State>) -> usize {
    rt.elements().iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("crew-hired-marker-"))).count()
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
    refuse(&mut s);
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
fn a_hello_the_host_took_stays_when_its_turn_fails() {
    let s = hello_failed_midway();
    let messages = &s.session.chat.acp.messages["crew-sari"];
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].blocks, [json!({"type": "text", "text": "Hired · Writer"})]);
    let error = &s.session.chat.acp.sessions["crew-sari"].last_error;
    assert!(matches!(error, Some(Some(_))), "the chat says what went wrong: {error:?}");
    let rt = runtime_with(s, DESKTOP);
    assert_eq!(markers(&rt), 1);
    assert!(!present(&rt, "crew-say-hello"));
}

#[test]
fn retry_sends_the_hidden_prompt_under_its_marker() {
    let mut s = hello_failed_midway();
    s.retry_last_turn("crew-sari");
    let sent = prompts(&s);
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1]["content"], hidden());
    assert_eq!(sent[1]["displayContent"], json!([{"type": "text", "text": "Hired · Writer"}]));
    assert_eq!(markers(&runtime_with(s, DESKTOP)), 1, "she was hired once");
}

#[test]
fn a_stopped_chats_retry_sends_the_hidden_prompt_too() {
    let s = hello_failed_midway();
    let retry = s.stopped_retry_wire("crew-sari", None).expect("something to send");
    assert_eq!(json!(retry.wire), hidden());
    assert_eq!(json!(retry.display), json!([{"type": "text", "text": "Hired · Writer"}]));
}

#[test]
fn a_queued_hello_keeps_its_hidden_prompt_and_offers_no_edit() {
    let mut s = hired();
    chat_loaded(&mut s);
    s.crew_intro_tick();
    answer(&mut s, |p| matches!(p, Pending::Prompt { .. }), Err("rate_limited"));
    let item = &s.session.chat.acp.prompt_queues["crew-sari"][0];
    assert_eq!(item["blocks"], hidden());
    assert_eq!(item["recordDisplay"], true);
    let rows = s.queue_rows(&crate::composer::Host::Chat("crew-sari".into()));
    assert_eq!(rows.len(), 1);
    assert!(!rows[0].editable, "Edit would send the marker as words");
}

#[test]
fn a_hire_left_before_the_hello_is_offered_it_on_today() {
    let mut s = today();
    let mut crew = view();
    crew["members"][1]["chatId"] = json!("crew-sari");
    s.crew.apply_watch(crew).expect("a crew view");
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-today-hello-sari"));
    let mut s = rt.state;
    s.session.chat.acp.messages.insert("crew-sari".into(), vec![said("agent", "Hi")]);
    assert!(!present(&runtime_with(s, DESKTOP), "crew-today-hello-sari"));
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

    refuse(&mut s);
    assert_eq!(s.crew_ui.intro.ask.text, "Write a caption", "a refusal gives the words back");
    assert!(s.crew_ui.intro.ask_failed);
}

fn read_file(name: &str, text: &str) -> ReadFile {
    ReadFile { name: name.into(), mime: Some("text/csv".into()), size: text.len(), bytes: text.as_bytes().to_vec() }
}

/// "Check this" with a file of orders, sent on Today to Sari, whose chat has opened.
fn asked_with_a_file(takes_files: bool) -> State {
    let mut s = today();
    s.crew.last_member = Some("sari".into());
    s.crew_ui.intro.ask = TextEdit::new("Check this");
    s.attach_files(&Host::Today, vec![read_file("orders.csv", "Gayo,12")]);
    let mut rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-today-add"));
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("orders.csv")), "it waits over the words");
    tap(&mut rt, "crew-today-ask-send");
    let mut s = rt.state;
    s.session.chat.acp.agents.insert("agent-1".into(), json!({ "capabilities": { "promptCapabilities": { "embeddedContext": takes_files } } }));
    chat_loaded(&mut s);
    s.crew_intro_tick();
    s
}

#[test]
fn a_file_added_on_today_goes_with_the_words_and_comes_back_with_them() {
    let mut s = asked_with_a_file(true);
    let sent = prompts(&s);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["content"][0]["text"], "Check this");
    assert_eq!(sent[0]["content"][1]["resource"]["text"], "Gayo,12");
    let waiting = |s: &State| s.draft(&Host::Today).map_or(0, |draft| draft.attachments.len());
    assert_eq!(waiting(&s), 0, "it went out");

    refuse(&mut s);
    assert_eq!((s.crew_ui.intro.ask.text.as_str(), waiting(&s)), ("Check this", 1), "a refusal gives both back");
}

/// As on a group's box: it says so while the file is held over it.
#[test]
fn a_file_dropped_on_todays_box_waits_over_the_words() {
    let path = std::env::temp_dir().join(format!("troupe-today-drop-{}.csv", std::process::id()));
    std::fs::write(&path, "Gayo,12").expect("the file");
    let mut rt = runtime_with(today(), DESKTOP);
    let at = rt.find("crew-today-box-tray").expect("the box");
    rt.drag_files(vec![path.clone()], Some(at));
    rt.frame(0.016);
    rt.frame(0.016);
    assert!(present(&rt, "crew-today-box-drop-overlay"));
    rt.drop_files(vec![path.clone()], Some(at));
    rt.frame(0.016);
    rt.frame(0.016);
    let waits = rt.state.draft(&Host::Today).map_or(0, |draft| draft.attachments.len());
    assert!(waits == 1 && !present(&rt, "crew-today-box-drop-overlay"));

    let mut s = today();
    s.crew.read_only = true;
    let mut rt = runtime_with(s, DESKTOP);
    rt.drag_files(vec![path.clone()], Some(at));
    rt.frame(0.016);
    rt.drop_files(vec![path.clone()], Some(at));
    rt.frame(0.016);
    assert!(rt.state.draft(&Host::Today).is_none_or(|draft| draft.attachments.is_empty()), "nobody can send it");
    std::fs::remove_file(&path).expect("the file goes");
}

#[test]
fn a_file_the_teammates_ai_cannot_take_stays_on_today_with_the_words() {
    let s = asked_with_a_file(false);
    assert!(prompts(&s).is_empty());
    assert!(s.toasts.visible().iter().any(|t| t.title == "Sari's AI can't take files from this device"));
    assert_eq!(s.crew_ui.intro.ask.text, "Check this");
    assert_eq!(s.draft(&Host::Today).expect("the files").attachments.len(), 1);
    assert!(s.crew_ui.intro.ask_failed);
}

/// Claude refuses the whole message over a drawing sent as a picture, so it gets the text of it,
/// as from the box of the chat.
#[test]
fn a_drawing_added_on_today_reaches_claude_as_text() {
    let mut s = today();
    s.crew.last_member = Some("sari".into());
    s.crew_ui.intro.ask = TextEdit::new("Check this");
    let drawing = "<svg/>";
    s.attach_files(&Host::Today, vec![ReadFile { mime: Some("image/svg+xml".into()), ..read_file("logo.svg", drawing) }]);
    s.send_today_ask();
    s.session.chat.acp.agents.insert("agent-1".into(), json!({ "capabilities": { "promptCapabilities": { "image": true, "embeddedContext": true } } }));
    chat_loaded(&mut s);
    s.session.composer.namespaces.insert("crew-sari".into(), format!("config:{}", model::settings::account_chip::CLAUDE_CONFIG_ID));
    s.crew_intro_tick();
    assert_eq!(prompts(&s)[0]["content"][1]["resource"]["text"], drawing);
}

/// A file says enough by itself, and nothing at all is not sent.
#[test]
fn a_file_alone_can_be_sent_from_today() {
    let mut s = today();
    s.send_today_ask();
    assert!(opens(&s).is_empty());
    s.attach_files(&Host::Today, vec![read_file("orders.csv", "Gayo,12")]);
    s.send_today_ask();
    assert_eq!(opens(&s), [json!({"memberId": "leo"})]);
    chat_opened(&mut s, "leo", "crew-leo");
    s.crew_intro_tick();
    let sent = prompts(&s);
    assert_eq!(sent[0]["content"].as_array().map(Vec::len), Some(1));
}

#[test]
fn an_idea_on_a_phone_waits_in_the_members_message_box() {
    let mut rt = runtime_with(today(), PHONE);
    tap(&mut rt, "crew-today-try-1");
    let mut s = rt.state;
    assert_eq!(opens(&s), [json!({"memberId": "sari"})]);
    chat_loaded(&mut s);
    s.crew_intro_tick();
    assert!(prompts(&s).is_empty(), "the user sends it");
    let draft = s.draft(&crate::composer::Host::Chat("crew-sari".into())).expect("a draft");
    assert_eq!(draft.edit.text, "A post for this week");
}

#[test]
fn an_ask_the_host_took_is_not_offered_again() {
    let mut s = today();
    s.crew.last_member = Some("sari".into());
    s.crew_ui.intro.ask = TextEdit::new("Write a caption");
    s.send_today_ask();
    chat_loaded(&mut s);
    s.crew_intro_tick();
    echo(&mut s);
    refuse(&mut s);
    assert!(s.crew_ui.intro.ask.text.is_empty(), "she already has the words");
    assert!(!s.crew_ui.intro.ask_failed);
    assert_eq!(s.session.chat.acp.messages["crew-sari"][0].blocks[0]["text"], "Write a caption");
    assert!(matches!(s.session.chat.acp.sessions["crew-sari"].last_error, Some(Some(_))));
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
fn a_hello_to_another_says_that_the_waiting_words_were_not_sent() {
    let mut s = today();
    s.crew_ui.intro.ask = TextEdit::new("Sort my email");
    s.send_today_ask();
    assert_eq!(opens(&s), [json!({"memberId": "leo"})]);
    s.say_hello("sari");
    assert!(s.crew_ui.intro.ask_failed);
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
    tap(&mut rt, "crew-today-try-1");
    assert_eq!(rt.state.crew_ui.intro.ask.text, "A post for this week", "one idea gives way to another");
}

#[test]
fn a_long_idea_is_cut_short_on_a_narrow_phone_and_the_name_stays() {
    const WIDTH: f32 = 320.0;
    let longest = "What is on my calendar this week?";
    for (name, whole) in [("Sekar Ayu", true), ("Maharani Kusumawardhani", false)] {
        let mut s = State::default();
        crew::today_ideas_scene(&mut s);
        let member = s.crew.members.iter_mut().find(|m| m.name == "Sekar Ayu").expect("the scene's member");
        member.name = name.into();
        let rt = runtime_with(s, (WIDTH, 1400.0));
        let all = rt.elements();
        let label = format!("Try: {longest}, goes to {name}");
        let chip = all.iter().find(|e| e.label.as_deref() == Some(label.as_str())).expect("the longest idea").rect;
        let in_chip = |words: &str| {
            let inside = |y: f32| y >= chip[1] && y < chip[1] + chip[3];
            all.iter().find(|e| e.text.as_deref() == Some(words) && inside(e.rect[1])).expect("words in the chip")
        };
        let (idea, who) = (in_chip(longest), in_chip(name));
        let right = |rect: [f32; 4]| rect[0] + rect[2];
        assert!(chip[0] >= 16.0 && right(chip) <= WIDTH - 16.0, "{name}: the chip keeps the page's margins: {chip:?}");
        assert!(idea.text_cut, "{name}: the idea is cut short");
        assert!(idea.rect[2] > 100.0, "{name}: enough of the idea is left to read: {:?}", idea.rect);
        assert!(right(idea.rect) <= who.rect[0], "{name}: the two do not overlap");
        assert!(right(who.rect) <= right(chip) - 11.0, "{name}: the name ends inside the chip: {:?}", who.rect);
        assert_eq!(who.text_cut, !whole, "{name}: only a very long name is cut");
    }
}

#[test]
fn an_idea_goes_to_the_member_whose_job_it_came_from() {
    let mut s = State::default();
    crew::today_first_day_scene(&mut s);
    let mut rt = runtime_with(s, DESKTOP);
    let shows = |rt: &rune::Runtime<State>, words: &str| rt.elements().iter().any(|e| e.text.as_deref() == Some(words));
    assert!(shows(&rt, "Goes to Master Crew"), "typed words go to the chief of staff");
    let chip = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("crew-today-try-1")).expect("the idea");
    assert_eq!(chip.label.as_deref(), Some("Try: A post for this week, goes to Raka"));
    tap(&mut rt, "crew-today-try-1");
    assert!(shows(&rt, "Goes to Raka"));
    tap(&mut rt, "crew-today-ask-send");
    assert_eq!(opens(&rt.state), [json!({"memberId": "raka"})]);
}

#[test]
fn an_idea_goes_to_nobody_else_when_its_member_leaves() {
    let mut s = State::default();
    crew::today_first_day_scene(&mut s);
    let mut rt = runtime_with(s, DESKTOP);
    let shows = |rt: &rune::Runtime<State>, words: &str| rt.elements().iter().any(|e| e.text.as_deref() == Some(words));
    tap(&mut rt, "crew-today-try-1");
    assert!(shows(&rt, "Goes to Raka"));
    rt.update_if(|s, _| {
        s.crew.members.retain(|m| m.id != "raka");
        true
    });
    rt.frame(0.1);
    assert!(shows(&rt, "Whoever you asked left the crew."));
    let _ = rt.try_click("crew-today-ask-send");
    rt.state.send_today_ask();
    assert!(opens(&rt.state).is_empty(), "Master Crew does not get what was meant for Raka");
    assert_eq!(rt.state.crew_ui.intro.ask.text, "A post for this week");

    tap(&mut rt, "crew-today-ask");
    for key in [rune::Key::Backspace, rune::Key::Delete] {
        for _ in 0.."A post for this week".len() {
            rt.key(rune::KeyEvent { key: key.clone(), mods: rune::Mods::default() });
            rt.frame(0.2);
        }
    }
    assert_eq!(rt.state.crew_ui.intro.ask.text, "");
    assert!(shows(&rt, "Goes to Master Crew"), "an empty field starts over");
}

#[test]
fn an_idea_never_replaces_typed_words() {
    let mut s = State::default();
    crew::today_first_day_scene(&mut s);
    s.crew_ui.intro.ask = TextEdit::new("Call the baker");
    let mut rt = runtime_with(s, DESKTOP);
    let _ = rt.try_click("crew-today-try-0");
    assert_eq!(rt.state.crew_ui.intro.ask.text, "Call the baker");
}

#[test]
fn an_app_nobody_checked_shows_no_status() {
    let mut s = State::default();
    crew::hire_apps_scene(&mut s);
    s.session.chat.acp.mcp_probe_status.remove("drive");
    let rt = runtime_with(s, (1440.0, 1200.0));
    assert!(present(&rt, "crew-hire-app-drive-switch"));
    assert!(!rt.elements().iter().any(|e| e.text.as_deref() == Some("Not checked")));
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
fn an_app_of_a_hire_is_on_as_it_is_in_settings() {
    for size in [DESKTOP, PHONE] {
        let mut s = State::default();
        crew::hire_apps_scene(&mut s);
        let rt = runtime_with(s, size);
        let words = |want: &str| rt.elements().iter().filter(|e| e.path.contains("crew-hire-app-drive") && e.text.as_deref() == Some(want)).count();
        assert_eq!((words("On"), words("Connected")), (1, 0), "{size:?}");
    }
}

#[test]
fn every_scene_draws_on_a_desktop_and_a_phone() {
    let scenes: [(fn(&mut State), &str); 5] = [
        (crew::hire_apps_scene, "crew-hire-app-drive"),
        (crew::hire_no_apps_scene, "crew-hire-browse-apps"),
        (crew::hire_no_agent_scene, "crew-hire-install-agent"),
        (crew::first_chat_scene, "crew-hired-marker-turn:hired"),
        (crew::today_first_day_scene, "crew-today-hello-master-crew"),
    ];
    for size in [DESKTOP, PHONE] {
        for (scene, key) in scenes {
            let mut s = State::default();
            scene(&mut s);
            assert!(present(&runtime_with(s, size), key), "{key} at {size:?}");
        }
    }
}

#[test]
fn words_given_back_after_their_member_left_go_to_nobody_else() {
    let mut s = today();
    s.crew.last_member = Some("sari".into());
    s.crew_ui.intro.ask = TextEdit::new("Write a caption");
    s.send_today_ask();
    chat_loaded(&mut s);
    s.crew_intro_tick();
    assert_eq!(prompts(&s).len(), 1);
    s.crew.members.retain(|m| m.id != "sari");
    refuse(&mut s);
    assert_eq!(s.crew_ui.intro.ask.text, "Write a caption");

    s.open_crew_page(CrewPage::Today);
    let mut rt = runtime_with(s, DESKTOP);
    let left = "Whoever you asked left the crew.";
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(left)));
    let asked = opens(&rt.state).len();
    rt.state.send_today_ask();
    assert_eq!(opens(&rt.state).len(), asked, "Leo does not get what was meant for Sari");
}
