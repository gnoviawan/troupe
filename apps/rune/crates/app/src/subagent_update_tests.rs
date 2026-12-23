//! A sub-agent update row opens the detail of a run the agents tray no longer lists: it settled,
//! and the user has sent another message since. Closing the detail returns focus to that row.

use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::json;

use crate::State;
use crate::subagent_panel_tests::{FIRST, chat_at, dispatch, has_text, key, panel_open, step};
use crate::tests::{present, tap};

const GONE: &str = "run-gone";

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

/// A run settles, the host's update names it and one the chat never held, and the user goes on.
fn later_turn(size: (f32, f32)) -> (Runtime<State>, String) {
    let mut rt = chat_at(size);
    step(&mut rt, dispatch(FIRST, "Explore the router", json!({ "source": "orchestrated", "activity": "idle", "end": { "reason": "completed" } }), 20));
    let item = |run: &str, title: &str| json!({ "kind": "settled", "runId": run, "title": title, "agentName": "Codex", "state": "completed", "excerpt": "Mapped it" });
    let update = json!({ "version": 1, "items": [item(FIRST.trim_start_matches("termul-subagent:"), "Explore the router"), item(GONE, "Trimmed away")] });
    let prompt = |turn: &str, block: serde_json::Value, seq: u64| json!({ "_onUserPrompt": [{ "agentId": "agent-1", "sessionId": "chat-1", "turnId": turn, "content": [block] }, seq] });
    step(&mut rt, prompt("t2", json!({ "type": "text", "text": "[Troupe] 2 reported back.", "_meta": { "troupe.dev/subagentUpdate": update } }), 30));
    step(&mut rt, prompt("t3", json!({ "type": "text", "text": "thanks, go on" }), 40));
    settle(&mut rt);
    let toggle = rt.elements().into_iter().filter_map(|e| e.key).find(|k| k.starts_with("subagent-update-toggle-")).expect("the update's chip");
    tap(&mut rt, &toggle);
    settle(&mut rt);
    let row = toggle.replace("-toggle-", "-") + "-0-open";
    (rt, row)
}

#[test]
fn an_update_row_opens_a_run_the_tray_dropped_and_takes_focus_back() {
    let (mut rt, row) = later_turn((1280.0, 800.0));
    assert!(!present(&rt, "agents-tray-chat-1-toggle"), "the tray lists no settled run of an older turn");
    for how in ["back", "escape", "back-to-chat"] {
        // The first time by hand; then the row has focus back, and Return opens it.
        if how == "back" { tap(&mut rt, &row) } else { key(&mut rt, Key::Enter) }
        settle(&mut rt);
        assert_eq!(panel_open(&rt).as_deref(), Some(FIRST), "{how}");
        assert!(present(&rt, "subagent-surface-chat-1"), "{how}: the detail shows");
        assert_eq!(focused(&rt).as_deref(), Some("subagent-back-chat-1"), "{how}: focus goes in");
        match how {
            "back" => tap(&mut rt, "subagent-back-chat-1"),
            "escape" => key(&mut rt, Key::Escape),
            _ => tap(&mut rt, "subagent-back-to-chat-chat-1"),
        }
        settle(&mut rt);
        assert_eq!(panel_open(&rt), None, "{how}: closed");
        assert_eq!(focused(&rt).as_deref(), Some(row.as_str()), "{how}: focus returns to the row");
    }
}

#[test]
fn an_update_row_opens_the_phone_sheet_and_takes_focus_back() {
    let (mut rt, row) = later_turn((390.0, 844.0));
    for how in ["close", "back", "escape", "system back"] {
        tap(&mut rt, &row);
        settle(&mut rt);
        assert_eq!(panel_open(&rt).as_deref(), Some(FIRST), "{how}");
        assert!(has_text(&rt, "Subagent of this chat"), "{how}: the sheet shows");
        match how {
            "close" => tap(&mut rt, "subagent-close-chat-1"),
            "back" => tap(&mut rt, "subagent-back-chat-1"),
            // A key the sheet's own controls leave goes to the app, which closes the top overlay.
            "escape" => {
                rt.update_if(|s, tx| crate::keys::on_key(s, &KeyEvent { key: Key::Escape, mods: Mods::default() }, tx));
            }
            _ => {
                rt.update_if(|s, _| s.close_top());
            }
        }
        settle(&mut rt);
        assert_eq!(panel_open(&rt), None, "{how}: closed");
        assert_eq!(focused(&rt).as_deref(), Some(row.as_str()), "{how}: focus returns to the row");
    }
}

#[test]
fn a_row_whose_run_the_chat_no_longer_holds_is_plain() {
    let (mut rt, row) = later_turn((1280.0, 800.0));
    let gone = row.replace("-0-open", "-1");
    assert!(present(&rt, &gone) && !present(&rt, &format!("{gone}-open")));
    tap(&mut rt, &gone);
    settle(&mut rt);
    assert_eq!(panel_open(&rt), None);
}
