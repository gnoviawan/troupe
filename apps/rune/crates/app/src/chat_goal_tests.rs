//! An OpenCode chat's goal above the composer, its context ring and its Compact button.

use client::ws::Output;
use model::compact::CompactPhase;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;
use ui::composer::controls::ControlAct;

use crate::State;
use crate::composer::Host;
use crate::composer_accounts_tests::{calls, settle};
use crate::tests::{present, tap_settled};

const CHAT: &str = "chat-1";
const CARD: &str = "goal-chat-1";
const RING: &str = "composer-chat-chat-1-context";

fn step(s: &mut State, event: Value) {
    s.acp_step(serde_json::from_value(event).expect("an event"));
}

fn event(rt: &mut Runtime<State>, event: Value) {
    rt.update_if(|s, _| {
        step(s, event.clone());
        true
    });
    settle(rt);
    settle(rt);
}

fn prompt(turn: &str, text: &str, seq: u64) -> Value {
    json!({ "_onUserPrompt": [{ "agentId": "agent-1", "sessionId": CHAT, "turnId": turn, "content": [{ "type": "text", "text": text }] }, seq] })
}

fn end(turn: &str, seq: u64) -> Value {
    json!({ "_onPromptComplete": [{ "agentId": "agent-1", "sessionId": CHAT, "turnId": turn, "stopReason": "end_turn" }, seq] })
}

fn info(mut body: Value) -> Value {
    body["sessionId"] = json!(CHAT);
    json!({ "_onSessionInfoUpdate": body })
}

fn goal(status: &str) -> Value {
    let reason = if status == "paused" { "Paused by the user" } else { "Two tests still fail" };
    info(json!({ "goal": { "id": "g1", "objective": "Make the composer tests pass on every platform", "status": status, "reason": reason, "rounds": 3, "maxRounds": 50 } }))
}

fn usage(used: u64, stale: bool) -> Value {
    json!({ "_onUsageUpdate": { "sessionId": CHAT, "used": used, "size": 200_000, "cost": { "amount": 0.42, "currency": "USD" }, "perTurn": true, "stale": stale } })
}

fn trace(id: &str, title: &str, detail: &str, failed: bool, seq: u64) -> Value {
    let content = if detail.is_empty() { json!([]) } else { json!([{ "type": "content", "content": { "type": "text", "text": detail } }]) };
    let call = json!({ "toolCallId": format!("troupe-trace:compaction:{id}"), "kind": "other", "title": title, "status": if failed { "failed" } else { "completed" }, "content": content });
    json!({ "_onToolCall": [{ "agentId": "agent-1", "sessionId": CHAT, "toolCall": call }, seq] })
}

fn chat_at(size: (f32, f32)) -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    let mut rt = Runtime::new(s, crate::view, size, rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update_if(|s, _| {
        s.session.host = Some(crate::host::Host::quiet());
        s.install_new_chat(CHAT, "agent-1");
        let acp = &mut s.session.chat.acp;
        acp.agents.insert("agent-1".into(), json!({ "id": "agent-1", "capabilities": { "_meta": { "troupe/opencode": { "version": "2.7.0" } } } }));
        acp.commands.insert(CHAT.into(), vec![json!({ "name": "goal", "description": "" }), json!({ "name": "compact", "description": "" })]);
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab(CHAT.into(), None));
        step(s, prompt("t1", "/goal Make the composer tests pass on every platform", 2));
        step(s, json!({ "_onMessageChunk": [{ "agentId": "agent-1", "sessionId": CHAT, "role": "agent", "messageId": "m1", "content": { "type": "text", "text": "I fixed the focus test. Two layout tests still fail." } }, 3] }));
        step(s, end("t1", 4));
        true
    });
    settle(&mut rt);
    settle(&mut rt);
    rt
}

fn shows(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).any(|t| t.contains(words))
}

fn sent(rt: &Runtime<State>) -> Vec<String> {
    calls(&rt.state, WsRequestType::SendPrompt).iter().filter_map(|(_, p)| p["content"][0]["text"].as_str().map(str::to_owned)).collect()
}

fn finish(rt: &mut Runtime<State>, seq: u64) {
    let (_, last) = calls(&rt.state, WsRequestType::SendPrompt).pop().expect("a prompt");
    event(rt, end(last["turnId"].as_str().expect("a turn"), seq));
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key} is not drawn")).0
}

#[test]
fn the_goal_card_pauses_resumes_and_clears() {
    let mut rt = chat_at((1280.0, 800.0));
    assert!(!present(&rt, CARD));
    event(&mut rt, goal("active"));
    assert!(shows(&rt, "Make the composer tests pass on every platform"));
    assert!(shows(&rt, "Active \u{b7} Round 3 of 50"));
    assert!(!present(&rt, "goal-chat-1-resume"));

    // The goal's work runs outside a turn.
    event(&mut rt, json!({ "_onAgentWorking": { "agentId": "agent-1", "sessionId": CHAT, "working": true } }));
    tap_settled(&mut rt, "goal-chat-1-pause");
    assert_eq!(sent(&rt), ["/goal pause"]);
    event(&mut rt, json!({ "_onAgentWorking": { "agentId": "agent-1", "sessionId": CHAT, "working": false } }));
    event(&mut rt, goal("paused"));
    finish(&mut rt, 10);
    assert!(shows(&rt, "Paused \u{b7} Round 3 of 50"));

    tap_settled(&mut rt, "goal-chat-1-resume");
    finish(&mut rt, 11);
    tap_settled(&mut rt, "goal-chat-1-clear");
    assert_eq!(sent(&rt), ["/goal pause", "/goal resume", "/goal clear"]);
    event(&mut rt, info(json!({ "goal": null })));
    assert!(!present(&rt, CARD));
}

