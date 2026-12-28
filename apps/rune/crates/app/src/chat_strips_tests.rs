use client::http::HttpError;
use client::ws::{Command, Output};
use model::acp::Event;
use model::acp::types::{ChatMessage, Role};
use rune::Runtime;
use serde_json::{Map, Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::chat_strips::{SnoozeRead, StripFetch};
use crate::composer::Host;
use crate::tests::{arm_consents, present, tap};

pub(crate) fn chat() -> Runtime<State> {
    chat_at((1280.0, 800.0))
}

/// [`chat`] in a window of `size`.
pub(crate) fn chat_at(size: (f32, f32)) -> Runtime<State> {
    let mut rt = unread_chat_at(size);
    set(&mut rt, |s| s.session.strips.snoozes_read = SnoozeRead::Settled);
    rt
}

/// A chat whose saved snoozes were not read yet, as after a reload.
fn unread_chat() -> Runtime<State> {
    unread_chat_at((1280.0, 800.0))
}

fn unread_chat_at(size: (f32, f32)) -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    let mut rt = Runtime::new(s, crate::view, size, rune::Env::new(true, 1.0));
    rt.frame(0.0);
    set(&mut rt, |s| {
        s.install_chat("chat-1", json!({ "agentId": "agent-1", "turnActive": false, "projectId": "p-a", "cwd": "/w/alpha" }));
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
    });
    rt
}

pub(crate) fn set(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    let mut f = Some(f);
    rt.update_if(|s, _| {
        if let Some(f) = f.take() {
            f(s);
        }
        true
    });
    let now = rt.state.now;
    rt.frame(now + 0.1);
    rt.frame(now + 0.15);
}

pub(crate) fn sent(s: &State, kind: WsRequestType) -> Vec<Value> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: k, payload, .. } if *k == kind => Some(payload.clone()),
            _ => None,
        })
        .collect()
}

fn raw(rt: &mut Runtime<State>, kind: &str, payload: Value) {
    let kind = kind.to_owned();
    set(rt, move |s| s.apply(Output::RawEvent { sid: None, seq: 0, kind, payload }));
}

fn refuse(code: &str) -> WsError {
    WsError { code: code.into(), message: "no".into(), details: None }
}

#[test]
fn the_browser_strip_stops_the_agent_once_and_says_when_it_stopped() {
    let mut rt = chat();
    assert!(!present(&rt, "browser-agent-indicator-chat-1"), "no strip while no agent tab");
    set(&mut rt, |s| {
        model::browser::step_control(&mut s.browser.control, model::browser::ControlEvent::TrackAgentTab("tab-1".into(), "chat-1".into()));
    });
    assert!(present(&rt, "browser-agent-indicator-chat-1"));
    tap(&mut rt, "browser-agent-indicator-stop-chat-1");
    assert_eq!(sent(&rt.state, WsRequestType::BrowserStop), [json!({ "sessionId": "chat-1" })]);
    rt.update_if(|s, _| {
        s.stop_browser_agent("chat-1".into());
        true
    });
    assert_eq!(sent(&rt.state, WsRequestType::BrowserStop).len(), 1, "no second Stop while one is in flight");
    let call = rt.state.session.sync.last_call();
    set(&mut rt, |s| s.apply(Output::Reply { call, result: Err(refuse("failed")) }));
    assert_eq!(rt.state.toasts.visible().len(), 1, "a failed Stop says so");
    raw(&mut rt, "browser_stop_changed", json!({ "sessionId": "chat-1", "stopped": true }));
    assert!(!present(&rt, "browser-agent-indicator-stop-chat-1"), "a stopped agent has no Stop");
    assert!(present(&rt, "browser-agent-indicator-chat-1"), "the strip says it stopped");
}

#[test]
fn the_comu_strip_follows_the_host_events_and_posts_stop() {
    let mut rt = chat();
    raw(&mut rt, "comu_session_active", json!({ "sessionId": "chat-1", "active": true, "seq": 2 }));
    assert!(present(&rt, "comu-agent-indicator-chat-1"));
    tap(&mut rt, "comu-agent-indicator-stop-chat-1");
    assert_eq!(rt.state.session.strips.sent, [("/host/comu/stop".to_owned(), Some(json!({ "sessionId": "chat-1" })))]);
    set(&mut rt, |s| s.strip_fetched(StripFetch::ComuStop("chat-1".into()), Err(HttpError::Network("down".into()))));
    assert_eq!(rt.state.toasts.visible().len(), 1, "a failed Stop says so");
    raw(&mut rt, "comu_stop_changed", json!({ "sessionId": "chat-1", "stopped": true, "seq": 3 }));
    assert!(!present(&rt, "comu-agent-indicator-stop-chat-1"));
    raw(&mut rt, "comu_session_active", json!({ "sessionId": "chat-1", "active": false, "seq": 1 }));
    assert!(present(&rt, "comu-agent-indicator-chat-1"), "an older event changes nothing");
    raw(&mut rt, "comu_session_active", json!({ "sessionId": "chat-1", "active": false, "seq": 4 }));
    assert!(!present(&rt, "comu-agent-indicator-chat-1"));
}

