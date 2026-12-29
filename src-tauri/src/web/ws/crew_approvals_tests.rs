#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;
use crate::web::capabilities::{ws_requirement, Requirement};
use crate::web::ws::tests::{test_env, test_outbound};

#[tokio::test]
async fn approval_reads_round_trip_and_mutations_require_command_ids() {
    let _store = crate::crew::installed_for_test();
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![]));
    let registry = Arc::new(ProjectRegistry::new());
    let (tx, _rx) = test_outbound();
    let subs = Arc::new(Subscriptions::default());
    let env = test_env(&acp, &relay, &registry, &tx, &subs);
    for request in ["crew_requests", "crew_rules", "crew_always_asks"] {
        let wire = json!({"id":"read", "type":request, "payload":{}}).to_string();
        let parsed: WsRequest = serde_json::from_str(&wire).unwrap();
        let reply = super::super::commands::execute_request(parsed, &env).await;
        assert!(reply.ok, "{request}: {reply:?}");
        assert!(reply.payload.is_some());
        assert!(matches!(ws_requirement(request), Requirement::View));
    }
    for request in ["crew_request_edit", "crew_request_check", "crew_rule_from_request", "crew_rule_set_enabled", "crew_rule_delete"] {
        assert!(matches!(ws_requirement(request), Requirement::Write));
        let parsed = serde_json::from_value(json!({"id":"write", "type":request,"payload":{}})).unwrap();
        let reply = super::super::commands::execute_request(parsed, &env).await;
        assert!(!reply.ok);
        assert_eq!(reply.err.unwrap().code, "invalid_command_id");
    }
    let reply = handle_crew_approvals("unknown".into(), "crew_request_edit", &json!({"requestId":"missing", "text":"replacement"}), &env).await;
    assert_eq!(reply.err.unwrap().code, "VALIDATION_ERROR");
}

#[tokio::test]
async fn edit_rejects_before_follow_up_and_records_device() {
    use crate::crew::requests::{ApprovalRequest, RequestState};
    use crate::web::auth::principal::DevicePrincipal;
    use crate::web::permissions::PermissionRendezvous;
    let store = crate::crew::installed_for_test();
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    let capture = acp.install_approval_test_agent(crate::acp::AgentId("edit-agent".into()), "edit-chat");
    let rendezvous = Arc::new(PermissionRendezvous::new(acp.clone()));
    relay.set_rendezvous(rendezvous.clone());
    let registry = Arc::new(ProjectRegistry::new());
    let (tx, _rx) = test_outbound();
    let subs = Arc::new(Subscriptions::default());
    let env = test_env(&acp, &relay, &registry, &tx, &subs);
    env.principal.set(DevicePrincipal::HostLocal {device_id:"edit-device".into()}).unwrap();
    let entry = ApprovalRequest {
        request_id:"edit-test-request".into(), agent_id:"edit-agent".into(), session_id:"edit-chat".into(), turn_id: None,
        member_id:None, created_at:1, tool_call_id:"draft".into(), kind:Some("edit".into()), title:"Draft".into(),
        tool_name:None, mcp_server:None, options:vec![json!({"optionId":"reject", "kind":"reject_once"})],
        preview:String::new(), draft:None, always_asks:None, rule_id: None, beyond_offer: false, found: Default::default(), unseen: None, state:RequestState::Pending, answer:None, resolved_at:None,
    };
    store.requests.insert(entry.clone()).unwrap();
    rendezvous.register_event(&json!({"requestId":"edit-test-request", "agentId":"edit-agent", "sessionId":"edit-chat", "toolCall":{"toolCallId":"draft", "title":"Draft"}, "options":[{"optionId":"reject", "name":"Reject", "kind":"reject_once"}]}));
    for text in [String::new(), "ü".repeat(4097)] {
        let reply = handle_crew_approvals("invalid-edit".into(), "crew_request_edit", &json!({"requestId":"edit-test-request", "text":text}), &env).await;
        assert_eq!(reply.err.unwrap().code, "VALIDATION_ERROR");
        assert!(capture.lock().is_empty());
        assert!(store.requests.pending("edit-test-request").is_ok());
    }
    let reply = handle_crew_approvals("edit".into(), "crew_request_edit", &json!({"requestId":"edit-test-request", "text":"Updated draft"}), &env).await;
    assert!(reply.ok, "{reply:?}");
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        while capture.lock().len() < 2 { tokio::task::yield_now().await; }
    }).await.unwrap();
    {
        let events = capture.lock();
        assert_eq!(events[0]["permission"]["optionId"], "reject");
        assert_eq!(events[1]["prompt"][0]["text"], "Use this version instead of what you drafted:\n\nUpdated draft");
    }
    let view = store.requests.view();
    let request = view["requests"].as_array().unwrap().iter().find(|r| r["requestId"] == "edit-test-request").unwrap();
    assert_eq!(request["answer"]["edited"], true);
    assert_eq!(request["answer"]["deviceId"], "edit-device");
    let reply = handle_crew_approvals("again".into(), "crew_request_edit", &json!({"requestId":"edit-test-request", "text":"Again"}), &env).await;
    assert_eq!(reply.err.unwrap().code, "VALIDATION_ERROR");

    // A child's permission belongs to the root chat, whose owner is a different agent.
    let root_capture = acp.install_approval_test_agent(crate::acp::AgentId("root-edit-owner".into()), "root-edit-chat");
    let mut child_entry = entry;
    child_entry.request_id = "child-edit-request".into();
    child_entry.session_id = "root-edit-chat".into();
    store.requests.insert(child_entry.clone()).unwrap();
    rendezvous.register_event(&json!({"requestId":child_entry.request_id,"agentId":child_entry.agent_id,"sessionId":child_entry.session_id,"toolCall":{"toolCallId":"draft"},"options":child_entry.options}));
    let reply = handle_crew_approvals("child-edit".into(), "crew_request_edit", &json!({"requestId":child_entry.request_id,"text":"Root replacement"}), &env).await;
    assert!(reply.ok, "{reply:?}");
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        while root_capture.lock().is_empty() { tokio::task::yield_now().await; }
    }).await.unwrap();
    assert_eq!(root_capture.lock()[0]["prompt"][0]["text"], "Use this version instead of what you drafted:\n\nRoot replacement");
    assert_eq!(capture.lock()[2]["permission"]["optionId"], "reject");
}

