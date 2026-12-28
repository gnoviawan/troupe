//! Crew approvals (U9): the `requests` watch drives Today's "Needs you" group and the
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

pub(crate) fn requests_frame(list: Value) -> Output {
    Output::WatchDelta {
        watch: WsWatchName::Crew,
        scope: "requests".into(),
        delta: json!({ "requests": list }),
    }
}

fn err(code: &str, message: &str) -> Result<Option<Value>, WsError> {
    Err(WsError { code: code.into(), message: message.into(), details: None })
}

pub(crate) fn ledger(s: &State) -> Value {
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
                "preview": r.preview, "draft": r.draft, "state": "pending", "answer": null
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
fn today_lists_pending_oldest_first_and_drops_what_resolves_live() {
    let mut s = State::default();
    crate::crew::today_waiting_scene(&mut s);
    let frame = ledger(&s);
    let mut rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-waiting"));
    // The oldest (Leo, 30 min ago) is open; the others are rows with Look.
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
    assert!(!present(&rt, "crew-approval-perm-bima"), "nothing opens by itself in the resolved card's place");
    assert!(present(&rt, "crew-approval-row-perm-bima"), "the one left stays a row");
    assert!(present(&rt, "crew-approval-result-perm-leo"));
    assert_eq!(
        label(&rt, "crew-approval-result-perm-leo"),
        "Allowed to send · from Dina's phone: Leo: Send the reply to Pak Budi from Toko Rasa"
    );
    assert_eq!(
        label(&rt, "crew-approval-result-perm-raka"),
        "No longer waiting: Raka: Post the weekend promo on Instagram"
    );

    tap(&mut rt, "crew-approval-look-perm-bima");
    assert!(present(&rt, "crew-approval-perm-bima"), "Look opens it");

    // Nothing pending: the group is gone, so Today's zero states are unchanged.
    rt.update_if(|s, _| {
        s.apply(requests_frame(json!([])));
        true
    });
    rt.frame(0.1);
    assert!(!present(&rt, "crew-waiting"));
}

/// The ledger with Leo's request answered, as the host pushes it.
fn leo_answered(s: &State) -> Value {
    let mut list = ledger(s);
    for r in list.as_array_mut().unwrap() {
        if r["requestId"] == "perm-leo" {
            r["state"] = json!("answered");
            r["answer"] = json!({"optionId": "allow", "at": 1, "edited": false});
        }
    }
    list
}

#[test]
fn a_double_click_on_send_answers_only_the_card_it_was_aimed_at() {
    for size in [DESKTOP, PHONE] {
        let mut s = State::default();
        crate::crew::today_waiting_scene(&mut s);
        let mut rt = runtime_with(s, size);
        let (x, y) = rt.find("crew-approval-send-perm-leo").expect("Leo's Send");
        tap(&mut rt, "crew-approval-send-perm-leo");
        let list = leo_answered(&rt.state);
        rt.update(|s, _| s.apply(requests_frame(list)));
        rt.settle_all();
        rt.frame(0.05);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.05);
        let sent = responds(&rt.state);
        assert_eq!(sent.len(), 1, "the second click answers nothing at {size:?}");
        assert_eq!(sent[0]["requestId"], "perm-leo");
    }
}