#[test]
fn a_comu_consent_card_answers_with_the_option_pressed_and_comes_back_when_refused() {
    let mut rt = chat();
    set(&mut rt, |s| {
        let event = json!({ "_onPermissionRequest": [{
            "agentId": "agent-1", "sessionId": "chat-1", "requestId": "host:comu-1",
            "options": [{ "optionId": "allow_session" }, { "optionId": "allow_project" }, { "optionId": "deny" }],
            "_meta": { "termul": { "origin_kind": "comu", "comu": { "appName": "Notes", "appId": "com.apple.Notes", "toolName": "comu_click" } } },
        }, 9] });
        s.acp_step(serde_json::from_value::<Event>(event).expect("an event"));
    });
    assert!(present(&rt, "comu-consent-host:comu-1"), "the card shows over the composer");
    assert!(rt.state.session.chat.acp.pending_permissions.is_empty(), "not an agent approval");
    arm_consents(&mut rt);
    tap(&mut rt, "comu-consent-allow_project");
    assert_eq!(
        sent(&rt.state, WsRequestType::RespondPermission),
        [json!({ "agentId": "agent-1", "requestId": "host:comu-1", "optionId": "allow_project" })]
    );
    assert!(!present(&rt, "comu-consent-host:comu-1"), "the answered card leaves");
    let call = rt.state.session.sync.last_call();
    set(&mut rt, |s| s.apply(Output::Reply { call, result: Err(refuse("TICKET_TOO_EARLY")) }));
    assert!(present(&rt, "comu-consent-host:comu-1"), "a too-early answer brings the card back");
    assert_eq!(rt.state.toasts.visible().len(), 1);
}

fn sent_prompt(s: &mut State, id: &str, text: &str) {
    let mut rest = Map::new();
    rest.insert("sentHere".into(), json!(true));
    let message = ChatMessage {
        id: id.into(),
        role: Role::User,
        blocks: vec![json!({ "type": "text", "text": text })],
        streaming: false,
        timestamp: 0.0,
        seq: None,
        host_seq: None,
        message_id: None,
        read_only_guard: None,
        rest,
    };
    s.session.chat.acp.messages.entry("chat-1".into()).or_default().push(message);
}

fn hit() -> Value {
    json!({ "fingerprint": "fp1", "representative": "summarize PRs", "occurrences": 3, "days": 3, "last_at": 1, "cadence": { "schedule": {}, "label": "weekdays at 09:00" } })
}

fn offered(rt: &mut Runtime<State>) {
    set(rt, |s| {
        sent_prompt(s, "u1", "summarize PRs");
        s.suggestions_tick(0.0);
    });
    let (path, body) = rt.state.session.strips.sent.last().cloned().expect("a match was asked");
    assert_eq!(path, "/api/automation-suggestions/match");
    let body = body.expect("a body");
    assert_eq!((body["project_id"].as_str(), body["text"].as_str()), (Some("p-a"), Some("summarize PRs")));
    assert!(body["timezone"].as_str().is_some_and(|tz| !tz.is_empty()));
    set(rt, |s| s.strip_fetched(StripFetch::Match { session: "chat-1".into(), project: "p-a".into(), message: "u1".into() }, Ok(hit())));
}

#[test]
fn a_repeated_prompt_offers_one_card_and_not_now_hides_it() {
    let mut rt = chat();
    offered(&mut rt);
    assert!(present(&rt, "automation-suggestion-card-chat-1"));
    set(&mut rt, |s| {
        s.suggestions_tick(0.0);
    });
    assert_eq!(rt.state.session.strips.sent.len(), 1, "the same prompt is not asked twice");
    tap(&mut rt, "automation-suggestion-later-chat-1");
    assert!(!present(&rt, "automation-suggestion-card-chat-1"));
    let now = crate::ids::now_ms();
    assert!(rt.state.session.strips.snoozes.is_snoozed("p-a", "fp1", now + 23.0 * 3_600_000.0), "hidden for the day");
    assert!(!rt.state.session.strips.snoozes.is_snoozed("p-a", "fp1", now + 25.0 * 3_600_000.0), "back after 24 h, not 1,000 days");
}