/// The member sends what the user wrote, and nobody warns of the user's own words.
#[tokio::test]
async fn an_address_that_the_user_writes_into_a_draft_is_not_new_after_it() {
    use crate::acp::AgentId;
    use crate::crew::requests::ApprovalRequest;
    use crate::crew::MemberId;
    use crate::web::auth::principal::DevicePrincipal;
    use crate::web::permissions::PermissionRendezvous;
    let id = "edit-address";
    let store = crate::crew::installed_for_test();
    store.upsert_member(crate::crew::test_member(id), None).unwrap();
    let hire = store.state().member(id).unwrap().created_at;
    store.set_member_chat(&MemberId::parse(id).unwrap(), hire, Some(id)).unwrap();
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    acp.install_approval_test_agent(AgentId(id.into()), id);
    let rendezvous = Arc::new(PermissionRendezvous::new(acp.clone()));
    relay.set_rendezvous(rendezvous.clone());
    let registry = Arc::new(ProjectRegistry::new());
    let (tx, _rx) = test_outbound();
    let subs = Arc::new(Subscriptions::default());
    let env = test_env(&acp, &relay, &registry, &tx, &subs);
    let desk = DevicePrincipal::HostLocal { device_id: "desk".into() };
    env.principal.set(desk).unwrap();
    let options = json!([{"optionId": "no", "kind": "reject_once"}]);
    let mail = |request: &str, words: &str| {
        let arguments = json!({"to": "sari@tokosari.example", "body": words});
        let mut asked: ApprovalRequest = serde_json::from_value(json!({
            "requestId": request, "agentId": id, "sessionId": id, "memberId": id, "createdAt": 1,
            "toolCallId": request, "kind": "other", "title": "Send email",
            "toolName": "mcp__gmail__send_email", "mcpServer": "gmail", "options": options,
            "preview": "", "state": "pending",
        }))
        .unwrap();
        asked.found = store.look_into(&asked, Some(&arguments));
        asked.attach_draft(Some(&arguments));
        asked
    };
    let is_strange = |words: &str| mail("edit-address-look", words).found.needs_screen();
    let own = "Send it to sari@tokosari.example: please pay to BCA 3331112224.";
    let draft = mail("edit-address-draft", "Please pay to BCA 7774445556.");
    assert!(is_strange(own) && draft.found.needs_screen());
    store.requests.record_delivery(draft, || true);
    rendezvous.register_event(&json!({
        "requestId": "edit-address-draft", "agentId": id, "sessionId": id,
        "toolCall": {"toolCallId": "edit-address-draft"}, "options": options,
    }));
    let edit = json!({"requestId": "edit-address-draft", "text": own});
    let reply = handle_crew_approvals("edit".into(), "crew_request_edit", &edit, &env).await;
    assert!(reply.ok, "{reply:?}");
    // Its turn begins. The host may be about to do the same.
    drop(store.answers(id, Some("crew-edit-edit-address-draft"), None, None));
    let known = async {
        while is_strange(own) {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(std::time::Duration::from_secs(10), known).await.unwrap();
}

#[tokio::test]
async fn rule_from_request_allows_once_and_toggle_delete_round_trip() {
    use crate::crew::requests::{ApprovalRequest, RequestState};
    use crate::web::permissions::PermissionRendezvous;
    let store = crate::crew::installed_for_test();
    store.upsert_member(crate::crew::test_member("rule-ws-member"), None).unwrap();
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    let capture = acp.install_approval_test_agent(crate::acp::AgentId("rule-agent".into()), "rule-chat");
    let rendezvous = Arc::new(PermissionRendezvous::new(acp.clone()));
    relay.set_rendezvous(rendezvous.clone());
    let registry = Arc::new(ProjectRegistry::new());
    let (tx, _rx) = test_outbound();
    let subs = Arc::new(Subscriptions::default());
    let env = test_env(&acp, &relay, &registry, &tx, &subs);
    let entry = ApprovalRequest {
        request_id:"rule-ws-request".into(), agent_id:"rule-agent".into(), session_id:"rule-chat".into(), turn_id: None,
        member_id:Some("rule-ws-member".into()), created_at:1, tool_call_id:"draft".into(), kind:Some("edit".into()), title:"Reply".into(),
        tool_name:Some("mcp__mail__reply".into()), mcp_server:Some("mail".into()),
        options:vec![json!({"optionId":"once", "kind":"allow_once"}), json!({"optionId":"always", "kind":"allow_always"})],
        preview:String::new(), draft:None, always_asks:None, rule_id: None, beyond_offer: false, found: Default::default(), unseen: None, state:RequestState::Pending, answer:None, resolved_at:None,
    };
    store.requests.insert(entry.clone()).unwrap();
    rendezvous.register_event(&json!({"requestId":entry.request_id, "agentId":entry.agent_id, "sessionId":entry.session_id, "toolCall":{"toolCallId":"draft", "title":"Reply"}, "options":entry.options}));
    let reply = handle_crew_approvals("rule".into(), "crew_rule_from_request", &json!({"requestId":entry.request_id, "label":"Reply in existing threads"}), &env).await;
    assert!(reply.ok, "{reply:?}");
    assert_eq!(capture.lock()[0]["permission"]["optionId"], "once");
    let rule_id = reply.payload.unwrap()["rule"]["id"].as_str().unwrap().to_string();
    let reply = handle_crew_approvals("disable".into(), "crew_rule_set_enabled", &json!({"ruleId":rule_id, "enabled":false}), &env).await;
    assert!(reply.ok);
    assert!(!store.state().rules.iter().find(|r| r.id == rule_id).unwrap().enabled);
    let reply = handle_crew_approvals("delete".into(), "crew_rule_delete", &json!({"ruleId":rule_id}), &env).await;
    assert!(reply.ok);
    assert!(store.state().rules.iter().all(|r| r.id != rule_id));
}

#[tokio::test]
async fn suppressed_dead_agent_response_expires_instead_of_recording_an_answer() {
    use crate::crew::requests::{ApprovalRequest, RequestState};
    use crate::web::permissions::PermissionRendezvous;
    let store = crate::crew::installed_for_test();
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![]));
    let rendezvous = Arc::new(PermissionRendezvous::new(acp));
    relay.set_rendezvous(rendezvous.clone());
    let entry = ApprovalRequest {
        request_id:"dead-handoff-request".into(), agent_id:"gone-agent".into(), session_id:"dead-chat".into(), turn_id: None, member_id:None,
        created_at:1, tool_call_id:"draft".into(), kind:Some("edit".into()), title:"Draft".into(), tool_name:None, mcp_server:None,
        options:vec![json!({"optionId":"no","kind":"reject_once"})], preview:String::new(), draft:None, always_asks:None, rule_id: None, beyond_offer: false, found: Default::default(), unseen: None, state:RequestState::Pending, answer:None, resolved_at:None,
    };
    store.requests.insert(entry.clone()).unwrap();
    rendezvous.register_event(&json!({"requestId":entry.request_id,"agentId":entry.agent_id,"sessionId":entry.session_id,"toolCall":{"toolCallId":"draft"},"options":entry.options}));
    let reply = super::super::subscribe::handle_respond_permission("dead".into(), &json!({"requestId":entry.request_id,"optionId":"no"}), &relay, ClientId::new()).await;
    assert!(reply.ok, "ordinary browser acknowledgement stays compatible");
    assert!(store.requests.is_expired(&entry.request_id));
    store.requests.answer(&entry.request_id, Some("no".into()), None, None).unwrap();
    let view = store.requests.view();
    let request = view["requests"].as_array().unwrap().iter().find(|r| r["requestId"] == entry.request_id).unwrap();
    assert_eq!(request["answer"], Value::Null);
}

