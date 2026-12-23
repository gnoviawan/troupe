//! A past turn's subagents open from the line folded into their turn, on the desktop and on the
//! phone, and the closed detail gives focus back to the row.

use rune::{Key, Runtime};
use serde_json::json;

use crate::State;
use crate::chat_agents_tray::tests::{busy_chat, launch_agents, phone_chat};
use crate::subagent_panel_tests::{key, panel_open};
use crate::tests::{present, tap};

const LINE: &str = "agents-a-toggle";
const ROW: &str = "past-agent-b";
const ACTIVITY: &str = "activity-toggle-activity:u-1";

/// Frames with the app's own poll before each, which keeps the phone sheet on the back stack.
fn settle(rt: &mut Runtime<State>) {
    for _ in 0..12 {
        rt.update_if(|s, tx| crate::poll(s, 0.0, tx));
        rt.frame(0.1);
    }
}

fn focused(rt: &Runtime<State>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key)
}

/// The turn ends, its agents with it, and the user sends another message.
fn move_on(rt: &mut Runtime<State>) {
    rt.update_if(|s, _| {
        let acp = &mut s.session.chat.acp;
        for tool in acp.tool_calls.get_mut("chat-1").expect("the calls") {
            tool["subagent"]["activity"] = json!("idle");
            tool["subagent"]["end"] = json!({ "reason": "completed" });
        }
        let user = json!({ "id": "u-2", "role": "user", "blocks": [{ "type": "text", "text": "go on" }], "streaming": false, "timestamp": 9000.0, "seq": 9.0 });
        acp.messages.get_mut("chat-1").expect("the messages").push(serde_json::from_value(user).expect("message"));
        let session = acp.sessions.get_mut("chat-1").expect("the chat");
        session.active_turn = false;
        session.background_commands = None;
        true
    });
    settle(rt);
}

fn open_line(rt: &mut Runtime<State>) {
    if !present(rt, LINE) {
        tap(rt, ACTIVITY);
        settle(rt);
    }
    tap(rt, LINE);
    settle(rt);
}

#[test]
fn a_past_agent_opens_from_its_turn_and_takes_focus_back() {
    let mut rt = busy_chat();
    assert!(present(&rt, "agents-tray-chat-1-toggle") && !present(&rt, LINE), "the tray has them, the transcript does not");
    move_on(&mut rt);
    assert!(!present(&rt, "agents-tray-chat-1-toggle"), "the tray dropped them");
    open_line(&mut rt);
    for how in ["back", "escape", "back-to-chat"] {
        if how == "back" { tap(&mut rt, ROW) } else { key(&mut rt, Key::Enter) }
        settle(&mut rt);
        assert_eq!(panel_open(&rt).as_deref(), Some("b"), "{how}");
        assert_eq!(focused(&rt).as_deref(), Some("subagent-back-chat-1"), "{how}: focus goes in");
        match how {
            "back" => tap(&mut rt, "subagent-back-chat-1"),
            "escape" => key(&mut rt, Key::Escape),
            _ => tap(&mut rt, "subagent-back-to-chat-chat-1"),
        }
        settle(&mut rt);
        assert_eq!(panel_open(&rt), None, "{how}: closed");
        assert_eq!(focused(&rt).as_deref(), Some(ROW), "{how}: focus returns to the row");
    }
    tap(&mut rt, ROW);
    settle(&mut rt);
    key(&mut rt, Key::Up);
    settle(&mut rt);
    assert_eq!(panel_open(&rt).as_deref(), Some("a"), "Previous walks the line's agents");
}

#[test]
fn a_past_agent_opens_the_phone_sheet_and_takes_focus_back() {
    let mut rt = phone_chat((390.0, 844.0));
    rt.update_if(|s, _| {
        s.session.chat.acp.messages.clear();
        s.session.chat.acp.tool_calls.clear();
        true
    });
    launch_agents(&mut rt);
    move_on(&mut rt);
    open_line(&mut rt);
    for how in ["close", "system back"] {
        tap(&mut rt, ROW);
        settle(&mut rt);
        assert_eq!(panel_open(&rt).as_deref(), Some("b"), "{how}");
        if how == "close" {
            tap(&mut rt, "subagent-close-chat-1");
        } else {
            rt.update_if(|s, _| {
                s.close_top();
                true
            });
        }
        settle(&mut rt);
        assert_eq!(panel_open(&rt), None, "{how}: closed");
        assert_eq!(focused(&rt).as_deref(), Some(ROW), "{how}: focus returns to the row");
    }
}
