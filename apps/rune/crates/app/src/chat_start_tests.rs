//! An empty chat shows the launcher's start screen (`ChatEmptyState`): the question about its
//! project over the composer, centred in the pane on the desktop; the first prompt turns it
//! into the transcript with the composer docked at the bottom.

use client::ws::Output;
use model::acp::Event;
use rune::Runtime;
use serde_json::{Value, json};

use crate::State;
use crate::tests::present;

fn chat(meta: Value, size: (f32, f32)) -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    let mut rt = Runtime::new(s, crate::view, size, rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update_if(|s, _| {
        s.install_chat("chat-1", meta.clone());
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
        true
    });
    rt.frame(0.05);
    rt.frame(0.5);
    rt
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements().into_iter().filter(|e| !e.exiting).find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} drawn")).rect
}

#[test]
fn an_empty_chat_asks_about_its_project_over_a_centred_composer() {
    let mut rt = chat(json!({ "agentId": "agent-1", "turnActive": false, "projectId": "p-a" }), (1280.0, 800.0));
    assert!(present(&rt, "chat-start-chat-1"), "the start screen shows");
    assert!(present(&rt, "chat-glow-chat-1"), "the ASCII glow sits under the empty chat");
    assert!(texts(&rt).iter().any(|t| t == "What should we do in alpha?"), "{:?}", texts(&rt));
    assert!(!present(&rt, "composer-dock-chat-1"), "the composer sits in the start block, not the dock");
    let composer = rect(&rt, "composer-chat-chat-1-card");
    let pane = rect(&rt, "chat-stage-chat-1");
    let middle = composer[1] + composer[3] / 2.0;
    assert!(middle < pane[1] + pane[3] * 0.75, "the composer is not docked at the bottom: {composer:?} in {pane:?}");
    rt.update_if(|s, _| {
        let prompt = json!({ "_onUserPrompt": [{ "agentId": "agent-1", "sessionId": "chat-1", "turnId": "t1", "blocks": [{ "type": "text", "text": "hi" }] }, 3] });
        s.acp_step(serde_json::from_value::<Event>(prompt).expect("prompt"));
        true
    });
    rt.frame(0.6);
    rt.frame(1.2);
    assert!(!present(&rt, "chat-start-chat-1"), "the first prompt ends the start screen");
    assert!(!present(&rt, "chat-glow-chat-1"), "the glow leaves with the start screen");
    assert!(present(&rt, "composer-dock-chat-1"), "and docks the composer");
}

#[test]
fn reduced_motion_removes_the_glow_at_once() {
    let mut rt = chat(json!({ "agentId": "agent-1", "turnActive": false, "projectId": "p-a" }), (1280.0, 800.0));
    rt.set_system_reduced_motion(true);
    rt.frame(0.016);
    assert!(present(&rt, "chat-glow-chat-1"), "the glow is up before the send");
    rt.update_if(|s, tx| {
        tx.animated();
        let prompt = json!({ "_onUserPrompt": [{ "agentId": "agent-1", "sessionId": "chat-1", "turnId": "t1", "blocks": [{ "type": "text", "text": "hi" }] }, 3] });
        s.acp_step(serde_json::from_value::<Event>(prompt).expect("prompt"));
        true
    });
    rt.frame(0.016);
    let still = rt.elements().into_iter().any(|e| e.key.as_deref() == Some("chat-glow-chat-1"));
    assert!(!still, "reduced motion drops the glow on the next frame");
}

#[test]
fn a_quick_chat_asks_without_a_project() {
    let rt = chat(json!({ "agentId": "agent-1", "turnActive": false, "kind": "quick" }), (1280.0, 800.0));
    assert!(texts(&rt).iter().any(|t| t == "What should we do?"), "{:?}", texts(&rt));
}

/// `chat-start-morph.tsx`: the first send flies the composer from the middle to the dock, the
/// greeting exits in place, and the transcript enters in the same stage under the composer.
#[test]
fn the_first_send_flies_the_composer_down_and_the_greeting_out() {
    let mut rt = chat(json!({ "agentId": "agent-1", "turnActive": false, "projectId": "p-a" }), (1280.0, 800.0));
    let (middle, _) = rt.presented("composer-chat-chat-1-tray").expect("the composer draws");
    // The prompt lands in a commit with motion: the user's own send, or the host's live echo
    // (`HostMotion` asks for it).
    rt.update_if(|s, tx| {
        tx.animated();
        let prompt = json!({ "_onUserPrompt": [{ "agentId": "agent-1", "sessionId": "chat-1", "turnId": "t1", "blocks": [{ "type": "text", "text": "hi" }] }, 3] });
        s.acp_step(serde_json::from_value::<Event>(prompt).expect("prompt"));
        true
    });
    rt.frame(1.0 / 120.0);
    let (first, _) = rt.presented("composer-chat-chat-1-tray").expect("the composer draws");
    assert!(
        rt.elements().into_iter().any(|e| e.key.as_deref() == Some("chat-start-chat-1") && e.exiting),
        "the greeting exits in place"
    );
    assert!(present(&rt, "chat-stage-chat-1") && present(&rt, "chat-timeline-chat-1"), "the transcript enters in the stage the start screen held");
    rt.frame(3.0);
    assert!(!present(&rt, "chat-start-chat-1") && !rt.elements().into_iter().any(|e| e.key.as_deref() == Some("chat-start-chat-1")), "then the greeting is gone");
    let (docked, _) = rt.presented("composer-chat-chat-1-tray").expect("the composer rests");
    assert!(docked[1] > middle[1] + 100.0, "the composer rests in the dock: {docked:?} from {middle:?}");
    assert!(
        (first[1] - middle[1]).abs() < (docked[1] - middle[1]).abs() / 2.0,
        "it flies from where the start block held it: first {first:?}, middle {middle:?}, docked {docked:?}"
    );
}

