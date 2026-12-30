//! The Computer Use consent corner host (`ComuConsentCardHost`) and the consent cards' arming
//! (`useConsentArmed`).

use client::ws::Output;
use model::acp::Event;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::{SessionSnapshotEvent, SessionSubscribeReply, WsRequestType};

use crate::State;
use crate::consent_host::Surface;
use crate::chat_strips_tests::{chat, chat_at, sent, set};
use crate::rail::NEW_PROJECT;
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
        s.overlays.open(NEW_PROJECT);
    });
    assert!(present(&rt, "comu-consent-corner-host:comu-8"), "an overlay covers the chat: the corner shows the card above it");
    set(&mut rt, |s| {
        s.close(NEW_PROJECT);
    });
    assert!(!present(&rt, "comu-consent-card-host"), "the overlay closed: the chat hosts it again");
}

fn browser_ticket(rt: &mut Runtime<State>, session: &str, request: &str) {
    let event = json!({ "_onPermissionRequest": [{
        "agentId": "agent-1", "sessionId": session, "requestId": request,
        "options": [{ "optionId": "allow_session" }, { "optionId": "deny" }],
        "_meta": { "termul": { "origin_kind": "browser", "browser": {
            "origin": "https://example.com", "targetUrl": "https://example.com/login", "action": "navigate", "profile": "ephemeral",
        } } },
    }, 9] });
    set(rt, |s| {
        s.acp_step(serde_json::from_value::<Event>(event).expect("an event"));
    });
}

#[test]
fn a_browser_request_of_a_chat_that_is_not_on_screen_is_answered_in_the_corner() {
    let mut rt = chat();
    set(&mut rt, |s| {
        s.install_chat("chat-2", json!({ "agentId": "agent-1", "turnActive": false, "projectId": "p-a", "cwd": "/w/alpha" }));
    });
    browser_ticket(&mut rt, "chat-2", "host:web-1");
    assert!(present(&rt, "browser-consent-corner-host:web-1"));
    tap(&mut rt, "browser-consent-corner-allow_session");
    assert!(sent(&rt.state, WsRequestType::RespondPermission).is_empty(), "it only just appeared");
    arm_consents(&mut rt);
    tap(&mut rt, "browser-consent-corner-allow_session");
    assert_eq!(
        sent(&rt.state, WsRequestType::RespondPermission),
        [json!({ "agentId": "agent-1", "requestId": "host:web-1", "optionId": "allow_session" })]
    );
    assert!(!present(&rt, "comu-consent-card-host"), "answered: the corner is empty");
}

#[test]
fn a_dialog_moves_a_chats_browser_request_to_the_corner_and_back() {
    let mut rt = chat();
    browser_ticket(&mut rt, "chat-1", "host:web-2");
    let places = |rt: &Runtime<State>| (present(rt, "browser-consent-host:web-2"), present(rt, "browser-consent-corner-host:web-2"));
    assert_eq!(places(&rt), (true, false), "the chat on screen asks");
    new_project_open(&mut rt);
    arm_poll(&mut rt);
    assert_eq!(places(&rt), (false, true), "above the dialog, and not twice");
    arm_consents(&mut rt);
    comu_ticket(&mut rt, "chat-1", "host:comu-3");
    assert!(present(&rt, "comu-consent-corner-host:comu-3") && places(&rt).1, "both kinds share the stack");
    set(&mut rt, |s| {
        s.close(NEW_PROJECT);
    });
    arm_poll(&mut rt);
    assert_eq!(places(&rt), (true, false));
}

/// The chats are drawn before the corner knows of the dialog, so the window has to draw again.
#[test]
fn a_dialog_that_closes_wakes_the_window_so_the_chat_takes_its_browser_request_back() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let woken = std::sync::Arc::new(AtomicUsize::new(0));
    let mut rt = chat();
    browser_ticket(&mut rt, "chat-1", "host:web-6");
    new_project_open(&mut rt);
    arm_poll(&mut rt);
    let count = woken.clone();
    rt.state.waker = Some(std::sync::Arc::new(move || {
        count.fetch_add(1, Ordering::Relaxed);
    }));
    set(&mut rt, |s| {
        s.close(NEW_PROJECT);
    });
    assert!(woken.load(Ordering::Relaxed) > 0);
}

