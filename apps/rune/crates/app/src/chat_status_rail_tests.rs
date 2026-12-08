//! The chat's status rail (`ChatStatusChips`): the Subagents segment above Background, one
//! panel open at a time, the live region, and a panel whose pill emptied closing.

use rune::Runtime;
use serde_json::json;

use crate::State;
use crate::composer_accounts_tests::{claude_chat, settle};
use crate::tests::{present, tap};

const CHAT: &str = "chat-1";

fn element(rt: &Runtime<State>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

/// The chat ran a user turn that launched subagent `a` (running) and `b` (failed), and left a
/// background command running.
fn busy_chat() -> Runtime<State> {
    let mut rt = claude_chat();
    rt.update_if(|s, _| {
        let user = json!({ "id": "u-1", "role": "user", "blocks": [{ "type": "text", "text": "go" }], "streaming": false, "timestamp": 1000.0, "seq": 1.0 });
        s.chat.acp.messages.entry(CHAT.into()).or_default().push(serde_json::from_value(user).expect("message"));
        let record = |id: &str, activity: &str, end: serde_json::Value| {
            json!({ "id": format!("sub-{id}"), "title": format!("Task {id}"), "background": false, "source": "acp-rfd", "activity": activity, "end": end,
                "caps": { "stop": "session-cancel", "transcript": "none", "liveProgress": false, "usage": false } })
        };
        for (n, (id, activity, end)) in [("a", "running", json!(null)), ("b", "idle", json!({ "reason": "failed" }))].into_iter().enumerate() {
            let tool = json!({ "toolCallId": id, "title": "Task", "status": "in_progress", "seq": 2.0 + n as f64, "timestamp": 2000.0 + n as f64, "subagent": record(id, activity, end) });
            s.chat.acp.tool_calls.entry(CHAT.into()).or_default().push(serde_json::from_value(tool).expect("tool"));
        }
        let session = s.chat.acp.sessions.get_mut(CHAT).expect("the chat");
        session.active_turn = true;
        session.background_commands = Some(json!({ "agentId": "agent-1", "revision": 1, "commands": [
            { "toolCallId": "tc-1", "title": "Dev server", "command": "bun dev", "startedAtMs": 0, "state": "running" },
        ] }));
        true
    });
    settle(&mut rt);
    rt
}

#[test]
fn the_subagents_segment_leads_the_rail_with_its_count_mark_and_words() {
    let mut rt = busy_chat();
    let key = format!("chat-subagents-{CHAT}-segment");
    let segment = element(&rt, &key).expect("the rail shows a Subagents segment");
    assert_eq!(
        segment.label.as_deref(),
        Some("Subagents: 1 working, 1 failed")
    );
    let background =
        element(&rt, &format!("chat-background-{CHAT}-segment")).expect("and Background");
    assert!(
        segment.rect[1] < background.rect[1],
        "Subagents sits above Background"
    );
    let live = element(&rt, &format!("chat-status-live-{CHAT}")).expect("the live region");
    assert_eq!(
        live.label.as_deref(),
        Some("Subagents: 1 working, 1 failed. 1 command running in the background")
    );

    tap(&mut rt, &key);
    assert_eq!(rt.state.chat.subagents_open.as_deref(), Some(CHAT));
    assert!(present(&rt, "subagent-row-a") && present(&rt, "subagent-row-b"));
    // One panel at a time. (A press on another segment while a popover is open first lands
    // on the popover's outside-press dismissal, so drive the open state directly.)
    rt.state.chat.background_open = Some(CHAT.into());
    rt.state.set_subagents_open(CHAT, true);
    assert_eq!(
        rt.state.chat.background_open, None,
        "opening Subagents closes Background"
    );
    rt.state.chat.changes.open = Some(CHAT.into());
    rt.state.set_subagents_open(CHAT, true);
    assert_eq!(rt.state.chat.changes.open, None, "and Changes");
    rt.state.set_subagents_open(CHAT, false);
    assert_eq!(rt.state.chat.subagents_open, None);
}

#[test]
fn a_new_turn_without_subagents_empties_the_pill_and_closes_its_panel() {
    let mut rt = busy_chat();
    tap(&mut rt, &format!("chat-subagents-{CHAT}-segment"));
    assert_eq!(rt.state.chat.subagents_open.as_deref(), Some(CHAT));
    rt.update_if(|s, _| {
        let user = json!({ "id": "u-2", "role": "user", "blocks": [{ "type": "text", "text": "next" }], "streaming": false, "timestamp": 9000.0, "seq": 9.0 });
        s.chat.acp.messages.entry(CHAT.into()).or_default().push(serde_json::from_value(user).expect("message"));
        true
    });
    settle(&mut rt);
    assert!(
        element(&rt, &format!("chat-subagents-{CHAT}-segment")).is_none(),
        "the pill leaves"
    );
    assert_eq!(
        rt.state.chat.subagents_open.as_deref(),
        Some(CHAT),
        "until the next poll"
    );
    // The app's poll (`subagent_clock_tick`) settles the stale open state.
    let now = rt.state.now;
    rt.state.subagent_clock_tick(now, true);
    assert_eq!(
        rt.state.chat.subagents_open, None,
        "its panel does not reopen when subagents come back"
    );
}

#[test]
fn a_hidden_chat_closes_its_status_panels_and_they_stay_closed_when_it_shows_again() {
    let mut rt = busy_chat();
    tap(&mut rt, &format!("chat-subagents-{CHAT}-segment"));
    assert_eq!(rt.state.chat.subagents_open.as_deref(), Some(CHAT));
    let list = format!("chat-subagents-{CHAT}-list");
    assert!(present(&rt, &list), "its panel lists the subagents");
    rt.state.chat.background_open = Some(CHAT.into());
    rt.state.chat.subagent_stop_ask = Some(ui::chat::subagents_pill::StopAsk {
        session: CHAT.into(),
        subagent_id: "sub-a".into(),
    });
    // Another page replaces the chat without a close gesture on the popover.
    rt.update_if(|s, _| {
        s.open_snapshots();
        true
    });
    settle(&mut rt);
    assert!(rt.state.drawn_chats().is_empty(), "Snapshots draws no chat");
    let now = rt.state.now;
    rt.state.subagent_clock_tick(now, true);
    assert_eq!(
        rt.state.chat.subagents_open, None,
        "the hidden chat's Subagents panel closes"
    );
    assert_eq!(
        rt.state.chat.background_open, None,
        "and its Background panel"
    );
    assert_eq!(
        rt.state.chat.subagent_stop_ask, None,
        "and its Stop confirm"
    );
    rt.update_if(|s, _| {
        s.route = crate::Route::Workspace;
        true
    });
    settle(&mut rt);
    assert_eq!(rt.state.drawn_chats(), [CHAT], "the chat shows again");
    assert!(!present(&rt, &list), "its Subagents panel does not reopen");
    let now = rt.state.now;
    rt.state.subagent_clock_tick(now, true);
    assert_eq!(rt.state.chat.subagents_open, None);
}

#[test]
fn settings_over_the_chat_closes_its_status_panel() {
    let mut rt = busy_chat();
    tap(&mut rt, &format!("chat-subagents-{CHAT}-segment"));
    assert_eq!(rt.state.chat.subagents_open.as_deref(), Some(CHAT));
    rt.update_if(|s, _| {
        s.open_settings(None);
        true
    });
    settle(&mut rt);
    let now = rt.state.now;
    rt.state.subagent_clock_tick(now, true);
    assert_eq!(
        rt.state.chat.subagents_open, None,
        "Settings covers the chat, so its panel closes"
    );
    rt.update_if(|s, _| {
        s.close_settings();
        true
    });
    settle(&mut rt);
    assert!(
        !present(&rt, &format!("chat-subagents-{CHAT}-list")),
        "and it does not reopen with Settings closed"
    );
}
