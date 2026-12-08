use client::ws::{Command, Output};
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{SessionSubscribeReply, WsError, WsEvent, WsEventType, WsRequestType};

use crate::State;
use crate::mcp_install_view::FormKey;
use crate::tests::{present, tap};

fn chat() -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply {
        call: 7,
        result: Ok(None),
    });
    s.apply(Output::Reply {
        call: 8,
        result: Ok(None),
    });
    let mut rt = Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update_if(|s, _| {
        s.install_new_chat("chat-1", "agent-1");
        s.workspace.step(model::workspace::Event::AddAgentChatTab(
            "chat-1".into(),
            None,
        ));
        true
    });
    rt.frame(0.05);
    rt
}

fn request(extra: Value) -> Value {
    let mut request = json!({
        "requestId": "inst-1",
        "agentId": "agent-1",
        "sessionId": "chat-1",
        "name": "weather",
        "title": "weather",
        "transport": "stdio",
        "form": { "fields": [
            { "id": "region", "label": "Region", "target": { "kind": "env" }, "isRequired": true, "default": "us" },
            { "id": "token", "label": "API token", "target": { "kind": "env" }, "isRequired": true, "isSecret": true },
        ] },
    });
    request
        .as_object_mut()
        .expect("an object")
        .extend(extra.as_object().cloned().unwrap_or_default());
    request
}

fn deliver(rt: &mut Runtime<State>, kind: WsEventType, payload: Value) {
    rt.update_if(|s, _| {
        s.apply(Output::Event(WsEvent {
            sid: Some("chat-1".into()),
            seq: 0,
            kind,
            payload: payload.clone(),
        }));
        true
    });
    rt.frame(0.1);
    rt.frame(0.15);
}