/// The strip of the browser pane asks for one ticket only.
#[test]
fn while_the_strip_asks_the_corner_has_the_other_requests_only() {
    let mut rt = chat();
    set(&mut rt, |s| {
        for id in ["chat-2", "chat-3"] {
            s.install_chat(id, json!({ "agentId": "agent-1", "turnActive": false, "projectId": "p-a", "cwd": "/w/alpha" }));
        }
    });
    browser_ticket(&mut rt, "chat-2", "host:web-4");
    browser_ticket(&mut rt, "chat-3", "host:web-5");
    let corner = |s: &State, overlay: bool| -> Vec<String> {
        s.session.strips.consent_shown.borrow_mut().insert(Surface::Strip.key("host:web-4"));
        s.unhosted_browser_consents(overlay).iter().map(|t| t["requestId"].as_str().expect("an id").to_owned()).collect()
    };
    assert_eq!(corner(&rt.state, false), ["host:web-5"]);
    assert_eq!(corner(&rt.state, true), ["host:web-4", "host:web-5"], "a dialog covers the strip too");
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
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-2".into(), None));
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
        s.overlays.open(NEW_PROJECT);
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
        s.overlays.open(NEW_PROJECT);
    });
    arm_poll(&mut rt);
    set(&mut rt, |s| {
        s.close(NEW_PROJECT);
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

/// The path of the element with keyboard focus.
fn focused(rt: &Runtime<State>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.focused && !e.exiting).map(|e| e.path)
}

fn typed(rt: &mut Runtime<State>, text: &str) {
    for ch in text.chars() {
        rt.key(KeyEvent { key: Key::Text(ch.to_string()), mods: Mods::default() });
    }
    rt.frame(rt.state.now + 0.2);
}

/// The New Project dialog open, with its folder field focused.
fn new_project_open(rt: &mut Runtime<State>) -> String {
    set(rt, |s| {
        s.overlays.open(NEW_PROJECT);
    });
    rt.frame(rt.state.now + 0.5);
    let field = focused(rt).expect("the dialog focuses its field");
    assert!(field.contains(&format!("{NEW_PROJECT}-dialog")), "the focus is in the dialog: {field}");
    field
}

#[test]
fn the_armed_corner_card_answers_above_a_modal_which_keeps_its_focused_field() {
    let mut rt = chat();
    let field = new_project_open(&mut rt);
    comu_ticket(&mut rt, "chat-1", "host:comu-14");
    arm_poll(&mut rt);
    let dialog = format!("{NEW_PROJECT}-dialog");
    assert!(present(&rt, "comu-consent-corner-host:comu-14"), "the modal covers the chat: the corner shows the card");
    arm_consents(&mut rt);
    tap(&mut rt, "comu-consent-corner-allow_session");
    assert_eq!(
        sent(&rt.state, WsRequestType::RespondPermission),
        [json!({ "agentId": "agent-1", "requestId": "host:comu-14", "optionId": "allow_session" })],
        "the press reaches the corner card above the modal"
    );
    assert!(rt.state.overlays.is_open(NEW_PROJECT), "answering leaves the modal open");
    assert!(present(&rt, &dialog));
    assert!(!present(&rt, "comu-consent-card-host"), "answered: the corner leaves");
    assert_eq!(focused(&rt), Some(field), "the last card gone, the dialog's field has focus");
    typed(&mut rt, "/w/after");
    assert_eq!(rt.state.rail.project_path.text, "/w/after", "typing reaches the field");
}

#[test]
fn the_dialog_under_a_pending_corner_card_keeps_focus_typing_and_escape() {
    let mut rt = chat();
    let field = new_project_open(&mut rt);
    comu_ticket(&mut rt, "chat-1", "host:comu-16");
    arm_poll(&mut rt);
    arm_consents(&mut rt);
    assert!(present(&rt, "comu-consent-corner-host:comu-16"));
    assert_eq!(focused(&rt), Some(field), "the corner card leaves focus in the dialog");
    typed(&mut rt, "/w/during");
    assert_eq!(rt.state.rail.project_path.text, "/w/during", "the field takes typing while the card waits");
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    rt.frame(rt.state.now + 0.5);
    assert!(!rt.state.overlays.is_open(NEW_PROJECT), "Escape closes the dialog, not the card");
    arm_poll(&mut rt);
    assert!(present(&rt, "comu-consent-host:comu-16"), "the dialog gone, the chat hosts the card again");
    assert!(sent(&rt.state, WsRequestType::RespondPermission).is_empty(), "the card is still unanswered");
}

/// The rect (x, y, width, height) of the element keyed `key`.
fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no {key}")).rect
}