#[test]
fn coming_back_to_today_opens_the_first_card_again() {
    let mut s = State::default();
    crate::crew::today_waiting_scene(&mut s);
    let list = leo_answered(&s);
    s.apply(requests_frame(list));
    let mut rt = runtime_with(s, DESKTOP);
    assert!(!present(&rt, "crew-approval-perm-raka"));
    assert!(present(&rt, "crew-approval-row-perm-raka"));
    rt.update(|s, tx| {
        s.open_crew_page(model::crew::CrewPage::Activity);
        s.crew_approvals_tick(0.1, tx);
        s.open_crew_page(model::crew::CrewPage::Today);
    });
    rt.settle_all();
    rt.frame(0.05);
    assert!(present(&rt, "crew-approval-perm-raka"));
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
    // A host that lacks the command is not asked again on this link.
    s.apply(requests_frame(json!([])));
    assert_eq!(raw_calls(&s, "crew_rules").len(), 1);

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
fn edit_comes_back_after_a_failed_rules_read() {
    let mut s = connected();
    s.apply(requests_frame(json!([])));
    let (call, _) = raw_calls(&s, "crew_rules")[0];
    s.apply(Output::Reply { call, result: err("INTERNAL", "the store is busy") });
    assert_eq!(s.crew_ui.approvals.edit, model::crew_requests::Support::Unknown);
    s.apply(requests_frame(json!([])));
    let calls = raw_calls(&s, "crew_rules");
    assert_eq!(calls.len(), 2, "the next ledger frame asks again");
    s.apply(Output::Reply { call: calls[1].0, result: Ok(Some(json!({"rules": []}))) });
    assert_eq!(s.crew_ui.approvals.edit, model::crew_requests::Support::Yes);
}

/// Two seconds of frames: long enough for a glide to land and report where it ended.
fn frames(rt: &mut rune::Runtime<State>) {
    for _ in 0..120 {
        rt.frame(1.0 / 60.0);
    }
}

#[test]
fn a_waiting_card_out_of_view_shows_the_way_back() {
    for size in [DESKTOP, PHONE] {
        let mut s = State::default();
        crate::crew::approval_chat_scene(&mut s);
        for n in 0..60 {
            let note = serde_json::from_value(json!({
                "id": format!("long-{n}"), "role": "agent", "streaming": false, "timestamp": 10 + n,
                "blocks": [{"type": "text", "text": format!("Note {n} about the order.")}]
            }))
            .expect("a message");
            s.session.chat.acp.messages.get_mut("crew-mia").expect("the chat").push(note);
        }
        let mut rt = runtime_with(s, size);
        frames(&mut rt);
        assert_eq!(rt.scroll_at_bottom("chat-scroll-crew-mia"), Some(true), "opens at the card");
        assert!(!present(&rt, "chat-latest-crew-mia"));

        for _ in 0..5 {
            rt.wheel(size.0 * 0.6, 300.0, 300.0);
            rt.frame(0.016);
        }
        frames(&mut rt);
        assert_eq!(rt.scroll_at_bottom("chat-scroll-crew-mia"), Some(false));
        assert!(present(&rt, "chat-latest-crew-mia"), "the card is below: the arrow shows");

        tap(&mut rt, "chat-latest-crew-mia");
        frames(&mut rt);
        assert_eq!(rt.scroll_at_bottom("chat-scroll-crew-mia"), Some(true));
        assert!(!present(&rt, "chat-latest-crew-mia"));
    }
}

/// The scene's one request, answered with an edit, as the host reports it.
fn edited(s: &State, follow_up: &str) -> Value {
    let mut list = ledger(s);
    list[0]["state"] = json!("answered");
    list[0]["answer"] = json!({"optionId": "reject", "at": 1, "edited": true, "followUp": follow_up});
    list
}

fn label(rt: &rune::Runtime<State>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .and_then(|e| e.label)
        .unwrap_or_else(|| panic!("no label on {key}"))
}

fn type_edit(s: &mut State, words: &str) {
    s.crew_ui.approval.edits.insert("perm-mia".into(), rune::TextEdit::new(words));
}

#[test]
fn an_edit_whose_follow_up_was_not_delivered_says_so() {
    // The host resolves the request first; its ledger push can land on either side of the reply.
    for ledger_first in [true, false] {
        let mut s = State::default();
        crate::crew::approval_edit_scene(&mut s);
        assert!(s.crew_ui.approval.edits["perm-mia"].text.starts_with("Halo Pak Budi"), "the draft seeds Edit");
        type_edit(&mut s, "Halo Pak Budi, ongkir gratis.");
        s.crew_approval_edit_submit("perm-mia");
        let edits = raw_calls(&s, "crew_request_edit");
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0].1, json!({"requestId": "perm-mia", "text": "Halo Pak Budi, ongkir gratis."}));
        let frame = requests_frame(edited(&s, "not_delivered"));
        let reply = Output::Reply {
            call: edits[0].0,
            result: err(model::crew_requests::FOLLOW_UP_NOT_DELIVERED, "the chat's agent is not running"),
        };
        s.session.chat.acp.pending_permissions.remove("perm-mia");
        s.rail.live.activity.replace(json!({"sessions": {}})).expect("nobody waits");
        if ledger_first {
            s.apply(frame);
            s.apply(reply);
        } else {
            s.apply(reply);
            s.apply(frame);
        }
        assert!(s.crew_ui.approval.editing.is_empty());

        let mut rt = runtime_with(s, DESKTOP);
        assert!(!present(&rt, "crew-approval-perm-mia"), "the request is resolved: no card");
        assert!(label(&rt, "crew-approval-result-perm-mia").starts_with("Not sent, and Mia didn't get your version. Write to Mia in the chat"));
        // Today keeps the failure past the usual few seconds, until it is dismissed.
        rt.update(|s, tx| {
            s.open_crew_page(model::crew::CrewPage::Today);
            s.crew_approvals_tick(crate::crew::approvals::RESULT_SECS + 1.0, tx);
        });
        rt.settle_all();
        rt.frame(0.05);
        assert!(present(&rt, "crew-waiting"), "Today is on screen");
        assert!(label(&rt, "crew-approval-result-perm-mia").starts_with("Not sent, and Mia"));
        tap(&mut rt, "crew-approval-dismiss-perm-mia");
        rt.settle_all();
        rt.frame(0.05);
        assert!(!present(&rt, "crew-waiting"));
    }
}

