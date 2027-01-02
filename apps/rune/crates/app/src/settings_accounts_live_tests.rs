use client::ws::Output;
use model::settings::accounts::Provider;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsEvent, WsEventType, WsRequestType, WsWatchName};

use crate::State;
use crate::composer_accounts_tests::{calls, claude_chat, settle};

fn push(rt: &mut Runtime<State>, payload: Value) {
    rt.update_if(|s, _| {
        s.apply(Output::WatchDelta {
            watch: WsWatchName::Agents,
            scope: String::new(),
            delta: json!({ "event": "claude_usage_update", "payload": payload }),
        });
        true
    });
    settle(rt);
}

fn held(rt: &Runtime<State>) -> Option<f64> {
    rt.state.account_group(Provider::Claude).usage.get("personal")?["windows"][0]["percent"].as_f64()
}

#[test]
fn a_running_claude_agent_moves_its_accounts_usage() {
    let mut rt = claude_chat();
    assert_eq!(held(&rt), Some(42.0));
    push(&mut rt, json!({ "usage": { "accountId": "personal", "status": "ok", "subscriptionType": "max", "checkedAt": 5, "message": null,
        "windows": [{ "kind": "session", "group": "session", "scope": null, "percent": 61.0, "resetsAt": null, "severity": null }] } }));
    assert_eq!(held(&rt), Some(61.0));
    assert!(rt.state.account_group(Provider::Codex).usage.is_empty());
}

#[test]
fn a_dropped_read_is_read_again_with_the_account_list() {
    let mut rt = claude_chat();
    push(&mut rt, json!({ "invalidated": "personal" }));
    assert_eq!(held(&rt), None);
    assert_eq!(calls(&rt.state, WsRequestType::ListClaudeAccounts).len(), 2);
    assert_eq!(calls(&rt.state, WsRequestType::ListClaudeUsage).len(), 2);
}

#[test]
fn a_claude_prompt_error_keeps_its_reset_in_the_dock() {
    let mut rt = claude_chat();
    let limit = json!({ "status": "rejected", "resetsAt": 4_000_000_000_i64, "kind": "five_hour", "percent": null, "overageInUse": false });
    let usage = json!({ "agentId": "agent-1", "sessionId": "chat-1", "used": 0, "size": 0, "limitReached": limit });
    let error = json!({ "agentId": "agent-1", "sessionId": "chat-1", "message": "You've hit your 5-hour limit",
        "code": -32603, "providerCode": "provider_quota_exceeded", "data": { "errorKind": "rate_limit" } });
    rt.update_if(|s, _| {
        s.apply(Output::Event(WsEvent { sid: Some("chat-1".into()), seq: 1, kind: WsEventType::UsageUpdate, payload: usage }));
        s.apply(Output::WatchDelta {
            watch: WsWatchName::Agents,
            scope: String::new(),
            delta: json!({ "event": "agent_error", "payload": error }),
        });
        true
    });
    settle(&mut rt);
    let ctx = rt.state.limit_ctx("chat-1").expect("the chat is at its limit");
    assert_eq!(ctx.limit.resets_at, Some(4_000_000_000.0));
}