#[test]
fn the_corner_stack_sits_at_the_window_corner_with_or_without_a_modal() {
    let mut rt = chat();
    set(&mut rt, |s| {
        s.install_chat("chat-2", json!({ "agentId": "agent-1", "turnActive": false, "projectId": "p-a", "cwd": "/w/alpha" }));
    });
    comu_ticket(&mut rt, "chat-2", "host:comu-15");
    let corner = |r: [f32; 4]| ((r[0] + r[2]).round(), (r[1] + r[3]).round());
    let bare = rect(&rt, "comu-consent-card-host");
    assert_eq!(corner(bare), (1264.0, 784.0), "16 points in from the bottom-right corner");
    assert_eq!(bare[2].round(), 384.0, "React's max-w-sm");
    set(&mut rt, |s| {
        s.overlays.open(NEW_PROJECT);
    });
    let above = rect(&rt, "comu-consent-card-host");
    assert_eq!(above, bare, "above the dialog the stack stays where it was, unclipped by the dialog");
}

#[test]
fn the_phone_drawer_hands_the_card_to_the_corner_which_answers_above_it() {
    let mut rt = chat_at((390.0, 844.0));
    comu_ticket(&mut rt, "chat-1", "host:comu-17");
    assert!(present(&rt, "comu-consent-host:comu-17"), "the phone's chat hosts the card");
    set(&mut rt, |s| s.open_drawer());
    arm_poll(&mut rt);
    assert!(present(&rt, crate::DRAWER), "the drawer is open");
    assert!(present(&rt, "comu-consent-corner-host:comu-17"), "the drawer covers the chat: the corner shows the card");
    assert!(!present(&rt, "comu-consent-host:comu-17"), "the chat hides its card behind the drawer");
    arm_consents(&mut rt);
    tap(&mut rt, "comu-consent-corner-allow_session");
    assert_eq!(
        sent(&rt.state, WsRequestType::RespondPermission),
        [json!({ "agentId": "agent-1", "requestId": "host:comu-17", "optionId": "allow_session" })],
        "the press reaches the corner card above the drawer"
    );
    assert!(rt.state.overlays.is_open(crate::DRAWER), "answering leaves the drawer open");
}

