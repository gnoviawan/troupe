//! Crew approvals (U9): the `requests` watch drives Today's "Waiting on you" group and the
//! member chat's card; answers go through `respond_permission`, a rule or an edit; an older
//! host hides what it does not know.

use client::ws::{Command, Output};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType, WsWatchName};

use crate::State;
use crate::tests::{connected, present, runtime_with, tap};

const DESKTOP: (f32, f32) = (1280.0, 800.0);
const PHONE: (f32, f32) = (390.0, 844.0);

fn raw_calls(s: &State, want: &str) -> Vec<(u64, Value)> {
    s.session
        .sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::RawCall { call, kind, payload, .. } if kind == want => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

fn responds(s: &State) -> Vec<Value> {
    s.session
        .sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: WsRequestType::RespondPermission, payload, .. } => Some(payload.clone()),
            _ => None,
        })
        .collect()
}

fn requests_frame(list: Value) -> Output {
    Output::WatchDelta {
        watch: WsWatchName::Crew,
        scope: "requests".into(),
        delta: json!({ "requests": list }),
    }
}

fn err(code: &str, message: &str) -> Result<Option<Value>, WsError> {
    Err(WsError { code: code.into(), message: message.into(), details: None })
}

fn ledger(s: &State) -> Value {
    // The scene's ledger, as the host would send it again.
    let list: Vec<Value> = s
        .crew_ui
        .approvals
        .requests
        .iter()
        .map(|r| {
            json!({
                "requestId": r.request_id, "agentId": r.agent_id, "sessionId": r.session_id,
                "memberId": r.member_id, "createdAt": r.created_at, "toolCallId": r.tool_call_id,
                "kind": r.kind, "title": r.title, "toolName": r.tool_name, "mcpServer": r.mcp_server,
                "options": r.options.iter().map(|o| json!({"optionId": o.option_id, "name": o.name, "kind": o.kind})).collect::<Vec<_>>(),
                "preview": r.preview, "state": "pending", "answer": null
            })
        })
        .collect();
    Value::Array(list)
}

#[test]
fn a_link_watches_the_ledger_and_asks_what_the_host_supports_once_it_answers() {
    let mut s = connected();
    assert!(s.session.sync.sent.iter().any(|c| matches!(c,
        Command::Watch { watch: WsWatchName::Crew, scope } if scope == "requests")));
    // Nothing is asked before the host shows it has a ledger.
    assert!(raw_calls(&s, "crew_rules").is_empty());
    s.apply(requests_frame(json!([])));
    s.apply(requests_frame(json!([])));
    assert_eq!(raw_calls(&s, "crew_always_asks").len(), 1);
    assert_eq!(raw_calls(&s, "crew_rules").len(), 1);
}

#[test]
fn today_lists_pending_newest_first_and_drops_what_resolves_live() {
    let mut s = State::default();
    crate::crew::today_waiting_scene(&mut s);
    let frame = ledger(&s);
    let mut rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-waiting"));
    // The newest (Leo, 8 min ago) is open; the others are rows with Look.
    assert!(present(&rt, "crew-approval-perm-leo"));
    assert!(present(&rt, "crew-approval-row-perm-raka"));
    assert!(present(&rt, "crew-approval-row-perm-bima"));
    tap(&mut rt, "crew-approval-look-perm-raka");
    assert!(present(&rt, "crew-approval-perm-raka"));
    assert!(present(&rt, "crew-approval-row-perm-leo"));

    // Leo's is answered on a phone, Raka's expires: the watch push merges live.
    let mut list = frame.as_array().unwrap().clone();
    for r in &mut list {
        match r["requestId"].as_str() {
            Some("perm-leo") => {
                r["state"] = json!("answered");
                r["answer"] = json!({"optionId":"allow","at":1,"deviceName":"Dina's phone","edited":false});
            }
            Some("perm-raka") => r["state"] = json!("expired"),
            _ => {}
        }
    }
    rt.update_if(|s, _| {
        s.apply(requests_frame(Value::Array(list.clone())));
        true
    });
    rt.frame(0.05);
    assert!(!present(&rt, "crew-approval-perm-leo"));
    assert!(!present(&rt, "crew-approval-row-perm-raka"));
    assert!(present(&rt, "crew-approval-perm-bima"), "the one left opens");
    assert!(present(&rt, "crew-approval-result-perm-leo"));
    assert_eq!(rt.state.crew_ui.approvals.result_line(rt.state.crew_ui.approvals.get("perm-leo").unwrap()), "Sent · from Dina's phone");
    assert!(!present(&rt, "crew-approval-result-perm-raka"), "an expired request drops out");

    // Nothing pending: the group is gone, so Today's zero states are unchanged.
    rt.update_if(|s, _| {
        s.apply(requests_frame(json!([])));
        true
    });
    rt.frame(0.1);
    assert!(!present(&rt, "crew-waiting"));
}

