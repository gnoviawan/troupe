use client::ws::{Command, Output};
use model::settings::mcp::KEY;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{SessionSubscribeReply, WsError, WsEvent, WsEventType, WsRequestType};

use crate::State;
use crate::mcp_install_view::FormKey;
use crate::tests::{present, tap};

fn chat() -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    let mut rt = Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update_if(|s, _| {
        s.install_new_chat("chat-1", "agent-1");
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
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
    request.as_object_mut().expect("an object").extend(extra.as_object().cloned().unwrap_or_default());
    request
}

fn deliver(rt: &mut Runtime<State>, kind: WsEventType, payload: Value) {
    rt.update_if(|s, _| {
        s.apply(Output::Event(WsEvent { sid: Some("chat-1".into()), seq: 0, kind, payload: payload.clone() }));
        true
    });
    rt.frame(0.1);
    rt.frame(0.15);
}

fn answers(s: &State) -> Vec<(u64, Value)> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { call, kind: WsRequestType::AnswerMcpInstall, payload, .. } => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn the_card_takes_the_composers_place_and_reviews_then_installs() {
    let mut rt = chat();
    deliver(&mut rt, WsEventType::McpInstallRequest, request(json!({})));
    assert!(present(&rt, "mcp-install-card-inst-1"), "the card shows");
    assert!(!present(&rt, "composer-chat-chat-1-tray"), "the card takes the composer's place");
    assert!(!present(&rt, "mcp-install-approve-inst-1"), "nothing is reviewed yet");

    tap(&mut rt, "mcp-install-review-inst-1");
    let sent = answers(&rt.state);
    assert_eq!(sent.len(), 1, "the preview needs only the plain answers");
    let preview = &sent[0].1;
    assert_eq!(preview["decision"], "preview");
    assert_eq!(preview["requestId"], "inst-1");
    assert_eq!(preview["sessionId"], "chat-1");
    assert_eq!(preview["inputs"], json!({ "region": "us" }));
    assert!(preview.get("secretValues").is_none(), "secrets stay in the card: {preview}");

    // The host planned the launch: the card asks for consent.
    let planned = request(json!({ "consent": { "warnings": [] }, "planId": "plan-1", "launchDigest": "sha-1" }));
    deliver(&mut rt, WsEventType::McpInstallRequest, planned);
    assert!(present(&rt, "mcp-install-approve-inst-1"), "the reviewed launch can install");
    tap(&mut rt, "mcp-install-approve-inst-1");
    assert_eq!(answers(&rt.state).len(), 1, "a blank secret blocks Install");
    assert!(rt.state.session.chat.mcp_cards["inst-1"].errors.contains_key("token"));

    rt.update_if(|s, _| {
        s.form_edit(&FormKey::Card("inst-1".into()), "token").replace_text("abc");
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
        s.form_edit(&FormKey::Card("inst-1".into()), "region").replace_text("eu");
        true
    });
    rt.frame(0.3);
    assert!(rt.state.session.chat.acp.pending_mcp_installs["inst-1"]["saving"] == json!(true));
}

#[test]
fn the_main_answer_ends_the_action_row_and_a_lone_group_has_no_heading() {
    let mut rt = chat();
    deliver(&mut rt, WsEventType::McpInstallRequest, request(json!({})));
    let rect = |rt: &Runtime<State>, key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} is drawn")).rect;
    let (card, decline, review) = (rect(&rt, "mcp-install-card-inst-1"), rect(&rt, "mcp-install-decline-inst-1"), rect(&rt, "mcp-install-review-inst-1"));
    assert_eq!(review[0] + review[2], card[0] + card[2] - 16.0, "Review stands at the card's right inset");
    assert!(decline[0] + decline[2] < review[0] && decline[0] > card[0] + card[2] / 2.0, "Decline is right before it: {decline:?}");
    let says = |rt: &Runtime<State>, words: &str| rt.elements().iter().any(|e| e.text.as_deref() == Some(words));
    assert!(says(&rt, "Region") && !says(&rt, "Environment"), "one group needs no name");

    let fields = json!({ "fields": [
        { "id": "region", "label": "Region", "target": { "kind": "env" } },
        { "id": "path", "label": "Path", "target": { "kind": "argument" } },
    ] });
    deliver(&mut rt, WsEventType::McpInstallRequest, request(json!({ "form": fields })));
    assert!(says(&rt, "Environment") && says(&rt, "Arguments"), "two groups are told apart");
}