#[test]
fn a_ticket_armed_on_the_strip_waits_again_in_the_chat_card() {
    let mut rt = chat();
    // The browser strip showed the ticket long enough to arm: its key is in the last draw set.
    rt.update_if(|s, _| {
        s.session.strips.consent_shown.borrow_mut().insert(Surface::Strip.key("host:ticket-1"));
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
        s.session.strips.consent_shown.borrow_mut().insert(Surface::Strip.key("host:ticket-1"));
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

/// The calls in `src` that reach `El::modal` or `El::modal_tx` directly, in any spelling and
/// across line breaks: comment lines dropped, then all whitespace, so `.modal\n    (` counts.
/// Each is the call's text from the method name on, whitespace removed.
fn raw_modal_calls(src: &str) -> Vec<String> {
    let compact: String = src.lines().filter(|l| !l.trim_start().starts_with("//")).flat_map(str::chars).filter(|c| !c.is_whitespace()).collect();
    let patterns = [".modal(", ".modal::<", ".modal_tx(", ".modal_tx::<", "El::modal"];
    let mut calls = Vec::new();
    let mut from = 0;
    while let Some((at, pattern)) = patterns.iter().filter_map(|p| compact[from..].find(p).map(|i| (from + i, *p))).min_by_key(|(i, _)| *i) {
        let end = compact[at..].find(')').map_or(compact.len(), |i| at + i + 1);
        calls.push(compact[at..end].to_owned());
        from = at + pattern.len();
    }
    calls
}

/// The helper's own call, as [`raw_modal_calls`] reads it.
const MODAL_HELPER_CALL: &str = ".modal(click_outside,dismiss)";

#[test]
fn the_raw_modal_guard_catches_every_spelling_of_a_direct_call() {
    for (call, read) in [
        ("panel.modal(click_outside, dismiss)", ".modal(click_outside,dismiss)"),
        ("panel.modal(true, |s: &mut State| s.close(KEY))", ".modal(true,|s:&mutState|s.close(KEY)"),
        ("panel.modal::<State>(false, f)", ".modal::<State>(false,f)"),
        ("panel.modal_tx(true, tx)", ".modal_tx(true,tx)"),
        ("El::modal(panel, true, f)", "El::modal(panel,true,f)"),
        // #2500 (5): a line break before `(` or around the dot no longer slips past.
        ("panel\n    .modal\n    (true, f)", ".modal(true,f)"),
        ("panel.\n    modal(true, f)", ".modal(true,f)"),
        ("panel.modal (true, f)", ".modal(true,f)"),
    ] {
        assert_eq!(raw_modal_calls(call), [read], "{call:?}");
    }
    for fine in ["close.surface(panel)", "panel.modal_surface(true, f)", "ui::overlay::modal(panel, true, f)", "// [`El::modal`]"] {
        assert!(raw_modal_calls(fine).is_empty(), "{fine}");
    }
}

/// Every modal surface goes through `ui::overlay::modal` (or `Close`, which calls it), so it
/// carries the corner host's point and is noted as covering the workspace.
#[test]
fn every_modal_surface_is_noted_for_the_corner_host() {
    fn walk(dir: &std::path::Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).expect("a source dir").flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") && !path.to_string_lossy().ends_with("_tests.rs") {
                let src = std::fs::read_to_string(&path).expect("a source file");
                let helper = path.ends_with("ui/src/overlay/mod.rs");
                for call in raw_modal_calls(&src) {
                    if !(helper && call == MODAL_HELPER_CALL) {
                        out.push(format!("{}: {call}", path.display()));
                    }
                }
            }
        }
    }
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut raw = Vec::new();
    for c in ["app/src", "ui/src"] {
        walk(&crates.join(c), &mut raw);
    }
    assert!(raw.is_empty(), "raw El::modal calls skip the corner host: {raw:?}");
    let helper = std::fs::read_to_string(crates.join("ui/src/overlay/mod.rs")).expect("the overlay module");
    assert_eq!(raw_modal_calls(&helper), [MODAL_HELPER_CALL], "the helper makes the one direct call");
}

fn comu_permission(session: &str, request: &str) -> Value {
    json!({
        "agentId": "agent-1", "sessionId": session, "requestId": request,
        "options": [{ "optionId": "allow_session" }, { "optionId": "deny" }],
        "_meta": { "termul": { "origin_kind": "comu", "comu": { "appName": "Notes", "appId": "com.apple.Notes", "toolName": "comu_click" } } },
    })
}

fn browser_permission(session: &str, request: &str) -> Value {
    json!({
        "agentId": "agent-1", "sessionId": session, "requestId": request,
        "options": [{ "optionId": "allow_session" }, { "optionId": "deny" }],
        "_meta": { "termul": { "origin_kind": "browser", "browser": {
            "origin": "https://example.com", "targetUrl": "https://example.com/login", "action": "password_submit",
        } } },
    })
}

