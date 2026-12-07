//! The Computer Use consent corner host (`ComuConsentCardHost`) and the consent cards' arming
//! (`useConsentArmed`).

use model::acp::Event;
use rune::Runtime;
use serde_json::json;
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::chat_strips_tests::{chat, sent, set};
use crate::tests::{arm_consents, present, tap};

/// One arming poll at the current time, as the app's poll runs after a frame; the view draws
/// again only when the poll says so.
fn arm_poll(rt: &mut Runtime<State>) {
    rt.update_if(|s, _| s.consent_arm_tick(s.now).0);
    rt.frame(0.016);
}

fn comu_ticket(rt: &mut Runtime<State>, session: &str, request: &str) {
    let event = json!({ "_onPermissionRequest": [{
        "agentId": "agent-1", "sessionId": session, "requestId": request,
        "options": [{ "optionId": "allow_session" }, { "optionId": "deny" }],
        "_meta": { "termul": { "origin_kind": "comu", "comu": { "appName": "Notes", "appId": "com.apple.Notes", "toolName": "comu_click" } } },
    }, 9] });
    set(rt, |s| {
        s.acp_step(serde_json::from_value::<Event>(event).expect("an event"));
    });
}

#[test]
fn a_comu_ticket_whose_chat_is_not_on_screen_shows_in_the_corner_host() {
    let mut rt = chat();
    set(&mut rt, |s| {
        s.install_chat("chat-2", json!({ "agentId": "agent-1", "turnActive": false, "projectId": "p-a", "cwd": "/w/alpha" }));
    });
    comu_ticket(&mut rt, "chat-2", "host:comu-7");
    assert!(present(&rt, "comu-consent-card-host"), "no chat draws chat-2: the corner hosts its card");
    assert!(present(&rt, "comu-consent-corner-host:comu-7"));
    assert!(!present(&rt, "comu-consent-host:comu-7"), "no in-chat copy");
    arm_consents(&mut rt);
    tap(&mut rt, "comu-consent-corner-allow_session");
    assert_eq!(
        sent(&rt.state, WsRequestType::RespondPermission),
        [json!({ "agentId": "agent-1", "requestId": "host:comu-7", "optionId": "allow_session" })]
    );
    assert!(!present(&rt, "comu-consent-card-host"), "answered: the host leaves");
}

#[test]
fn the_chat_on_screen_hosts_its_comu_card_until_an_overlay_covers_it() {
    let mut rt = chat();
    comu_ticket(&mut rt, "chat-1", "host:comu-8");
    assert!(present(&rt, "comu-consent-host:comu-8"), "the open chat hosts the card");
    assert!(!present(&rt, "comu-consent-card-host"), "no corner copy while the chat shows it");
    set(&mut rt, |s| {
        s.overlays.open(crate::rail::NEW_PROJECT);
    });
    assert!(present(&rt, "comu-consent-corner-host:comu-8"), "an overlay covers the chat: the corner shows the card above it");
    set(&mut rt, |s| {
        s.close(crate::rail::NEW_PROJECT);
    });
    assert!(!present(&rt, "comu-consent-card-host"), "the overlay closed: the chat hosts it again");
}

#[test]
fn a_comu_answer_pressed_before_the_card_armed_sends_nothing() {
    let mut rt = chat();
    comu_ticket(&mut rt, "chat-1", "host:comu-9");
    rt.update_if(|s, _| {
        s.consent_arm_tick(s.now);
        true
    });
    rt.frame(0.016);
    tap(&mut rt, "comu-consent-allow_session");
    assert!(sent(&rt.state, WsRequestType::RespondPermission).is_empty(), "too early: nothing sent");
    rt.update_if(|s, _| {
        s.comu_consent_answer("host:comu-9".into(), "allow_session".into());
        true
    });
    assert!(sent(&rt.state, WsRequestType::RespondPermission).is_empty(), "the answer path checks the arming too");
    assert!(present(&rt, "comu-consent-host:comu-9"));
    arm_consents(&mut rt);
    tap(&mut rt, "comu-consent-allow_session");
    assert_eq!(
        sent(&rt.state, WsRequestType::RespondPermission),
        [json!({ "agentId": "agent-1", "requestId": "host:comu-9", "optionId": "allow_session" })]
    );
}