fn answers(s: &State) -> Vec<(u64, Value)> {
    s.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call {
                call,
                kind: WsRequestType::AnswerMcpInstall,
                payload,
                ..
            } => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn the_card_takes_the_composers_place_and_reviews_then_installs() {
    let mut rt = chat();
    deliver(&mut rt, WsEventType::McpInstallRequest, request(json!({})));
    assert!(present(&rt, "mcp-install-card-inst-1"), "the card shows");
    assert!(
        !present(&rt, "composer-chat-chat-1-tray"),
        "the card takes the composer's place"
    );
    assert!(
        !present(&rt, "mcp-install-approve-inst-1"),
        "nothing is reviewed yet"
    );

    tap(&mut rt, "mcp-install-review-inst-1");
    let sent = answers(&rt.state);
    assert_eq!(sent.len(), 1, "the preview needs only the plain answers");
    let preview = &sent[0].1;
    assert_eq!(preview["decision"], "preview");
    assert_eq!(preview["requestId"], "inst-1");
    assert_eq!(preview["sessionId"], "chat-1");
    assert_eq!(preview["inputs"], json!({ "region": "us" }));
    assert!(
        preview.get("secretValues").is_none(),
        "secrets stay in the card: {preview}"
    );

    // The host planned the launch: the card asks for consent.
    let planned = request(
        json!({ "consent": { "warnings": [] }, "planId": "plan-1", "launchDigest": "sha-1" }),
    );
    deliver(&mut rt, WsEventType::McpInstallRequest, planned);
    assert!(
        present(&rt, "mcp-install-approve-inst-1"),
        "the reviewed launch can install"
    );
    tap(&mut rt, "mcp-install-approve-inst-1");
    assert_eq!(answers(&rt.state).len(), 1, "a blank secret blocks Install");
    assert!(
        rt.state.chat.mcp_cards["inst-1"]
            .errors
            .contains_key("token")
    );

    rt.update_if(|s, _| {
        s.form_edit(&FormKey::Card("inst-1".into()), "token")
            .replace_text("abc");
        s.form_typed(&FormKey::Card("inst-1".into()), "token");
        true
    });
    rt.frame(0.2);
    tap(&mut rt, "mcp-install-approve-inst-1");
    let sent = answers(&rt.state);
    let approve = &sent.last().expect("an approval").1;
    assert_eq!(approve["decision"], "approve");
    assert_eq!(approve["secretValues"], json!({ "token": "abc" }));
    assert_eq!(approve["planId"], "plan-1");
    assert_eq!(approve["launchDigest"], "sha-1");

    // A changed answer must be reviewed again.
    rt.update_if(|s, _| {
        s.form_edit(&FormKey::Card("inst-1".into()), "region")
            .replace_text("eu");
        true
    });
    rt.frame(0.3);
    assert!(rt.state.chat.acp.pending_mcp_installs["inst-1"]["saving"] == json!(true));
}

#[test]
fn a_changed_answer_after_the_review_asks_for_another_review() {
    let mut rt = chat();
    deliver(
        &mut rt,
        WsEventType::McpInstallRequest,
        request(
            json!({ "consent": { "warnings": [] }, "planId": "plan-1", "launchDigest": "sha-1" }),
        ),
    );
    assert!(present(&rt, "mcp-install-approve-inst-1"));
    rt.update_if(|s, _| {
        s.form_edit(&FormKey::Card("inst-1".into()), "region")
            .replace_text("eu");
        true
    });
    rt.frame(0.2);
    assert!(
        present(&rt, "mcp-install-review-inst-1"),
        "Review command is back"
    );
    assert!(!present(&rt, "mcp-install-approve-inst-1"));
}

#[test]
fn the_outcome_shows_until_dismissed() {
    let mut rt = chat();
    deliver(&mut rt, WsEventType::McpInstallRequest, request(json!({})));
    deliver(
        &mut rt,
        WsEventType::McpInstallResolved,
        json!({ "requestId": "inst-1", "outcome": "installed", "name": "weather", "nextSteps": [] }),
    );
    assert!(present(&rt, "mcp-install-result"));
    tap(&mut rt, "mcp-install-dismiss-inst-1");
    assert!(!present(&rt, "mcp-install-card-inst-1"));
    assert!(
        present(&rt, "composer-chat-chat-1-tray"),
        "the composer is back"
    );
}

#[test]
fn a_declined_request_goes_and_a_refused_answer_says_so() {
    let mut rt = chat();
    deliver(&mut rt, WsEventType::McpInstallRequest, request(json!({})));
    tap(&mut rt, "mcp-install-decline-inst-1");
    let (call, decline) = answers(&rt.state).pop().expect("a decline");
    assert_eq!(decline["decision"], "decline");
    rt.update_if(|s, _| {
        let error = WsError {
            code: "closed".into(),
            message: "socket closed".into(),
            details: None,
        };
        s.apply(Output::Reply {
            call,
            result: Err(error),
        });
        true
    });
    rt.frame(0.2);
    let toasts: Vec<String> = rt
        .state
        .toasts
        .visible()
        .iter()
        .map(|t| t.title.clone())
        .collect();
    assert!(
        toasts
            .iter()
            .any(|m| m == "Could not send your decision. Try again."),
        "{toasts:?}"
    );
    deliver(
        &mut rt,
        WsEventType::McpInstallResolved,
        json!({ "requestId": "inst-1", "outcome": "declined" }),
    );
    assert!(!present(&rt, "mcp-install-card-inst-1"));
}

#[test]
fn a_request_raised_while_away_shows_on_resubscribe() {
    let mut rt = chat();
    rt.update_if(|s, _| {
        s.apply(Output::Subscribed(SessionSubscribeReply {
            session_id: "chat-1".into(),
            replayed: 0,
            log_epoch: "e".into(),
            head_seq: 0,
            pending_permissions: None,
            pending_questions: None,
            pending_elicitations: None,
            pending_mcp_installs: Some(vec![
                request(json!({})),
                request(json!({ "requestId": "other", "sessionId": "chat-2" })),
            ]),
            comu_state: None,
        }));
        true
    });
    rt.frame(0.2);
    assert!(present(&rt, "mcp-install-card-inst-1"));
    assert!(
        !rt.state.chat.acp.pending_mcp_installs.contains_key("other"),
        "another chat's request stays out"
    );
}