#[test]
fn a_changed_answer_after_the_review_asks_for_another_review() {
    let mut rt = chat();
    deliver(&mut rt, WsEventType::McpInstallRequest, request(json!({ "consent": { "warnings": [] }, "planId": "plan-1", "launchDigest": "sha-1" })));
    assert!(present(&rt, "mcp-install-approve-inst-1"));
    rt.update_if(|s, _| {
        s.form_edit(&FormKey::Card("inst-1".into()), "region").replace_text("eu");
        true
    });
    rt.frame(0.2);
    assert!(present(&rt, "mcp-install-review-inst-1"), "Review command is back");
    assert!(!present(&rt, "mcp-install-approve-inst-1"));
}

#[test]
fn the_outcome_shows_until_dismissed() {
    let mut rt = chat();
    deliver(&mut rt, WsEventType::McpInstallRequest, request(json!({})));
    deliver(&mut rt, WsEventType::McpInstallResolved, json!({ "requestId": "inst-1", "outcome": "installed", "name": "weather", "nextSteps": [] }));
    assert!(present(&rt, "mcp-install-result"));
    tap(&mut rt, "mcp-install-dismiss-inst-1");
    assert!(!present(&rt, "mcp-install-card-inst-1"));
    assert!(present(&rt, "composer-chat-chat-1-tray"), "the composer is back");
}

#[test]
fn a_declined_request_goes_and_a_refused_answer_says_so() {
    let mut rt = chat();
    deliver(&mut rt, WsEventType::McpInstallRequest, request(json!({})));
    tap(&mut rt, "mcp-install-decline-inst-1");
    let (call, decline) = answers(&rt.state).pop().expect("a decline");
    assert_eq!(decline["decision"], "decline");
    rt.update_if(|s, _| {
        let error = WsError { code: "closed".into(), message: "socket closed".into(), details: None };
        s.apply(Output::Reply { call, result: Err(error) });
        true
    });
    rt.frame(0.2);
    let toasts: Vec<String> = rt.state.toasts.visible().iter().map(|t| t.title.clone()).collect();
    assert!(toasts.iter().any(|m| m == "Could not send your decision. Try again."), "{toasts:?}");
    deliver(&mut rt, WsEventType::McpInstallResolved, json!({ "requestId": "inst-1", "outcome": "declined" }));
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
            pending_mcp_installs: Some(vec![request(json!({})), request(json!({ "requestId": "other", "sessionId": "chat-2" }))]),
            pending_consents: None,
            comu_state: None,
        }));
        true
    });
    rt.frame(0.2);
    assert!(present(&rt, "mcp-install-card-inst-1"));
    assert!(!rt.state.session.chat.acp.pending_mcp_installs.contains_key("other"), "another chat's request stays out");
}

fn registry_reads(s: &State) -> Vec<u64> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { call, kind: WsRequestType::StoreRead, payload, .. } if payload["key"] == KEY => Some(*call),
            _ => None,
        })
        .collect()
}

fn posted(rt: &Runtime<State>, path: &str) -> Vec<Value> {
    rt.state.mcp_ui.posted.iter().filter(|(p, _)| p == path).map(|(_, b)| b.clone()).collect()
}

/// The install's own outcome: installed, OAuth, naming the server this client has not listed
/// yet (the host raises this as `McpInstallResolved` after the request).
fn installed_outcome() -> Value {
    json!({ "requestId": "inst-1", "outcome": "installed", "name": "weather", "serverId": "srv-1", "oauth": true })
}

fn installed_server() -> Value {
    json!({ "id": "srv-1", "type": "http", "name": "weather", "url": "https://weather.example.test/mcp", "headers": [], "enabled": true })
}

fn registry_answer(list: Value) -> Value {
    json!({ "value": { "_version": 1, "data": list }, "revision": 2 })
}

#[test]
fn a_sign_in_rereads_the_registry_after_the_read_in_flight_then_connects() {
    let mut rt = chat();
    deliver(&mut rt, WsEventType::McpInstallRequest, request(json!({})));
    deliver(&mut rt, WsEventType::McpInstallResolved, installed_outcome());
    // The installed server is not listed yet and another read is already in flight.
    rt.update_if(|s, _| {
        s.session.chat.acp.mcp_servers.clear();
        s.session.chat.acp.mcp_servers_loaded = true;
        s.session.chat.acp.mcp_read_pending = true;
        true
    });
    let reads = registry_reads(&rt.state).len();
    tap(&mut rt, "mcp-install-sign-in-inst-1");
    assert_eq!(registry_reads(&rt.state).len(), reads, "the ask waits for the read in flight");
    assert!(posted(&rt, "/mcp-servers/oauth/start").is_empty(), "nothing connects yet");
    assert!(rt.state.toasts.visible().is_empty(), "and no 'not found' toast while the re-read runs");

    // The read in flight answers without the server: the re-read it held runs now.
    rt.update_if(|s, _| {
        s.mcp_loaded(model::acp::Effect::LoadMcpServers { reload: false }, Ok(Some(registry_answer(json!([])))));
        true
    });
    rt.frame(0.2);
    assert_eq!(registry_reads(&rt.state).len(), reads + 1, "the re-read runs after the read in flight");
    assert!(posted(&rt, "/mcp-servers/oauth/start").is_empty(), "the sign-in waits for the re-read");

    // The re-read lists the server: the card connects.
    let call = *registry_reads(&rt.state).last().expect("the re-read");
    rt.update_if(move |s, _| {
        s.apply(Output::Reply { call, result: Ok(Some(registry_answer(json!([installed_server()])))) });
        true
    });
    rt.frame(0.2);
    assert_eq!(
        posted(&rt, "/mcp-servers/oauth/start"),
        vec![json!({ "projectId": "p-a", "serverUrl": "https://weather.example.test/mcp" })],
        "the sign-in connects once the registry lists the installed server"
    );
}