#[test]
fn the_corner_copy_waits_again_when_its_chat_leaves_the_screen() {
    let mut rt = chat();
    comu_ticket(&mut rt, "chat-1", "host:comu-10");
    arm_consents(&mut rt);
    assert!(rt.state.consent_armed("host:comu-10"), "the chat's card armed");
    set(&mut rt, |s| {
        s.install_chat("chat-2", json!({ "agentId": "agent-1", "turnActive": false, "projectId": "p-a", "cwd": "/w/alpha" }));
        s.workspace.step(model::workspace::Event::AddAgentChatTab("chat-2".into(), None));
    });
    arm_poll(&mut rt);
    assert!(!present(&rt, "comu-consent-host:comu-10"), "chat-1 is behind chat-2's tab");
    assert!(present(&rt, "comu-consent-corner-host:comu-10"), "the corner hosts chat-1's card");
    tap(&mut rt, "comu-consent-corner-allow_session");
    assert!(sent(&rt.state, WsRequestType::RespondPermission).is_empty(), "the corner card just appeared: nothing sent");
    rt.update_if(|s, _| {
        s.comu_consent_corner_answer("host:comu-10".into(), "allow_session".into());
        true
    });
    assert!(sent(&rt.state, WsRequestType::RespondPermission).is_empty(), "the corner answer path checks its own arming");
    arm_consents(&mut rt);
    tap(&mut rt, "comu-consent-corner-allow_session");
    assert_eq!(
        sent(&rt.state, WsRequestType::RespondPermission),
        [json!({ "agentId": "agent-1", "requestId": "host:comu-10", "optionId": "allow_session" })]
    );
}

#[test]
fn an_overlay_hands_the_card_to_the_corner_which_waits_again() {
    let mut rt = chat();
    comu_ticket(&mut rt, "chat-1", "host:comu-13");
    arm_consents(&mut rt);
    set(&mut rt, |s| {
        s.overlays.open(crate::rail::NEW_PROJECT);
    });
    // The poll the overlay's first frame wakes: the chats draw again without their card.
    arm_poll(&mut rt);
    assert!(present(&rt, "comu-consent-corner-host:comu-13"), "the corner shows the card above the overlay");
    assert!(!present(&rt, "comu-consent-host:comu-13"), "the chat hides its card while an overlay covers it");
    assert!(!rt.state.consent_armed(&crate::consent_host::corner_key("host:comu-13")), "the corner's copy is new: it waits");
    arm_consents(&mut rt);
    assert!(rt.state.consent_armed(&crate::consent_host::corner_key("host:comu-13")), "then it arms");
}

#[test]
fn the_chat_card_waits_again_after_an_overlay_covered_it() {
    let mut rt = chat();
    comu_ticket(&mut rt, "chat-1", "host:comu-11");
    arm_consents(&mut rt);
    set(&mut rt, |s| {
        s.overlays.open(crate::rail::NEW_PROJECT);
    });
    arm_poll(&mut rt);
    set(&mut rt, |s| {
        s.close(crate::rail::NEW_PROJECT);
    });
    arm_poll(&mut rt);
    assert!(present(&rt, "comu-consent-host:comu-11"), "the chat hosts the card again");
    tap(&mut rt, "comu-consent-allow_session");
    assert!(sent(&rt.state, WsRequestType::RespondPermission).is_empty(), "the card came back: nothing sent before it armed");
    arm_consents(&mut rt);
    tap(&mut rt, "comu-consent-allow_session");
    assert_eq!(sent(&rt.state, WsRequestType::RespondPermission).len(), 1, "armed again: the answer goes");
}

#[test]
fn an_answer_just_before_the_arming_delay_sends_nothing_and_one_after_it_answers() {
    let mut rt = chat();
    comu_ticket(&mut rt, "chat-1", "host:comu-12");
    arm_poll(&mut rt);
    rt.update_if(|s, _| {
        s.now += model::consent_arm::ARM_DELAY - 0.01;
        s.consent_arm_tick(s.now);
        true
    });
    rt.frame(0.016);
    tap(&mut rt, "comu-consent-deny");
    assert!(sent(&rt.state, WsRequestType::RespondPermission).is_empty(), "10 ms early: nothing sent");
    rt.update_if(|s, _| {
        s.now += 0.02;
        s.consent_arm_tick(s.now);
        true
    });
    rt.frame(0.016);
    tap(&mut rt, "comu-consent-deny");
    assert_eq!(
        sent(&rt.state, WsRequestType::RespondPermission),
        [json!({ "agentId": "agent-1", "requestId": "host:comu-12", "optionId": "deny" })]
    );
}
