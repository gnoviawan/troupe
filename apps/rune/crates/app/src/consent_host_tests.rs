//! The Computer Use consent corner host (`ComuConsentCardHost`) and the consent cards' arming
//! (`useConsentArmed`).

use model::acp::Event;
use rune::Runtime;
use serde_json::json;
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::consent_host::Surface;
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
        s.comu_consent_answer(Surface::Chat, "host:comu-9".into(), "allow_session".into());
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
    assert!(rt.state.consent_armed(Surface::Chat, "host:comu-10"), "the chat's card armed");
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
        s.comu_consent_answer(Surface::Corner, "host:comu-10".into(), "allow_session".into());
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
    assert!(!rt.state.consent_armed(Surface::Corner, "host:comu-13"), "the corner's copy is new: it waits");
    arm_consents(&mut rt);
    assert!(rt.state.consent_armed(Surface::Corner, "host:comu-13"), "then it arms");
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

#[test]
fn the_armed_corner_card_answers_above_a_modal_which_stays_open() {
    let mut rt = chat();
    comu_ticket(&mut rt, "chat-1", "host:comu-14");
    set(&mut rt, |s| {
        s.overlays.open(crate::rail::NEW_PROJECT);
    });
    arm_poll(&mut rt);
    let dialog = format!("{}-dialog", crate::rail::NEW_PROJECT);
    assert!(present(&rt, &dialog), "the New Project modal is open");
    assert!(present(&rt, "comu-consent-card-host-modal"), "above a modal the corner stack is the top modal");
    assert!(present(&rt, "comu-consent-corner-host:comu-14"));
    arm_consents(&mut rt);
    tap(&mut rt, "comu-consent-corner-allow_session");
    assert_eq!(
        sent(&rt.state, WsRequestType::RespondPermission),
        [json!({ "agentId": "agent-1", "requestId": "host:comu-14", "optionId": "allow_session" })],
        "the press reaches the corner card above the modal"
    );
    assert!(rt.state.overlays.is_open(crate::rail::NEW_PROJECT), "answering leaves the modal open");
    assert!(present(&rt, &dialog));
    assert!(!present(&rt, "comu-consent-card-host"), "answered: the corner leaves");
}

#[test]
fn the_corner_stack_is_no_modal_without_one_under_it() {
    let mut rt = chat();
    set(&mut rt, |s| {
        s.install_chat("chat-2", json!({ "agentId": "agent-1", "turnActive": false, "projectId": "p-a", "cwd": "/w/alpha" }));
    });
    comu_ticket(&mut rt, "chat-2", "host:comu-15");
    assert!(present(&rt, "comu-consent-card-host"));
    assert!(!present(&rt, "comu-consent-card-host-modal"), "no modal open: the workspace stays pressable");
}

#[test]
fn a_ticket_armed_on_the_strip_waits_again_in_the_chat_card() {
    let mut rt = chat();
    // The browser strip showed the ticket long enough to arm: its key is in the last draw set.
    rt.update_if(|s, _| {
        s.strips.consent_shown.borrow_mut().insert(Surface::Strip.key("host:ticket-1"));
        s.consent_arm_tick(s.now);
        s.now += model::consent_arm::ARM_DELAY;
        s.consent_arm_tick(s.now);
        s.acp_step(
            serde_json::from_value::<Event>(json!({ "_onPermissionRequest": [{
                "agentId": "agent-1", "sessionId": "chat-1", "requestId": "host:ticket-1",
                "options": [{ "optionId": "allow_session" }, { "optionId": "deny" }],
                "_meta": { "termul": { "origin_kind": "browser", "browser": {
                    "origin": "https://example.com", "targetUrl": "https://example.com/login", "action": "password_submit", "profile": "ephemeral",
                } } },
            }, 9] }))
            .expect("an event"),
        );
        s.strips.consent_shown.borrow_mut().insert(Surface::Strip.key("host:ticket-1"));
        true
    });
    assert!(rt.state.consent_armed(Surface::Strip, "host:ticket-1"), "the strip's card armed");
    rt.frame(0.1);
    assert!(!present(&rt, "browser-consent-host:ticket-1"), "the strip drew the ticket last frame: the chat leaves it to the strip");
    // The strip is gone (no browser pane draws it): the poll sees the change and the chat card
    // takes the ticket over.
    arm_poll(&mut rt);
    assert!(present(&rt, "browser-consent-host:ticket-1"), "the chat card shows the ticket");
    tap(&mut rt, "browser-consent-allow_session");
    assert!(sent(&rt.state, WsRequestType::RespondPermission).is_empty(), "the chat card just appeared: nothing sent");
    assert!(!rt.state.consent_armed(Surface::Strip, "host:ticket-1"), "no strip on screen: its arming is dropped");
    arm_consents(&mut rt);
    tap(&mut rt, "browser-consent-allow_session");
    assert_eq!(sent(&rt.state, WsRequestType::RespondPermission).len(), 1, "armed in the chat: the answer goes");
}

/// Every modal surface goes through `ui::overlay::modal` (or `Close`, which calls it), so the
/// corner host knows when it must become the top modal.
#[test]
fn every_modal_surface_is_noted_for_the_corner_host() {
    fn walk(dir: &std::path::Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).expect("a source dir").flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") && !path.to_string_lossy().ends_with("_tests.rs") {
                let src = std::fs::read_to_string(&path).expect("a source file");
                if src.lines().any(|l| l.contains(".modal(true") || l.contains(".modal(false") || l.contains(".modal_tx(")) {
                    out.push(path.display().to_string());
                }
            }
        }
    }
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut raw = Vec::new();
    for c in ["app/src", "ui/src"] {
        walk(&crates.join(c), &mut raw);
    }
    assert!(raw.is_empty(), "raw El::modal calls skip the corner host's note: {raw:?}");
}