#[test]
fn the_setting_off_asks_nothing() {
    let mut rt = chat();
    set(&mut rt, |s| {
        s.settings.settings.insert("suggestAutomations".into(), json!(false));
        sent_prompt(s, "u1", "summarize PRs");
        s.suggestions_tick(0.0);
    });
    assert!(rt.state.session.strips.sent.is_empty());
}

#[test]
fn dont_suggest_waits_for_the_host_and_says_when_it_refused() {
    let mut rt = chat();
    offered(&mut rt);
    tap(&mut rt, "automation-suggestion-dismiss-chat-1");
    assert_eq!(rt.state.session.strips.sent.last().map(|(p, _)| p.as_str()), Some("/api/automation-suggestions/dismiss"));
    assert!(present(&rt, "automation-suggestion-card-chat-1"), "the card waits for the host");
    let refused = HttpError::Refused { status: 500, code: "IO".into(), message: "disk full".into() };
    set(&mut rt, |s| s.strip_fetched(StripFetch::Dismiss { session: "chat-1".into() }, Err(refused)));
    assert!(present(&rt, "automation-suggestion-card-chat-1"));
    assert_eq!(rt.state.toasts.visible().len(), 1);
    set(&mut rt, |s| s.strip_fetched(StripFetch::Dismiss { session: "chat-1".into() }, Ok(Value::Null)));
    assert!(!present(&rt, "automation-suggestion-card-chat-1"));
}

#[test]
fn create_automation_seeds_the_launcher_and_records_the_accept() {
    let mut rt = chat();
    offered(&mut rt);
    tap(&mut rt, "automation-suggestion-create-chat-1");
    let draft = rt.state.draft(&Host::Launcher("p-a".into())).map(|d| ui::composer::field::doc_of(&d.edit).display_text()).unwrap_or_default();
    assert!(draft.starts_with("Turn this repeated request into a scheduled background automation"), "{draft}");
    assert_eq!(rt.state.session.strips.sent.last().map(|(p, b)| (p.as_str(), b.clone())), Some(("/api/automation-suggestions/accept", Some(json!({ "project_id": "p-a", "fingerprint": "fp1" })))));
    assert!(!present(&rt, "automation-suggestion-card-chat-1"));
}

#[test]
fn a_launch_that_did_not_start_keeps_the_card_and_records_nothing() {
    let mut rt = chat();
    offered(&mut rt);
    set(&mut rt, |s| {
        s.session.composer.picked_read = true;
        s.session.composer.agents.clear();
    });
    let sent = rt.state.session.strips.sent.len();
    tap(&mut rt, "automation-suggestion-create-chat-1");
    assert!(present(&rt, "automation-suggestion-card-chat-1"), "the card stays to try again");
    assert_eq!(rt.state.session.strips.sent.len(), sent, "no accept for a chat that never started");
    let host = Host::Launcher("p-a".into());
    let left = rt.state.draft(&host).map(|d| d.edit.text.clone()).unwrap_or_default();
    assert!(left.trim().is_empty(), "the failed launch takes its prompt back out of the launcher: {left}");
    tap(&mut rt, "automation-suggestion-create-chat-1");
    assert!(present(&rt, "automation-suggestion-card-chat-1"), "the next click retries the start");
    assert_eq!(rt.state.session.strips.sent.len(), sent, "the next click does not accept the card");
}

#[test]
fn a_leftover_build_prompt_retries_the_start_instead_of_accepting() {
    let mut rt = chat();
    offered(&mut rt);
    let prompt = {
        let (_, suggestion) = rt.state.session.strips.offers.card("chat-1").expect("the card");
        model::automation_suggestion::prompt(suggestion)
    };
    let sent = rt.state.session.strips.sent.len();
    let host = Host::Launcher("p-a".into());
    set(&mut rt, |s| {
        s.session.composer.picked_read = true;
        s.session.composer.agents.clear();
        s.draft_mut(&host).edit = ui::composer::field::edit_of(&ui::composer::parse_display(&prompt));
    });
    tap(&mut rt, "automation-suggestion-create-chat-1");
    assert!(present(&rt, "automation-suggestion-card-chat-1"), "the prompt a failed launch left is not a user draft");
    assert_eq!(rt.state.session.strips.sent.len(), sent, "the click retries the start and does not accept");
}