fn approval(session: &str, request: &str) -> Value {
    json!({
        "agentId": "agent-1", "sessionId": session, "requestId": request,
        "toolCall": { "toolCallId": "tc-1", "title": "Run tests" },
        "options": [{ "optionId": "allow", "name": "Allow", "kind": "allow_once" }],
    })
}

/// The host's two lists of `requests`: the agent's approvals, and the host's own consents. Without
/// a consent the second is absent, as an older host has it.
fn lists(requests: Option<Vec<Value>>) -> (Option<Vec<Value>>, Option<Vec<Value>>) {
    let Some(requests) = requests else { return (None, None) };
    let own = |request: &Value| request["requestId"].as_str().is_some_and(|id| id.starts_with("host:"));
    let (consents, approvals): (Vec<Value>, Vec<Value>) = requests.into_iter().partition(own);
    (Some(approvals), Some(consents).filter(|consents| !consents.is_empty()))
}

fn subscribed(session: &str, requests: Option<Vec<Value>>) -> SessionSubscribeReply {
    let (permissions, consents) = lists(requests);
    SessionSubscribeReply {
        session_id: session.into(),
        replayed: 0,
        log_epoch: "e".into(),
        head_seq: 0,
        pending_permissions: permissions,
        pending_questions: None,
        pending_elicitations: None,
        pending_mcp_installs: None,
        pending_consents: consents,
        comu_state: None,
    }
}

fn snapshot(session: &str, requests: Option<Vec<Value>>) -> SessionSnapshotEvent {
    let (permissions, consents) = lists(requests);
    SessionSnapshotEvent {
        session_id: session.into(),
        watermark: 40,
        head_seq: 40,
        log_epoch: "e".into(),
        events: Vec::new(),
        pending_permissions: permissions,
        pending_questions: None,
        pending_elicitations: None,
        pending_mcp_installs: None,
        pending_consents: consents,
        comu_state: None,
    }
}

#[test]
fn a_resubscribe_restores_a_computer_use_consent_the_history_watermark_hides() {
    let mut rt = chat();
    set(&mut rt, |s| {
        s.session.chat.acp.book.history_watermarks.insert("chat-1".into(), 40.0);
        let event = json!({ "_onPermissionRequest": [comu_permission("chat-1", "host:comu-replay"), 12] });
        s.acp_step(serde_json::from_value::<Event>(event).expect("an event"));
    });
    assert!(rt.state.session.chat.acp.pending_comu_consents.is_empty(), "seq 12 is history: the card is not installed");
    set(&mut rt, |s| {
        s.apply(Output::Subscribed(subscribed("chat-1", Some(vec![comu_permission("chat-1", "host:comu-replay")]))));
    });
    assert!(present(&rt, "comu-consent-host:comu-replay"), "the list restores the card in the open chat");
    assert!(!present(&rt, "comu-consent-card-host"), "the chat hosts it: no corner copy");
}

#[test]
fn a_snapshot_restores_a_computer_use_consent_into_the_corner_when_its_chat_is_hidden() {
    let mut rt = chat();
    set(&mut rt, |s| {
        s.install_chat("chat-2", json!({ "agentId": "agent-1", "turnActive": false, "projectId": "p-a", "cwd": "/w/alpha" }));
        s.apply(Output::Snapshot(snapshot("chat-2", Some(vec![comu_permission("chat-2", "host:comu-7")]))));
    });
    assert!(present(&rt, "comu-consent-card-host"), "chat-2 is not on screen: the corner hosts the restored card");
    assert!(present(&rt, "comu-consent-corner-host:comu-7"));
    assert!(!present(&rt, "comu-consent-host:comu-7"), "no in-chat copy");
}

