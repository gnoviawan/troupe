use model::acp::{self, Event};
use rune::{Cx, El, Env, Runtime};
use serde_json::{Value, json};

use super::fork::{FRESH_START, Mismatch, mismatch_notice};
use super::{Lenses, Reader, transcript_on};
use crate::markdown::Hooks;

#[derive(Default)]
struct S {
    acp: acp::State,
    reader: Reader,
    phone: bool,
    events: Vec<Event>,
    busy: bool,
    pressed: Vec<&'static str>,
}

fn view(s: &S, _cx: &mut Cx<S>) -> El {
    let lenses = Lenses {
        acp: |s: &S| &s.acp,
        reader: |s: &S| &s.reader,
        reader_mut: |s: &mut S| &mut s.reader,
        step: |s: &mut S, e| s.events.push(e),
        stop_subagent: |_: &mut S, _, _| {},
        open_file: |_: &mut S, _, _, _| {},
        agent_glyph: |_, t, agent_id, _, name, size| {
            crate::agent_icon::fallback_view_or_bot(t, crate::agent_icon::AgentIconInput { agent_id: Some(agent_id), name, ..crate::agent_icon::AgentIconInput::default() }, size)
        },
        session_glyph: |_, t, session_id, size| {
            crate::agent_icon::fallback_view(t, crate::agent_icon::AgentIconInput { agent_id: Some(session_id), ..crate::agent_icon::AgentIconInput::default() }, size)
        },
        edit_message: |_, _, _, _| {},
        can_retry: |_, _| true,
        retry: |_, _| {},
        worktree_card: |_, _, _| None,
        select: |_, _, _| {},
        note_flash: |_, _| None,
        note_marks: |_, _| Default::default(),
        message_sheet: |_, _, _| {},
        keeps_notes: |_, _| true,
        has_selection: |_, _| false,
        save_selection: |_, _| false,
        chat_scope: |_, _| None,
        exit_select: |_| {},
    };
    transcript_on(theme::tokens("termul", true), s, "c1", lenses, Hooks::default(), s.phone)
}

fn caps() -> Value {
    json!({ "capabilities": { "_meta": { "troupeSessions": { "codex": true, "fork": true, "forkAtTurn": true } } } })
}

fn settle(rt: &mut Runtime<S>) {
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
}

fn chat(phone: bool, agent: Value) -> Runtime<S> {
    let mut s = S { phone, ..S::default() };
    let messages = ["user", "agent", "user", "agent"]
        .iter()
        .enumerate()
        .map(|(n, role)| {
            serde_json::from_value(json!({
                "id": format!("turn:{n}"), "role": role, "streaming": false, "timestamp": n as f64 * 1000.0, "seq": n as f64,
                "blocks": [{ "type": "text", "text": format!("Message {n}") }],
            }))
            .unwrap()
        })
        .collect();
    s.acp.messages.insert("c1".into(), messages);
    let session = json!({ "id": "c1", "agentId": "a1", "status": "active", "title": null, "activeTurn": false, "openTurnId": null, "lastError": null });
    s.acp.sessions.insert("c1".into(), serde_json::from_value(session).unwrap());
    s.acp.agents.insert("a1".into(), agent);
    let mut rt = Runtime::new(s, view, (800.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn element(rt: &Runtime<S>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn tap(rt: &mut Runtime<S>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

#[test]
fn fork_from_here_asks_for_a_fork_at_the_turn() {
    let mut rt = chat(false, caps());
    assert!(element(&rt, "message-fork-turn:1").is_some(), "an earlier turn offers it too");
    assert_eq!(element(&rt, "message-fork-turn:3").and_then(|e| e.label).as_deref(), Some("Fork from here"));
    tap(&mut rt, "message-fork-turn:3");
    assert!(matches!(rt.state.events.as_slice(), [Event::ForkChat(s, Some(m), _)] if s == "c1" && m == "turn:3"));
}

#[test]
fn the_action_follows_what_the_agent_supports() {
    let mut rt = chat(false, json!({ "capabilities": { "loadSession": true } }));
    assert!(element(&rt, "message-fork-turn:3").is_none());
    rt.update_if(|s, _| {
        s.acp.agents.insert("a1".into(), caps());
        true
    });
    settle(&mut rt);
    assert!(element(&rt, "message-fork-turn:3").is_some(), "a cached row takes it up");
    assert!(element(&chat(true, caps()), "message-fork-turn:3").is_none(), "the phone has it in the sheet");
}

#[test]
fn a_fresh_session_is_no_handoff() {
    let mut rt = chat(false, caps());
    rt.update_if(|s, _| {
        let marker = json!({ "id": "w1", "seq": 1.5, "fromConfigId": "codex", "toConfigId": "codex", "newSessionId": "c1", "summaryText": "Continued in a new session." });
        s.acp.agent_switches.insert("c1".into(), vec![marker]);
        true
    });
    settle(&mut rt);
    let shown = rt.elements();
    assert!(shown.iter().any(|e| e.text.as_deref() == Some(FRESH_START)));
    assert!(!shown.iter().any(|e| e.label.as_deref().is_some_and(|l| l.starts_with("Handoff"))));
}

fn dock(s: &S, _: &mut Cx<S>) -> El {
    let spec = Mismatch { key: "d".into(), reason: "Made on mock", busy: s.busy, phone: s.phone };
    rune::col().w_full().child(mismatch_notice(
        theme::tokens("termul", true),
        spec,
        |s: &mut S| s.pressed.push("fork"),
        |s: &mut S| s.pressed.push("retry"),
        |s: &mut S| s.pressed.push("new"),
    ))
}

#[test]
fn the_mismatch_dock_offers_a_fork_and_waits_for_it() {
    for phone in [false, true] {
        let mut rt = Runtime::new(S { phone, ..S::default() }, dock, (700.0, 400.0), Env::new(true, 1.0));
        settle(&mut rt);
        assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Made on mock. You can continue in a fork of this chat.")));
        for key in ["d-fork", "d-retry", "d-new-chat"] {
            tap(&mut rt, key);
        }
        assert_eq!(rt.state.pressed, ["fork", "retry", "new"]);
        let mut rt = Runtime::new(S { phone, busy: true, ..S::default() }, dock, (700.0, 400.0), Env::new(true, 1.0));
        settle(&mut rt);
        tap(&mut rt, "d-fork");
        assert!(rt.state.pressed.is_empty() && element(&rt, "d-fork").is_some_and(|e| e.disabled));
    }
}