#[test]
fn a_launch_that_ends_still_holding_the_build_prompt_takes_it_back() {
    let mut rt = chat();
    offered(&mut rt);
    let prompt = {
        let (_, suggestion) = rt.state.session.strips.offers.card("chat-1").expect("the card");
        model::automation_suggestion::prompt(suggestion)
    };
    let sent = rt.state.session.strips.sent.len();
    let host = Host::Launcher("p-a".into());
    set(&mut rt, |s| {
        s.session.strips.offers.set_busy("chat-1", true);
        s.session.strips.launching = Some(("chat-1".into(), "p-a".into(), "fp1".into()));
        s.draft_mut(&host).edit = ui::composer::field::edit_of(&ui::composer::parse_display(&prompt));
        s.suggestions_tick(0.0);
    });
    assert!(present(&rt, "automation-suggestion-card-chat-1"), "the card stays");
    assert_eq!(rt.state.session.strips.sent.len(), sent, "a launch that did not start records no accept");
    let left = rt.state.draft(&host).map(|d| d.edit.text.clone()).unwrap_or_default();
    assert!(left.trim().is_empty(), "the ended launch takes the build prompt back: {left}");
}

#[test]
fn a_resubscribe_restores_the_computer_use_strip() {
    let mut rt = chat();
    set(&mut rt, |s| {
        s.apply(Output::Subscribed(troupe_protocol::ws::SessionSubscribeReply {
            session_id: "chat-1".into(),
            replayed: 0,
            log_epoch: "e".into(),
            head_seq: 0,
            pending_permissions: None,
            pending_questions: None,
            pending_elicitations: None,
            pending_mcp_installs: None,
            pending_consents: None,
            comu_state: Some(json!({ "active": true, "stopped": false, "seq": 3 })),
        }));
    });
    assert!(present(&rt, "comu-agent-indicator-chat-1"), "an activation lost while away shows");
}

#[test]
fn a_ticket_the_host_closed_stays_gone_when_its_answer_fails_late() {
    let mut rt = chat();
    set(&mut rt, |s| {
        let event = json!({ "_onPermissionRequest": [{
            "agentId": "agent-1", "sessionId": "chat-1", "requestId": "host:comu-2", "options": [],
            "_meta": { "termul": { "origin_kind": "comu", "comu": { "appName": "Notes", "appId": "n" } } },
        }, 9] });
        s.acp_step(serde_json::from_value::<Event>(event).expect("an event"));
    });
    arm_consents(&mut rt);
    tap(&mut rt, "comu-consent-allow_session");
    let call = rt.state.session.sync.last_call();
    set(&mut rt, |s| {
        s.acp_step(serde_json::from_value::<Event>(json!({ "_onBrowserTicketClosed": { "requestId": "host:comu-2" } })).expect("closed"));
        s.apply(Output::Reply { call, result: Err(refuse("rate_limited")) });
    });
    assert!(!present(&rt, "comu-consent-host:comu-2"), "the closed card does not come back");
}

fn close_chat_tab(s: &mut State) {
    let leaf = model::workspace::leaves(s.session.workspace.root())[0].clone();
    if let Some(tab) = leaf.tabs.iter().find(|t| matches!(t, model::workspace::Tab::AgentChat { session_id, .. } if session_id == "chat-1")) {
        s.session.workspace.step(model::workspace::Event::CloseTab(leaf.id.clone(), tab.id().to_owned()));
    }
}

fn failed_match(rt: &mut Runtime<State>) {
    set(rt, |s| {
        sent_prompt(s, "u1", "summarize PRs");
        s.suggestions_tick(0.0);
    });
    set(rt, |s| s.strip_fetched(StripFetch::Match { session: "chat-1".into(), project: "p-a".into(), message: "u1".into() }, Err(HttpError::Network("down".into()))));
    set(rt, |s| {
        s.suggestions_tick(0.0);
    });
    assert_eq!(rt.state.session.strips.sent.len(), 1, "no retry loop while the chat stays open");
}

#[test]
fn a_failed_match_is_asked_again_when_the_chat_reopens() {
    let mut rt = chat();
    failed_match(&mut rt);
    set(&mut rt, |s| {
        close_chat_tab(s);
        s.suggestions_tick(0.0);
    });
    set(&mut rt, |s| {
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
        s.suggestions_tick(0.0);
    });
    assert_eq!(rt.state.session.strips.sent.len(), 2, "the remounted chat asks again");
}