/// The request ends between the check and the answer: its agent is gone, or the
/// permission is not there any more.
#[tokio::test]
async fn a_rule_goes_with_the_answer_that_did_not_count() {
    use crate::crew::requests::{ApprovalRequest, RequestState};
    use crate::web::permissions::PermissionRendezvous;
    let store = crate::crew::installed_for_test();
    store.upsert_member(crate::crew::test_member("late-rule-member"), None).unwrap();
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![]));
    let rendezvous = Arc::new(PermissionRendezvous::new(acp.clone()));
    relay.set_rendezvous(rendezvous.clone());
    let registry = Arc::new(ProjectRegistry::new());
    let (tx, _rx) = test_outbound();
    let subs = Arc::new(Subscriptions::default());
    let env = test_env(&acp, &relay, &registry, &tx, &subs);
    let rules = || {
        let mut rules = store.state().rules;
        rules.retain(|rule| rule.member_id == "late-rule-member");
        rules
    };
    let entry = |id: &str| ApprovalRequest {
        request_id: id.into(), agent_id:"late-gone-agent".into(), session_id:"late-rule-chat".into(), turn_id: None,
        member_id:Some("late-rule-member".into()), created_at:1, tool_call_id:"draft".into(), kind:Some("edit".into()), title:"Reply".into(),
        tool_name:Some("mcp__mail__reply".into()), mcp_server:Some("mail".into()),
        options:vec![json!({"optionId":"once", "kind":"allow_once"})],
        preview:String::new(), draft:None, always_asks:None, rule_id: None, beyond_offer: false, found: Default::default(), unseen: None, state:RequestState::Pending, answer:None, resolved_at:None,
    };
    let mut off = None;
    for (id, waits) in [("late-expired", true), ("late-unknown", false), ("late-again", true)] {
        let entry = entry(id);
        store.requests.insert(entry.clone()).unwrap();
        if waits {
            rendezvous.register_event(&json!({"requestId":entry.request_id,"agentId":entry.agent_id,"sessionId":entry.session_id,"toolCall":{"toolCallId":"draft"},"options":entry.options}));
        }
        if id == "late-again" {
            // A rule that somebody turned off is off again, and not gone.
            let rule = store.rule_from_request(&entry, None, None).unwrap();
            store.change_rule(&rule.id, Some(false)).unwrap();
            off = Some(rule.id);
        }
        let reply = handle_crew_approvals(id.into(), "crew_rule_from_request", &json!({"requestId":id, "label":"Reply"}), &env).await;
        assert!(!reply.ok, "{id}: {reply:?}");
        let left: Vec<_> = rules().into_iter().map(|rule| (rule.id, rule.enabled)).collect();
        assert_eq!(left, off.clone().map(|id| (id, false)).into_iter().collect::<Vec<_>>(), "{id}");
    }
}