#[test]
fn the_goal_card_fits_above_the_composer() {
    for size in [(1280.0, 800.0), (390.0, 844.0), (320.0, 568.0)] {
        let mut rt = chat_at(size);
        event(&mut rt, info(json!({ "goal": { "objective": "A long objective ".repeat(60), "status": "active", "reason": "Because ".repeat(40), "rounds": 12, "maxRounds": 50 } })));
        let (card, composer) = (rect(&rt, CARD), rect(&rt, "composer-chat-chat-1-card"));
        assert!(card[1] >= 0.0 && card[1] + card[3] <= composer[1], "{card:?} over {composer:?} in {size:?}");
        assert!(card[3] < 260.0, "{card:?} in {size:?}");
        for control in ["pause", "clear"] {
            let r = rect(&rt, &format!("{CARD}-{control}"));
            assert!(r[0] >= card[0] && r[0] + r[2] <= card[0] + card[2] + 0.5, "{control} {r:?} in {card:?}");
        }
    }
}

#[test]
fn a_control_in_a_stopped_chat_reopens_it_first() {
    let mut rt = chat_at((1280.0, 800.0));
    event(&mut rt, goal("active"));
    rt.update_if(|s, _| {
        s.session.chat.acp.sessions.get_mut(CHAT).expect("the chat").status = model::acp::types::SessionStatus::Closed;
        true
    });
    settle(&mut rt);
    assert!(shows(&rt, "Paused"), "nothing drives the goal of a stopped chat");
    assert!(rt.state.resumable_stop(CHAT));
    tap_settled(&mut rt, "goal-chat-1-resume");
    assert!(sent(&rt).is_empty());
    assert!(rt.state.session.chat.acp.history_opening(CHAT));
    assert!(rt.state.session.chat.acp.goal_control_pending(CHAT));
}

#[test]
fn the_ring_shows_from_the_first_report_and_marks_stale_usage() {
    let mut rt = chat_at((1280.0, 800.0));
    event(&mut rt, usage(400, false));
    assert!(present(&rt, RING), "even a small first report shows");
    event(&mut rt, usage(190_000, true));
    tap_settled(&mut rt, RING);
    settle(&mut rt);
    assert!(present(&rt, "composer-chat-chat-1-context-stale"));
    assert!(shows(&rt, "Total cost of this chat"));
    assert!(!shows(&rt, "Setup"));
    assert!(rt.state.sheet_context(&Host::Chat(CHAT.into())).expect("context").stale);
    event(&mut rt, usage(20_000, false));
    assert!(!present(&rt, "composer-chat-chat-1-context-stale"));
}

#[test]
fn a_compaction_that_fails_at_once_shows_on_the_button() {
    let mut rt = chat_at((1280.0, 800.0));
    event(&mut rt, usage(50_000, false));
    rt.update_if(|s, _| {
        s.composer_control(&Host::Chat(CHAT.into()), ControlAct::Compact);
        let turn = calls(s, WsRequestType::SendPrompt).pop().expect("sent").1["turnId"].as_str().expect("a turn").to_owned();
        step(s, info(json!({ "compaction": { "status": "started" } })));
        step(s, info(json!({ "compaction": { "status": "failed", "errorMessage": "Nothing to compact yet" } })));
        step(s, trace("c1", "Compaction failed \u{b7} Nothing to compact yet", "", true, 10));
        step(s, end(&turn, 11));
        true
    });
    settle(&mut rt);
    assert_eq!(rt.state.session.composer.compacts.get(CHAT).map(model::compact::CompactRequest::phase), Some(CompactPhase::Failed));
    assert!(shows(&rt, "Compaction failed \u{b7} Nothing to compact yet"));
}

/// Not a check: renders the goal card and the context card to `opencode-*.png` in the temp dir.
/// `cargo test -p troupe-app opencode_status_png -- --ignored --nocapture`
#[test]
#[ignore]
fn opencode_status_png() {
    fn save(rt: &mut Runtime<State>, key: &str, name: &str) {
        for _ in 0..4 {
            let now = rt.state.now + 0.5;
            rt.frame(now);
        }
        let px = rt.capture_subtree_pixels(key).unwrap_or_else(|e| panic!("{e:?}"));
        let (w, h) = px.size();
        let path = std::env::temp_dir().join(format!("opencode-{name}.png"));
        image::save_buffer(&path, &px.rgba(), w, h, image::ColorType::Rgba8).unwrap();
        println!("{}", path.display());
    }
    let mut rt = chat_at((1280.0, 800.0));
    event(&mut rt, prompt("t2", "/compact", 5));
    event(&mut rt, trace("c1", "Context compacted", "## Objective\n- Fix the composer tests", false, 6));
    event(&mut rt, end("t2", 7));
    event(&mut rt, prompt("t3", "/compact", 8));
    event(&mut rt, trace("c2", "Compaction failed \u{b7} Nothing to compact yet", "", true, 9));
    event(&mut rt, end("t3", 10));
    event(&mut rt, usage(150_000, true));
    event(&mut rt, goal("active"));
    save(&mut rt, "troupe-root", "goal");
    tap_settled(&mut rt, RING);
    save(&mut rt, "composer-chat-chat-1-context-card", "usage");

    let mut rt = chat_at((390.0, 844.0));
    event(&mut rt, goal("paused"));
    save(&mut rt, "troupe-root", "goal-phone");
}