#[test]
fn a_failed_match_is_asked_again_after_the_setting_toggles_with_no_chat_open() {
    let mut rt = chat();
    failed_match(&mut rt);
    set(&mut rt, |s| {
        close_chat_tab(s);
        s.settings.settings.insert("suggestAutomations".into(), json!(false));
        s.suggestions_tick(0.0);
    });
    set(&mut rt, |s| {
        s.settings.settings.insert("suggestAutomations".into(), json!(true));
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
        s.suggestions_tick(0.0);
    });
    assert_eq!(rt.state.session.strips.sent.len(), 2);
}

#[test]
fn the_accept_waits_for_the_build_chat_to_start() {
    let mut rt = chat();
    offered(&mut rt);
    let sent = rt.state.session.strips.sent.len();
    let host = Host::Launcher("p-a".into());
    // A launch in flight that then fails: its prompt is still in the launcher.
    set(&mut rt, |s| {
        s.session.strips.offers.set_busy("chat-1", true);
        s.session.strips.launching = Some(("chat-1".into(), "p-a".into(), "fp1".into()));
        s.draft_mut(&host).edit = ui::composer::field::edit_of(&ui::composer::parse_display("Turn this"));
        s.suggestions_tick(0.0);
    });
    assert!(present(&rt, "automation-suggestion-card-chat-1"), "a failed launch keeps the card");
    assert!(!rt.state.session.strips.offers.is_busy("chat-1"));
    assert_eq!(rt.state.session.strips.sent.len(), sent, "and records no accept");
    assert_eq!(rt.state.draft(&host).map(|d| d.edit.text.as_str()), Some("Turn this"), "a draft that is not the build prompt stays");
    // A launch that started: the prompt left the launcher.
    set(&mut rt, |s| {
        s.session.strips.launching = Some(("chat-1".into(), "p-a".into(), "fp1".into()));
        s.draft_mut(&host).edit.clear();
        s.suggestions_tick(0.0);
    });
    assert_eq!(rt.state.session.strips.sent.last().map(|(p, _)| p.as_str()), Some("/api/automation-suggestions/accept"));
    assert!(!present(&rt, "automation-suggestion-card-chat-1"));
}

const SNOOZES: &str = "termul.automation-suggestion-snoozes";

/// A reload: a fresh chat whose snooze read is answered with `stored`, then the same prompt.
fn reloaded_with(stored: Value) -> Runtime<State> {
    let mut rt = unread_chat();
    set(&mut rt, |s| {
        sent_prompt(s, "u1", "summarize PRs");
        s.suggestions_tick(0.0);
    });
    assert!(rt.state.session.strips.sent.is_empty(), "no match is asked before the snoozes are read");
    let read = sent(&rt.state, WsRequestType::StoreRead).pop().expect("the snoozes are read");
    assert!(read["key"].as_str().is_some_and(|k| k.starts_with("device/") && k.ends_with(SNOOZES)));
    let call = rt.state.session.sync.last_call();
    set(&mut rt, |s| s.apply(Output::Reply { call, result: Ok(Some(json!({ "revision": 3, "value": stored }))) }));
    set(&mut rt, |s| {
        s.suggestions_tick(0.0);
    });
    let (path, _) = rt.state.session.strips.sent.last().cloned().expect("a match is asked once read");
    assert_eq!(path, "/api/automation-suggestions/match");
    set(&mut rt, |s| s.strip_fetched(StripFetch::Match { session: "chat-1".into(), project: "p-a".into(), message: "u1".into() }, Ok(hit())));
    rt
}

#[test]
fn not_now_is_saved_and_a_reload_keeps_the_card_hidden_until_the_day_ends() {
    let mut rt = chat();
    offered(&mut rt);
    tap(&mut rt, "automation-suggestion-later-chat-1");
    let write = sent(&rt.state, WsRequestType::StoreWrite)
        .into_iter()
        .find(|w| w["key"].as_str().is_some_and(|k| k.starts_with("device/") && k.ends_with(SNOOZES)))
        .expect("the snooze is saved on this device");
    let end = model::persistence::unwrap_stored(write["value"].clone())["p-a:fp1"].as_f64().expect("React's shape");
    assert!(end > crate::ids::now_ms() + 23.0 * 3_600_000.0);

    let rt = reloaded_with(write["value"].clone());
    assert!(!present(&rt, "automation-suggestion-card-chat-1"), "still snoozed after the reload");

    let expired = json!({ "p-a:fp1": crate::ids::now_ms() - 1.0 });
    let rt = reloaded_with(expired);
    assert!(present(&rt, "automation-suggestion-card-chat-1"), "the card is back once the day is over");
}