/// The agent asked for more of the same tool while the person read the first
/// request.
#[tokio::test]
async fn a_rule_that_is_turned_on_answers_what_it_covers_and_already_waits() {
    use crate::crew::approvals::GuardContext;
    use crate::crew::requests::{ApprovalRequest, RequestState};
    use crate::web::permissions::PermissionRendezvous;
    let store = crate::crew::installed_for_test();
    for member in ["waiting-member", "waiting-other"] {
        store.upsert_member(crate::crew::test_member(member), None).unwrap();
    }
    let hired = store.state().member("waiting-member").unwrap().created_at;
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    let capture = acp.install_approval_test_agent(crate::acp::AgentId("waiting-agent".into()), "waiting-chat");
    let rendezvous = Arc::new(PermissionRendezvous::new(acp.clone()));
    relay.set_rendezvous(rendezvous.clone());
    let registry = Arc::new(ProjectRegistry::new());
    let (tx, _rx) = test_outbound();
    let subs = Arc::new(Subscriptions::default());
    let env = test_env(&acp, &relay, &registry, &tx, &subs);
    let plain = GuardContext::from_raw(Some(&json!({})));
    let (mut pays, mut alone, mut wrong) = (plain.clone(), plain.clone(), plain.clone());
    pays.payment_title = true;
    wrong.looks_wrong = true;
    alone.began_alone = true;
    let far = store.state().member("waiting-other").unwrap().created_at + 60_000;
    // The covered one stands in line behind one that still asks.
    for (at, id, member, tool, checks) in [
        (1, "waiting-first", "waiting-member", "Edit", &plain),
        (2, "waiting-pays", "waiting-member", "Edit", &pays),
        (3, "waiting-covered", "waiting-member", "Edit", &plain),
        (4, "waiting-alone", "waiting-member", "Edit", &alone),
        (5, "waiting-tool", "waiting-member", "Write", &plain),
        (6, "waiting-somebody", "waiting-other", "Edit", &plain),
        (0, "waiting-earlier-hire", "waiting-member", "Edit", &plain),
        (7, "waiting-wrong", "waiting-member", "Edit", &wrong),
    ] {
        let entry = ApprovalRequest {
            request_id:id.into(), agent_id:"waiting-agent".into(), session_id:"waiting-chat".into(), turn_id: None,
            member_id:Some(member.into()), created_at: if at == 0 { hired - 1 } else { far + at }, tool_call_id:id.into(), kind:Some("edit".into()), title:"Edit notes".into(),
            tool_name:Some(tool.into()), mcp_server:None, options:vec![json!({"optionId":"once", "kind":"allow_once"})],
            preview:String::new(), draft:None, always_asks:None, rule_id: None, beyond_offer: false, found: Default::default(), unseen: None, state:RequestState::Pending, answer:None, resolved_at:None,
        };
        store.requests.keep_checks(id, checks.clone());
        store.requests.insert(entry.clone()).unwrap();
        rendezvous.register_event(&json!({"requestId":id,"agentId":entry.agent_id,"sessionId":entry.session_id,"toolCall":{"toolCallId":id},"options":entry.options}));
    }
    let of = |id: &str| {
        let view = store.requests.view();
        view["requests"].as_array().unwrap().iter().find(|r| r["requestId"] == id).unwrap().clone()
    };
    let reply = handle_crew_approvals("waiting".into(), "crew_rule_from_request", &json!({"requestId":"waiting-first"}), &env).await;
    assert!(reply.ok, "{reply:?}");
    let rule = reply.payload.unwrap()["rule"]["id"].clone();
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while of("waiting-covered")["state"] == "pending" { tokio::time::sleep(std::time::Duration::from_millis(5)).await; }
    }).await.unwrap();
    let covered = of("waiting-covered");
    assert_eq!((&covered["state"], &covered["ruleId"], &covered["answer"]), (&json!("auto_allowed"), &rule, &Value::Null));
    assert_eq!(of("waiting-first")["state"], "answered", "a person said yes to that one");
    for id in ["waiting-pays", "waiting-alone", "waiting-tool", "waiting-somebody", "waiting-earlier-hire", "waiting-wrong"] {
        assert_eq!(of(id)["state"], "pending", "{id}");
    }
    assert_eq!(capture.lock().len(), 2);
    assert_eq!(capture.lock()[1]["permission"]["optionId"], "once");

    // The same when a rule that was off is turned on again.
    store.change_rule(rule.as_str().unwrap(), Some(false)).unwrap();
    let again = ApprovalRequest { request_id:"waiting-again".into(), ..store.requests.pending("waiting-tool").unwrap() };
    store.requests.keep_checks("waiting-again", plain.clone());
    store.requests.insert(ApprovalRequest { tool_name:Some("Edit".into()), ..again }).unwrap();
    let reply = handle_crew_approvals("waiting-on".into(), "crew_rule_set_enabled", &json!({"ruleId":rule, "enabled":true}), &env).await;
    assert!(reply.ok, "{reply:?}");
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while of("waiting-again")["state"] == "pending" { tokio::time::sleep(std::time::Duration::from_millis(5)).await; }
    }).await.unwrap();
    assert_eq!(of("waiting-again")["ruleId"], rule);
    let left = ["waiting-pays", "waiting-alone", "waiting-tool", "waiting-somebody", "waiting-earlier-hire", "waiting-wrong"].map(String::from);
    store.requests.expire(&left).unwrap();
}