#[test]
fn send_answers_allow_once_and_never_allow_always() {
    let mut s = State::default();
    crate::crew::today_waiting_scene(&mut s);
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "crew-approval-send-perm-leo");
    let sent = responds(&rt.state);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["optionId"], "allow");
    assert_eq!(sent[0]["requestId"], "perm-leo");
    assert!(rt.state.crew_ui.approval.busy.contains("perm-leo"));
    tap(&mut rt, "crew-approval-send-perm-leo");
    assert_eq!(responds(&rt.state).len(), 1, "a second press while busy sends nothing");
}

#[test]
fn dont_send_answers_reject_once() {
    let mut s = State::default();
    crate::crew::today_waiting_scene(&mut s);
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "crew-approval-reject-perm-leo");
    assert_eq!(responds(&rt.state)[0]["optionId"], "reject");
}

#[test]
fn the_rule_switch_turns_send_into_a_rule() {
    let mut s = State::default();
    crate::crew::approval_chat_scene(&mut s);
    let mut rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-approval-perm-mia"), "the chat shows the Crew card");
    assert!(!present(&rt, "permission-perm-mia"), "not the generic prompt");
    tap(&mut rt, "crew-approval-rule-switch-perm-mia");
    tap(&mut rt, "crew-approval-send-perm-mia");
    let rules = raw_calls(&rt.state, "crew_rule_from_request");
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].1, json!({"requestId": "perm-mia"}));
    assert!(responds(&rt.state).is_empty(), "the host answers allow_once itself");
}

#[test]
fn send_in_the_chat_answers_through_the_chat_prompt() {
    let mut s = State::default();
    crate::crew::approval_chat_scene(&mut s);
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "crew-approval-send-perm-mia");
    assert_eq!(responds(&rt.state)[0]["optionId"], "allow");
    assert!(!rt.state.session.chat.acp.pending_permissions.contains_key("perm-mia"));
}

#[test]
fn always_asks_shows_its_chip_and_hides_the_rule_switch() {
    let mut s = State::default();
    crate::crew::approval_chat_scene(&mut s);
    let mut frame = ledger(&s);
    frame[0]["title"] = json!("Send the invoice 0412 reminder");
    s.apply(requests_frame(frame));
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-approval-always-perm-mia"));
    assert!(!present(&rt, "crew-approval-rule-perm-mia"));
}

#[test]
fn an_older_host_hides_the_whole_feature() {
    let mut s = connected();
    // It ignores the scope and sends the Crew view on the requests watch.
    s.apply(Output::WatchState {
        watch: WsWatchName::Crew,
        scope: "requests".into(),
        state: json!({"members": []}),
    });
    assert!(s.crew_ui.approvals.unsupported);
    // The unscoped watch is untouched by it.
    assert!(!s.crew.loaded);

    let mut s = State::default();
    crate::crew::approval_chat_scene(&mut s);
    s.apply(Output::WatchRefused {
        watch: WsWatchName::Crew,
        scope: "requests".into(),
        error: WsError { code: "not_implemented".into(), message: "unknown watch".into(), details: None },
    });
    assert!(s.crew_ui.approvals.unsupported);
    let rt = runtime_with(s, DESKTOP);
    assert!(!present(&rt, "crew-approval-perm-mia"));
    assert!(present(&rt, "permission-perm-mia"), "the chat keeps its usual prompt");
}