#[test]
fn two_sign_ins_waiting_on_one_read_settle_once_each() {
    let mut rt = chat();
    deliver(&mut rt, WsEventType::McpInstallRequest, request(json!({})));
    deliver(&mut rt, WsEventType::McpInstallResolved, installed_outcome());
    deliver(&mut rt, WsEventType::McpInstallRequest, request(json!({ "requestId": "inst-2" })));
    deliver(
        &mut rt,
        WsEventType::McpInstallResolved,
        json!({ "requestId": "inst-2", "outcome": "installed", "name": "weather2", "serverId": "srv-2", "oauth": true }),
    );
    rt.update_if(|s, _| {
        s.session.chat.acp.mcp_servers.clear();
        s.session.chat.acp.mcp_servers_loaded = true;
        s.session.chat.acp.mcp_read_pending = false;
        true
    });
    tap(&mut rt, "mcp-install-sign-in-inst-1");
    // The chat docks one install card, its oldest pending request, as React's `find` over the
    // session's installs does: `inst-2`'s button is not on screen until `inst-1` is dismissed.
    // Raise that second waiting sign-in through the action its button calls, so both cards wait
    // on the one read without the test inventing a button the UI does not render.
    rt.update_if(|s, _| {
        s.mcp_card_sign_in("inst-2");
        true
    });
    assert!(posted(&rt, "/mcp-servers/oauth/start").is_empty(), "both presses wait for the registry");
    assert!(rt.state.toasts.visible().is_empty(), "and neither has said the server is missing");
    // The first card's read answers empty: the re-read the second card queued runs after it and
    // lists the first card's server only.
    let first = *registry_reads(&rt.state).last().expect("the first card reads");
    rt.update_if(move |s, _| {
        s.apply(Output::Reply { call: first, result: Ok(Some(registry_answer(json!([])))) });
        true
    });
    rt.frame(0.2);
    let second = *registry_reads(&rt.state).last().expect("the re-read");
    rt.update_if(move |s, _| {
        s.apply(Output::Reply { call: second, result: Ok(Some(registry_answer(json!([installed_server()])))) });
        true
    });
    rt.frame(0.2);
    // Connecting the first card steps the model and re-enters the card sync: the second card
    // must not be settled a second time by the outer pass.
    assert_eq!(posted(&rt, "/mcp-servers/oauth/start").len(), 1, "the listed server connects once");
    let not_found = rt
        .state
        .toasts
        .visible()
        .iter()
        .filter(|t| t.title == "Could not find the installed server yet. Open Settings to connect.")
        .count();
    assert_eq!(not_found, 1, "the card the list left out says so once");
}

#[test]
fn a_sign_in_that_still_finds_no_server_says_so_after_the_reread() {
    let mut rt = chat();
    deliver(&mut rt, WsEventType::McpInstallRequest, request(json!({})));
    deliver(&mut rt, WsEventType::McpInstallResolved, installed_outcome());
    rt.update_if(|s, _| {
        s.session.chat.acp.mcp_servers.clear();
        s.session.chat.acp.mcp_servers_loaded = true;
        s.session.chat.acp.mcp_read_pending = false;
        true
    });
    tap(&mut rt, "mcp-install-sign-in-inst-1");
    let call = *registry_reads(&rt.state).last().expect("the card reads the registry");
    rt.update_if(move |s, _| {
        s.apply(Output::Reply { call, result: Ok(Some(registry_answer(json!([])))) });
        true
    });
    rt.frame(0.2);
    let toasts: Vec<String> = rt.state.toasts.visible().iter().map(|t| t.title.clone()).collect();
    assert!(
        toasts.contains(&"Could not find the installed server yet. Open Settings to connect.".to_owned()),
        "{toasts:?}"
    );
    assert!(posted(&rt, "/mcp-servers/oauth/start").is_empty(), "nothing connects");
}