/// An older host lists agent approvals only.
#[test]
fn a_resubscribe_keeps_open_consents_and_drops_an_approval_the_host_no_longer_holds() {
    let mut rt = chat();
    set(&mut rt, |s| {
        s.install_chat("chat-2", json!({ "agentId": "agent-1", "turnActive": false, "projectId": "p-a", "cwd": "/w/alpha" }));
        for request in [
            comu_permission("chat-1", "host:comu-1"),
            browser_permission("chat-1", "host:ticket-1"),
            approval("chat-1", "perm-1"),
            approval("chat-2", "perm-2"),
        ] {
            s.acp_step(serde_json::from_value::<Event>(json!({ "_onPermissionRequest": [request, null] })).expect("an event"));
        }
        s.apply(Output::Subscribed(subscribed("chat-1", Some(vec![]))));
    });
    assert!(present(&rt, "comu-consent-host:comu-1"), "the host still waits for the Computer Use answer");
    let acp = &rt.state.session.chat.acp;
    assert!(acp.pending_browser_consents.contains_key("host:ticket-1"), "and for the browser one");
    assert_eq!(acp.pending_permissions.keys().collect::<Vec<_>>(), ["perm-2"], "the answered approval went, the other chat's stays");
}

#[test]
fn a_missing_permission_list_leaves_the_consent_card() {
    let mut rt = chat();
    set(&mut rt, |s| {
        s.apply(Output::Subscribed(subscribed("chat-1", Some(vec![comu_permission("chat-1", "host:comu-1")]))));
        s.apply(Output::Subscribed(subscribed("chat-1", None)));
    });
    assert!(present(&rt, "comu-consent-host:comu-1"), "no list: the card stays");
}

#[test]
fn a_consent_whose_answer_is_in_flight_is_not_restored() {
    let mut rt = chat();
    set(&mut rt, |s| {
        s.apply(Output::Subscribed(subscribed("chat-1", Some(vec![comu_permission("chat-1", "host:comu-9")]))));
    });
    arm_consents(&mut rt);
    tap(&mut rt, "comu-consent-allow_session");
    assert!(!present(&rt, "comu-consent-host:comu-9"), "the answer takes the card down");
    set(&mut rt, |s| {
        s.apply(Output::Subscribed(subscribed("chat-1", Some(vec![comu_permission("chat-1", "host:comu-9")]))));
    });
    assert!(!present(&rt, "comu-consent-host:comu-9"), "the answer is still in flight: the list does not bring the card back");
}

#[test]
fn a_resubscribe_restores_a_browser_consent_and_an_agent_approval() {
    let mut rt = chat();
    set(&mut rt, |s| {
        s.session.chat.acp.book.history_watermarks.insert("chat-1".into(), 40.0);
        s.apply(Output::Subscribed(subscribed(
            "chat-1",
            Some(vec![browser_permission("chat-1", "host:ticket-1"), approval("chat-1", "perm-1")]),
        )));
    });
    assert!(present(&rt, "browser-consent-host:ticket-1"), "the browser consent is back in the chat");
    assert!(rt.state.session.chat.acp.pending_permissions.contains_key("perm-1"), "the approval is back");
    assert!(!rt.state.session.chat.acp.pending_permissions.contains_key("host:ticket-1"), "the browser ticket is not an approval");
}

/// #2500 (1): a rail hover panel floats over the rail without covering the workspace. React
/// doesn't count it as an interface overlay, so the chat keeps hosting its consent card.
#[test]
fn a_rail_hover_panel_leaves_the_card_in_the_chat() {
    let mut rt = chat();
    set(&mut rt, |s| s.layout.record.rail_expanded = false);
    comu_ticket(&mut rt, "chat-1", "host:comu-11");
    assert!(present(&rt, "comu-consent-host:comu-11"));
    rt.update_if(|s, _| {
        s.now = 50.0;
        s.peek_hover(model::rail_peek::Target::Card("p-a".into()), true);
        let at = s.now + model::rail_peek::OPEN_DELAY;
        s.rail_peek_tick(at, None);
        true
    });
    rt.frame(0.016);
    rt.frame(0.016);
    assert!(present(&rt, "rail-project-card"), "the project card floats over the rail");
    assert!(present(&rt, "comu-consent-host:comu-11"), "the chat still hosts the card");
    assert!(!present(&rt, "comu-consent-card-host"), "no corner copy for a floating panel");
}