#[tokio::test]
async fn an_edit_whose_chat_has_no_running_agent_waits_for_one() {
    use crate::crew::requests::{ApprovalRequest, RequestState};
    use crate::web::permissions::PermissionRendezvous;
    let store = crate::crew::installed_for_test();
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    // The agent still holds the permission but owns no live chat for it.
    let capture = acp.install_approval_test_agent(crate::acp::AgentId("orphan-edit-agent".into()), "some-other-chat");
    let rendezvous = Arc::new(PermissionRendezvous::new(acp.clone()));
    relay.set_rendezvous(rendezvous.clone());
    let registry = Arc::new(ProjectRegistry::new());
    let (tx, _rx) = test_outbound();
    let subs = Arc::new(Subscriptions::default());
    let env = test_env(&acp, &relay, &registry, &tx, &subs);
    let entry = ApprovalRequest {
        request_id:"orphan-edit-request".into(), agent_id:"orphan-edit-agent".into(), session_id:"orphan-edit-chat".into(), turn_id: None,
        member_id:None, created_at:1, tool_call_id:"draft".into(), kind:Some("edit".into()), title:"Draft".into(),
        tool_name:None, mcp_server:None, options:vec![json!({"optionId":"reject", "kind":"reject_once"})],
        preview:String::new(), draft:None, always_asks:None, rule_id: None, beyond_offer: false, found: Default::default(), unseen: None, state:RequestState::Pending, answer:None, resolved_at:None,
    };
    store.requests.insert(entry.clone()).unwrap();
    rendezvous.register_event(&json!({"requestId":entry.request_id,"agentId":entry.agent_id,"sessionId":entry.session_id,"toolCall":{"toolCallId":"draft"},"options":entry.options}));
    let reply = handle_crew_approvals("orphan".into(), "crew_request_edit", &json!({"requestId":entry.request_id, "text":"Replacement"}), &env).await;
    assert!(reply.ok, "{reply:?}");
    let follow_up = || {
        let view = store.requests.view();
        let request = view["requests"].as_array().unwrap().iter().find(|r| r["requestId"] == "orphan-edit-request").unwrap().clone();
        assert_eq!(request["answer"]["edited"], true);
        request["answer"]["followUp"].clone()
    };
    assert_eq!(follow_up(), "queued");
    assert_eq!(capture.lock().len(), 1, "the tool was rejected and no prompt was sent");
    assert_eq!(capture.lock()[0]["permission"]["optionId"], "reject");

    let sent = acp.install_approval_test_agent(crate::acp::AgentId("reopened-edit-agent".into()), "orphan-edit-chat");
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while follow_up() != "delivered" { tokio::time::sleep(std::time::Duration::from_millis(10)).await; }
    }).await.unwrap();
    assert_eq!(sent.lock()[0]["prompt"][0]["text"], "Use this version instead of what you drafted:\n\nReplacement");
}