#[test]
fn unknown_rule_commands_hide_the_switch_and_edit() {
    let mut s = connected();
    s.apply(requests_frame(json!([])));
    let (call, _) = raw_calls(&s, "crew_rules")[0];
    s.apply(Output::Reply { call, result: err("BAD_REQUEST", "Unknown command: crew_rules") });
    assert_eq!(s.crew_ui.approvals.rules, model::crew_requests::Support::No);
    assert_eq!(s.crew_ui.approvals.edit, model::crew_requests::Support::No);

    let mut s = State::default();
    crate::crew::approval_chat_scene(&mut s);
    s.crew_ui.approvals.rules = model::crew_requests::Support::No;
    s.crew_ui.approvals.edit = model::crew_requests::Support::No;
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-approval-send-perm-mia"));
    assert!(!present(&rt, "crew-approval-rule-perm-mia"));
    assert!(!present(&rt, "crew-approval-edit-perm-mia"));
}

#[test]
fn an_edit_whose_follow_up_was_not_delivered_says_so() {
    let mut s = State::default();
    crate::crew::approval_edit_scene(&mut s);
    assert!(s.crew_ui.approval.edit.text.starts_with("Halo Pak Budi"), "plain preview seeds Edit");
    s.crew_ui.approval.edit = rune::TextEdit::new("Halo Pak Budi, ongkir gratis.");
    s.crew_approval_edit_submit();
    let edits = raw_calls(&s, "crew_request_edit");
    assert_eq!(edits.len(), 1);
    assert_eq!(edits[0].1, json!({"requestId": "perm-mia", "text": "Halo Pak Budi, ongkir gratis."}));
    s.apply(Output::Reply {
        call: edits[0].0,
        result: err(model::crew_requests::FOLLOW_UP_NOT_DELIVERED, "the chat's agent is not running"),
    });
    assert_eq!(s.crew_ui.approval.editing, None);
    assert_eq!(
        s.crew_ui.approvals.errors.get("perm-mia").map(String::as_str),
        Some(model::crew_requests::FOLLOW_UP_COPY)
    );
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-approval-error-perm-mia"));
}

#[test]
fn a_blank_or_oversized_edit_is_not_sent() {
    let mut s = State::default();
    crate::crew::approval_edit_scene(&mut s);
    s.crew_ui.approval.edit = rune::TextEdit::new("   ");
    s.crew_approval_edit_submit();
    s.crew_ui.approval.edit = rune::TextEdit::new("x".repeat(model::crew_requests::MAX_EDIT_BYTES + 1));
    s.crew_approval_edit_submit();
    assert!(raw_calls(&s, "crew_request_edit").is_empty());
    assert!(s.crew_ui.approvals.errors.contains_key("perm-mia"));
}

#[test]
fn a_device_that_cannot_approve_sees_cards_read_only() {
    let mut s = State::default();
    crate::crew::today_waiting_scene(&mut s);
    s.crew_approval_act("perm-leo", model::crew_requests::Act::Allow);
    let call = s.session.sync.pending.iter().find_map(|(call, p)| {
        matches!(p, crate::sync::Pending::Crew(crate::crew::members::Call::Approval(_))).then_some(*call)
    });
    s.apply(Output::Reply { call: call.expect("respond call"), result: err(model::crew_requests::APPROVE_NOT_ALLOWED, "view only") });
    assert!(s.crew_ui.approvals.view_only);
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-approval-readonly-perm-leo"));
    assert!(!present(&rt, "crew-approval-send-perm-leo"));
}

#[test]
fn phone_cards_stack_and_keep_every_control() {
    let mut s = State::default();
    crate::crew::today_waiting_scene(&mut s);
    let rt = runtime_with(s, PHONE);
    for key in ["crew-approval-send-perm-leo", "crew-approval-edit-perm-leo", "crew-approval-reject-perm-leo"] {
        assert!(present(&rt, key), "missing {key}");
    }
    let mut s = State::default();
    crate::crew::approval_chat_scene(&mut s);
    let rt = runtime_with(s, PHONE);
    assert!(present(&rt, "crew-approval-rule-switch-perm-mia"));
}