/// #2500 (2): `ComuConsentCardHost` mounts outside the router, so an unknown route still
/// answers a pending consent from the corner.
#[test]
fn an_unknown_route_answers_a_consent_from_the_corner() {
    let mut rt = chat();
    comu_ticket(&mut rt, "chat-1", "host:comu-12");
    set(&mut rt, |s| s.route = crate::Route::NotFound("/nope".into()));
    assert!(present(&rt, "comu-consent-corner-host:comu-12"), "the corner hosts it on the not-found page");
    arm_consents(&mut rt);
    tap(&mut rt, "comu-consent-corner-allow_session");
    assert_eq!(
        sent(&rt.state, WsRequestType::RespondPermission),
        [json!({ "agentId": "agent-1", "requestId": "host:comu-12", "optionId": "allow_session" })]
    );
}

/// #2500 (3): a press on a card that has not armed yet is swallowed by the card. It sends
/// nothing, and it does not fall through to the modal's scrim beneath, which would close it.
#[test]
fn an_early_press_on_the_corner_card_is_swallowed_not_passed_to_the_modal() {
    let mut rt = chat();
    let field = new_project_open(&mut rt);
    comu_ticket(&mut rt, "chat-1", "host:comu-17");
    arm_poll(&mut rt);
    assert!(present(&rt, "comu-consent-corner-host:comu-17"));
    tap(&mut rt, "comu-consent-corner-allow_session");
    assert!(sent(&rt.state, WsRequestType::RespondPermission).is_empty(), "too early: nothing sent");
    assert!(rt.state.overlays.is_open(NEW_PROJECT), "the press did not reach the scrim under the card");
    assert_eq!(focused(&rt), Some(field), "nor move focus out of the dialog");
    assert!(present(&rt, "comu-consent-corner-host:comu-17"), "the card waits");
}

/// #2500 (4): a modal opened from a modal (New project, then its folder picker) with a corner
/// card pending: the card paints above the top modal, takes a press there, and Escape closes
/// only the top modal.
#[test]
fn a_nested_modal_keeps_the_corner_card_above_it_and_escape_closes_only_the_top() {
    let mut rt = chat();
    new_project_open(&mut rt);
    comu_ticket(&mut rt, "chat-1", "host:comu-18");
    set(&mut rt, |s| s.open_picker(crate::new_project::PickFor::NewProject));
    rt.frame(rt.state.now + 0.5);
    arm_poll(&mut rt);
    assert!(rt.state.overlays.is_open(crate::new_project::PICKER), "the picker opened over the dialog");
    assert!(present(&rt, "comu-consent-corner-host:comu-18"), "the card paints above the top modal");
    let card = rect(&rt, "comu-consent-corner-allow_session");
    let top = rt.element_at(card[0] + card[2] / 2.0, card[1] + card[3] / 2.0);
    let path = top.as_ref().map(|p| p.path().to_owned()).unwrap_or_default();
    assert!(path.contains("comu-consent-card-host"), "the card is on top where it sits: {path}");
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    rt.frame(rt.state.now + 0.5);
    assert!(!rt.state.overlays.is_open(crate::new_project::PICKER), "Escape closed the picker");
    assert!(rt.state.overlays.is_open(NEW_PROJECT), "and only the picker");
    assert!(present(&rt, "comu-consent-corner-host:comu-18"), "the card still waits above the dialog");
    arm_consents(&mut rt);
    tap(&mut rt, "comu-consent-corner-allow_session");
    assert_eq!(
        sent(&rt.state, WsRequestType::RespondPermission),
        [json!({ "agentId": "agent-1", "requestId": "host:comu-18", "optionId": "allow_session" })]
    );
    assert!(rt.state.overlays.is_open(NEW_PROJECT), "answering leaves the dialog open");
}