#[test]
fn a_queued_edit_that_fails_later_turns_into_a_failure() {
    let mut s = State::default();
    crate::crew::approval_edit_scene(&mut s);
    s.session.chat.acp.pending_permissions.remove("perm-mia");
    let (queued, failed) = (edited(&s, "queued"), edited(&s, "not_delivered"));
    s.apply(requests_frame(queued));
    let mut rt = runtime_with(s, DESKTOP);
    assert!(label(&rt, "crew-approval-result-perm-mia").starts_with("Not sent. Your version goes to Mia next"));
    rt.update(|s, _| s.apply(requests_frame(failed)));
    rt.frame(0.05);
    assert!(label(&rt, "crew-approval-result-perm-mia").starts_with("Not sent, and Mia"));
}

#[test]
fn an_edit_queued_before_a_reload_still_reports_its_failure() {
    let mut s = State::default();
    crate::crew::approval_edit_scene(&mut s);
    s.session.chat.acp.pending_permissions.remove("perm-mia");
    let (queued, failed) = (edited(&s, "queued"), edited(&s, "not_delivered"));
    // A reload starts with nothing; the first ledger already has the queued edit.
    s.crew_ui.approvals = model::crew_requests::Approvals::default();
    s.crew_ui.approval = crate::crew::approvals::CardUi::default();
    s.apply(requests_frame(queued));
    let mut rt = runtime_with(s, DESKTOP);
    assert!(!present(&rt, "crew-approval-result-perm-mia"), "old news shows no line");
    rt.update(|s, _| s.apply(requests_frame(failed)));
    rt.frame(0.05);
    assert!(label(&rt, "crew-approval-result-perm-mia").starts_with("Not sent, and Mia"));
}

#[test]
fn a_blank_or_oversized_edit_is_not_sent() {
    let mut s = State::default();
    crate::crew::approval_edit_scene(&mut s);
    type_edit(&mut s, "   ");
    s.crew_approval_edit_submit("perm-mia");
    // Bytes, not letters: half the limit in two-byte letters, plus one.
    let long = "é".repeat(model::crew_requests::MAX_EDIT_BYTES / 2 + 1);
    type_edit(&mut s, &long);
    s.crew_approval_edit_submit("perm-mia");
    assert!(raw_calls(&s, "crew_request_edit").is_empty());
    assert_eq!(s.crew_ui.approvals.errors["perm-mia"], "1 character too long. Shorten it first.");
    assert_eq!(s.crew_ui.approval.edits["perm-mia"].text, long, "nothing is cut");
    let rt = runtime_with(s, DESKTOP);
    let hint = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("crew-approval-edit-hint")).and_then(|e| e.text);
    assert_eq!(hint.as_deref(), Some("1 character too long"));
}

