//! A follow-up reply of OpenCode in a whole chat.

use client::ws::Output;
use rune::Runtime;
use serde_json::json;

use crate::State;
use crate::chat_docks_tests::ask;
use crate::tests::present;

const MARK: &str = "troupe-trace:info:followup-1";

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..4 {
        let now = rt.state.now + 0.5;
        rt.frame(now);
    }
}

fn say(rt: &mut Runtime<State>, id: &str, text: &str, seq: u64) {
    ask(rt, json!({ "_onMessageChunk": [{ "agentId": "agent-1", "sessionId": "chat-1", "role": "agent", "messageId": id, "content": { "type": "text", "text": text } }, seq] }));
}

fn call(rt: &mut Runtime<State>, id: &str, kind: &str, title: &str, status: &str, seq: u64) {
    ask(rt, json!({ "_onToolCall": [{ "agentId": "agent-1", "sessionId": "chat-1", "toolCall": { "toolCallId": id, "kind": kind, "title": title, "status": status } }, seq] }));
}

fn working(rt: &mut Runtime<State>, on: bool) {
    ask(rt, json!({ "_onAgentWorking": { "agentId": "agent-1", "sessionId": "chat-1", "working": on } }));
    settle(rt);
}

/// A chat whose turn ended and whose follow-up work runs.
fn following() -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    let mut rt = Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update_if(|s, _| {
        s.session.host = Some(crate::host::Host::quiet());
        s.install_new_chat("chat-1", "agent-1");
        s.session.chat.acp.agents.insert("agent-1".into(), json!({ "id": "agent-1", "capabilities": { "_meta": { "troupe/opencode": { "version": "2.7.0" } } } }));
        s.session.chat.loaded.insert("chat-1".into());
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
        true
    });
    ask(&mut rt, json!({ "_onUserPrompt": [{ "agentId": "agent-1", "sessionId": "chat-1", "turnId": "t1", "content": [{ "type": "text", "text": "Run the tests in the background" }] }, 2] }));
    call(&mut rt, "c1", "execute", "cargo test", "completed", 3);
    say(&mut rt, "m1", "The tests run in the background. I will report when they end.", 4);
    ask(&mut rt, json!({ "_onPromptComplete": [{ "agentId": "agent-1", "sessionId": "chat-1", "turnId": "t1", "stopReason": "end_turn" }, 5] }));
    rt.update_if(|s, _| {
        if let Some(session) = s.session.chat.acp.sessions.get_mut("chat-1") {
            session.active_turn = false;
            session.open_turn_id = None;
        }
        true
    });
    call(&mut rt, MARK, "other", "Follow-up", "completed", 6);
    working(&mut rt, true);
    call(&mut rt, "c2", "read", "Read results.txt", "completed", 7);
    say(&mut rt, "m2", "All 42 tests passed.", 8);
    settle(&mut rt);
    rt
}

fn shows(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains(words)))
}

#[test]
fn a_follow_up_shows_as_work_and_keeps_the_first_reply() {
    let mut rt = following();
    assert!(present(&rt, &format!("followup:{MARK}-divider")));
    assert!(shows(&rt, "Working"));
    assert!(shows(&rt, "The tests run in the background"));
    working(&mut rt, false);
    assert!(!shows(&rt, "Working"));
    assert!(shows(&rt, "The tests run in the background"));
    assert!(shows(&rt, "All 42 tests passed."));
    assert!(rt.state.session.chat.acp.messages["chat-1"].iter().all(|m| !m.streaming));
}

/// Not a check: renders the chat to `opencode-followup-*.png` in the temp dir.
/// `cargo test -p troupe-app opencode_followup_png -- --ignored --nocapture`
#[test]
#[ignore]
fn opencode_followup_png() {
    let save = |rt: &mut Runtime<State>, name: &str| {
        settle(rt);
        let px = rt.capture_subtree_pixels("troupe-root").unwrap_or_else(|e| panic!("{e:?}"));
        let (w, h) = px.size();
        let path = std::env::temp_dir().join(format!("opencode-followup-{name}.png"));
        image::save_buffer(&path, &px.rgba(), w, h, image::ColorType::Rgba8).unwrap();
        println!("{}", path.display());
    };
    let mut rt = following();
    save(&mut rt, "working");
    working(&mut rt, false);
    save(&mut rt, "done");
}