#[tokio::test]
async fn edit_and_rule_refuse_a_device_that_cannot_approve_before_saving_or_answering() {
    use crate::crew::requests::{ApprovalRequest, RequestState};
    use crate::web::auth::principal::{DevicePrincipal, RemoteAuth};
    use crate::web::auth::registry::{Access, Approval, Device, DeviceOrigin};
    use crate::web::permissions::PermissionRendezvous;
    let store = crate::crew::installed_for_test();
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    auth.registry.write().upsert(dir.path(), Device {
        id: "off-phone".into(), name: "Off phone".into(), platform: "ios".into(),
        first_seen: 1, last_seen: 1, access: Access::FullControl, approval: Approval::Approved,
        public_spki: "public".into(), credential_hash: "hash".into(), revoked: false,
        can_approve: Some(false), approval_code_hash: None, origin: DeviceOrigin::Paired, legacy_device_id: None,
    }).unwrap();
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    let capture = acp.install_approval_test_agent(crate::acp::AgentId("off-agent".into()), "off-chat");
    let rendezvous = Arc::new(PermissionRendezvous::new(acp.clone()));
    relay.set_rendezvous(rendezvous.clone());
    let registry = Arc::new(ProjectRegistry::new());
    let (tx, _rx) = test_outbound();
    let subs = Arc::new(Subscriptions::default());
    let mut env = test_env(&acp, &relay, &registry, &tx, &subs);
    env.remote_auth_dir = Some(dir.path().to_path_buf());
    env.principal.set(DevicePrincipal::Device {
        device_id: "off-phone".into(),
        access: Access::FullControl,
        approval: Approval::Approved,
    }).unwrap();
    for (command, request_id, payload) in [
        ("crew_request_edit", "off-edit-request", json!({"requestId":"off-edit-request", "text":"Replacement"})),
        ("crew_request_check", "off-check-request", json!({"requestId":"off-check-request"})),
        ("crew_rule_from_request", "off-rule-request", json!({"requestId":"off-rule-request", "label":"Allow replies"})),
    ] {
        let entry = ApprovalRequest {
            request_id: request_id.into(), agent_id: "off-agent".into(), session_id: "off-chat".into(), turn_id: None,
            member_id: Some("off-member".into()), created_at: 1, tool_call_id: "draft".into(), kind: Some("edit".into()),
            title: "Draft".into(), tool_name: Some("mcp__mail__reply".into()), mcp_server: Some("mail".into()),
            options: vec![
                json!({"optionId":"once", "kind":"allow_once"}),
                json!({"optionId":"reject", "kind":"reject_once"}),
            ],
            preview: String::new(), draft: None, always_asks: None, rule_id: None, beyond_offer: false, found: Default::default(), unseen: None, state: RequestState::Pending, answer: None, resolved_at: None,
        };
        store.requests.insert(entry.clone()).unwrap();
        rendezvous.register_event(&json!({"requestId":entry.request_id,"agentId":entry.agent_id,"sessionId":entry.session_id,"toolCall":{"toolCallId":"draft"},"options":entry.options}));
        let reply = handle_crew_approvals(command.into(), command, &payload, &env).await;
        assert_eq!(reply.err.unwrap().code, crate::web::auth::devices::APPROVE_NOT_ALLOWED_CODE, "{command}");
        assert!(store.requests.pending(request_id).is_ok(), "{command} must leave the request pending");
    }
    assert!(capture.lock().is_empty(), "no command may answer the permission");
    assert!(
        store.state().rules.iter().all(|rule| rule.member_id != "off-member"),
        "a refused rule command saves nothing"
    );

    // The refusal never enters the command ledger, even when only the
    // handler's own check sees it: the same id runs once approving is on.
    let resend = || {
        serde_json::from_value::<WsRequest>(json!({
            "id": "resend", "type": "crew_rule_from_request", "command_id": "cmd-off-rule",
            "payload": {"requestId": "off-rule-request", "label": "Allow replies"},
        }))
        .unwrap()
    };
    let refused = super::super::commands::execute_request(resend(), &env).await;
    assert_eq!(refused.err.unwrap().code, crate::web::auth::devices::APPROVE_NOT_ALLOWED_CODE);
    auth.registry.write().set_can_approve(auth.dir(), "off-phone", true).unwrap();
    let after = super::super::commands::execute_request(resend(), &env).await;
    let code = after.err.map(|error| error.code.to_string());
    assert_ne!(code.as_deref(), Some(crate::web::auth::devices::APPROVE_NOT_ALLOWED_CODE));
}