#[test]
fn a_new_arrival_never_replaces_the_open_card() {
    let mut s = State::default();
    crate::crew::today_waiting_scene(&mut s);
    let mut list = ledger(&s);
    let mut newer = list[0].clone();
    newer["requestId"] = json!("perm-new");
    newer["toolCallId"] = json!("call-new");
    newer["createdAt"] = json!(newer["createdAt"].as_u64().unwrap() + 60_000);
    list.as_array_mut().unwrap().push(newer);
    let mut rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-approval-send-perm-leo"));
    rt.update(|s, _| s.apply(requests_frame(list)));
    rt.frame(0.05);
    assert!(present(&rt, "crew-approval-send-perm-leo"), "the open card stays");
    assert!(present(&rt, "crew-approval-row-perm-new"), "the new one is a row");
    assert!(!present(&rt, "crew-approval-perm-new"));
}

#[test]
fn the_last_answer_shows_its_result_for_a_few_seconds() {
    let mut s = State::default();
    crate::crew::today_waiting_scene(&mut s);
    let mut leo = ledger(&s).as_array().unwrap().iter().find(|r| r["requestId"] == "perm-leo").unwrap().clone();
    s.apply(requests_frame(json!([leo.clone()])));
    leo["state"] = json!("answered");
    leo["answer"] = json!({"optionId": "allow", "at": 1, "edited": false});
    s.apply(requests_frame(json!([leo])));
    let mut rt = runtime_with(s, DESKTOP);
    assert!(label(&rt, "crew-approval-result-perm-leo").starts_with("Allowed to send"));
    rt.update(|s, tx| {
        s.crew_approvals_tick(crate::crew::approvals::RESULT_SECS - 0.5, tx);
    });
    rt.settle_all();
    rt.frame(0.05);
    assert!(present(&rt, "crew-waiting"));
    rt.update(|s, tx| {
        s.crew_approvals_tick(crate::crew::approvals::RESULT_SECS + 0.1, tx);
    });
    rt.settle_all();
    rt.frame(0.05);
    assert!(!present(&rt, "crew-waiting"), "then the group hides");
}

#[test]
fn the_chat_result_clears_when_the_user_writes_again() {
    let mut s = State::default();
    crate::crew::approval_chat_scene(&mut s);
    s.session.chat.acp.pending_permissions.remove("perm-mia");
    let mut list = ledger(&s);
    list[0]["state"] = json!("answered");
    list[0]["answer"] = json!({"optionId": "allow", "at": 1, "edited": false});
    s.apply(requests_frame(list));
    let mut rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-approval-result-perm-mia"));
    rt.update(|s, tx| {
        let said = serde_json::from_value(json!({
            "id": "u3", "role": "user", "blocks": [{"type": "text", "text": "Thanks"}],
            "streaming": false, "timestamp": crate::ids::now_ms() + 1_000.0
        }))
        .expect("a message");
        s.session.chat.acp.messages.get_mut("crew-mia").expect("the chat").push(said);
        s.crew_approvals_tick(0.1, tx);
    });
    rt.settle_all();
    rt.frame(0.05);
    assert!(!present(&rt, "crew-approval-result-perm-mia"));
}

#[test]
fn a_reconnect_keeps_a_half_typed_edit_and_the_rule_switch() {
    let mut s = State::default();
    crate::crew::approval_edit_scene(&mut s);
    type_edit(&mut s, "Halo Pak Budi, ongkir");
    s.crew_approval_rule_toggle("perm-mia");
    let frame = requests_frame(ledger(&s));
    s.crew.host = Some(s.host_switcher.active_host_id.clone());
    s.begin();
    s.apply(frame);
    assert!(s.crew_ui.approval.editing.contains("perm-mia"));
    assert_eq!(s.crew_ui.approval.edits["perm-mia"].text, "Halo Pak Budi, ongkir");
    assert!(s.crew_ui.approval.rule_on.contains("perm-mia"));

    // Another host may reuse request ids: nothing crosses.
    s.crew.host = Some("another-host".into());
    s.begin();
    assert!(s.crew_ui.approval.edits.is_empty() && s.crew_ui.approval.rule_on.is_empty());
    assert!(s.crew_ui.approvals.requests.is_empty());
}

#[test]
fn edit_opens_with_focus_and_cancel_hands_it_back() {
    let mut s = State::default();
    crate::crew::approval_chat_scene(&mut s);
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "crew-approval-edit-perm-mia");
    rt.settle_all();
    rt.frame(0.05);
    let focused = |rt: &rune::Runtime<State>| rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
    assert_eq!(focused(&rt).as_deref(), Some("crew-approval-edit-field-perm-mia"));
    tap(&mut rt, "crew-approval-edit-cancel");
    rt.settle_all();
    rt.frame(0.05);
    assert_eq!(focused(&rt).as_deref(), Some("crew-approval-edit-perm-mia"));
}

#[test]
fn an_edit_this_device_may_not_send_closes_and_reads_read_only() {
    let mut s = State::default();
    crate::crew::approval_edit_scene(&mut s);
    s.crew_approval_edit_submit("perm-mia");
    let (call, _) = raw_calls(&s, "crew_request_edit")[0];
    s.apply(Output::Reply { call, result: err(model::crew_requests::APPROVE_NOT_ALLOWED, "view only") });
    assert!(s.crew_ui.approval.editing.is_empty());
    let rt = runtime_with(s, DESKTOP);
    assert!(!present(&rt, "crew-approval-edit-field-perm-mia"));
    assert!(present(&rt, "crew-approval-readonly-perm-mia"));
}

#[test]
fn a_request_without_once_options_keeps_the_chats_own_prompt() {
    let mut s = State::default();
    crate::crew::approval_chat_scene(&mut s);
    let mut list = ledger(&s);
    list[0]["options"] = json!([{"optionId": "allow-always", "name": "Always allow", "kind": "allow_always"}]);
    s.apply(requests_frame(list));
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "permission-perm-mia"));
    assert!(!present(&rt, "crew-approval-perm-mia"));
}

#[test]
fn a_request_without_its_words_says_so_and_has_an_empty_edit() {
    let mut s = State::default();
    crate::crew::approval_shape_scene(&mut s);
    let mut rt = runtime_with(s, DESKTOP);
    assert!(!present(&rt, "crew-approval-preview-perm-mia"));
    let words = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("crew-approval-missing-perm-mia")).and_then(|e| e.text);
    assert_eq!(words.as_deref(), Some("Troupe can't show what's in it. If you aren't sure, press \"Don't send\" and ask Mia."));
    tap(&mut rt, "crew-approval-edit-perm-mia");
    assert_eq!(rt.state.crew_ui.approval.edits["perm-mia"].text, "");
}

#[test]
fn the_hosts_always_asks_hides_the_switch() {
    let mut s = State::default();
    crate::crew::approval_payment_scene(&mut s);
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-approval-always-perm-mia"));
    assert!(!present(&rt, "crew-approval-rule-perm-mia"));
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
    // The ones that are folded look like something to press.
    let drawn = rt.elements();
    for key in ["crew-approval-row-perm-raka", "crew-approval-row-perm-bima"] {
        let row = drawn.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).expect(key);
        let words = drawn.iter().find(|e| e.path.starts_with(&row.path) && e.text.as_deref().is_some_and(|w| w.contains(" wants to "))).expect(key);
        let room = row.rect[0] + row.rect[2] - words.rect[0] - words.rect[2];
        assert!((27.0..=29.0).contains(&room), "a chevron stands at the end of {key}: {room}");
    }
    let mut s = State::default();
    crate::crew::approval_chat_scene(&mut s);
    let mut rt = runtime_with(s, PHONE);
    assert!(present(&rt, "crew-approval-rule-switch-perm-mia"));
    // A long draft folds to three lines with a way to read the rest.
    tap(&mut rt, "crew-approval-more-perm-mia");
    assert!(rt.state.crew_ui.approval.preview_open.contains("perm-mia"));
}
