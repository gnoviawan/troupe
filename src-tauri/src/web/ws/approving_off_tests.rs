#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A signed full-control device whose approving is off cannot make approval
//! looser over `/ws`; the same socket with the host-local proof can.

use super::*;
use crate::acp::orchestrator::SubagentApprovals;
use crate::crew::rooms::store::{RoomStore, DB_FILE_NAME};
use crate::crew::rooms::{test_install, RoomsEngine, RoomsSink};
use crate::web::auth::devices::APPROVE_NOT_ALLOWED_CODE;
use crate::web::auth::principal::{DevicePrincipal, RemoteAuth};
use crate::web::auth::registry::{Access, Approval, Device, DeviceOrigin};
use crate::web::ws::commands::execute_request;
use crate::web::ws::dispatch::approve_before_ledger;
use crate::web::ws::tests::{test_env, test_outbound};

struct Phone {
    env: HandlerEnv,
    auth: Arc<RemoteAuth>,
    _dir: tempfile::TempDir,
}

fn device(id: &str, access: Access, can_approve: Option<bool>) -> Device {
    Device {
        id: id.into(),
        name: id.into(),
        platform: "ios".into(),
        first_seen: 1,
        last_seen: 1,
        access,
        approval: Approval::Approved,
        public_spki: format!("public-{id}"),
        credential_hash: format!("hash-{id}"),
        revoked: false,
        can_approve,
        approval_code_hash: None,
        origin: DeviceOrigin::Paired,
        legacy_device_id: None,
    }
}

/// A socket of the full-control device "off-phone", whose approving is off.
fn phone() -> Phone {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    auth.registry
        .write()
        .upsert(dir.path(), device("off-phone", Access::FullControl, Some(false)))
        .unwrap();
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    let registry = Arc::new(ProjectRegistry::new());
    let (tx, _rx) = test_outbound();
    let subs = Arc::new(Subscriptions::default());
    let mut env = test_env(&acp, &relay, &registry, &tx, &subs);
    env.remote_auth_dir = Some(dir.path().to_path_buf());
    env.principal
        .set(DevicePrincipal::Device {
            device_id: "off-phone".into(),
            access: Access::FullControl,
            approval: Approval::Approved,
        })
        .unwrap();
    Phone { env, auth, _dir: dir }
}

fn frame(kind: &str, command: &str, payload: &Value) -> WsRequest {
    serde_json::from_value(json!({
        "id": command, "type": kind, "command_id": command, "payload": payload,
    }))
    .unwrap()
}

async fn send(env: &HandlerEnv, kind: &str, command: &str, payload: Value) -> Option<String> {
    let reply = execute_request(frame(kind, command, &payload), env).await;
    reply.err.map(|error| error.code)
}

/// The groups of the crew, with no work in them, until it is dropped.
fn groups(phone: &Phone) -> test_install::Installed {
    let store = RoomStore::open(&phone.auth.dir().join(DB_FILE_NAME)).unwrap();
    let (acp, relay) = (Arc::clone(&phone.env.acp), Arc::new(WsRelaySink::new()));
    let crew = crate::crew::installed_for_test();
    let engine = RoomsEngine::new(store, crew, acp, relay, RoomsSink::new(), Box::new(|_| None));
    test_install::install(engine)
}

fn refused(code: Option<String>) -> bool {
    code.as_deref() == Some(APPROVE_NOT_ALLOWED_CODE)
}

#[tokio::test]
async fn a_member_can_be_edited_and_made_stricter_but_not_looser() {
    let phone = phone();
    let store = crate::crew::installed_for_test();
    let mut member = crate::crew::test_member("gate-member");
    store.upsert_member(member.clone(), None).unwrap();

    let mut loose = member.clone();
    loose.name = "Renamed too".into();
    loose.approvals = SubagentApprovals::AllowAll;
    let upsert = |member: &crate::crew::CrewMember| json!({ "member": member });
    assert!(refused(send(&phone.env, "crew_member_upsert", "gate-loose", upsert(&loose)).await));
    let stored = store.state().member("gate-member").cloned().unwrap();
    assert_eq!(stored.name, member.name, "nothing of the refused change is saved");
    assert_eq!(stored.approvals, SubagentApprovals::Ask);

    let mut bypass = member.clone();
    bypass.brain.mode = Some("bypassPermissions".into());
    assert!(refused(send(&phone.env, "crew_member_upsert", "gate-bypass", upsert(&bypass)).await));

    // Codex starts its own chats in `agent`, but a member that asks first does not.
    let mut codex = crate::crew::test_member("gate-codex");
    codex.brain.agent_id = "acp-registry:codex-acp".into();
    codex.brain.mode = Some("agent".into());
    assert!(refused(send(&phone.env, "crew_member_upsert", "gate-codex-agent", upsert(&codex)).await));
    codex.brain.mode = Some("read-only".into());
    assert_eq!(send(&phone.env, "crew_member_upsert", "gate-codex-read", upsert(&codex)).await, None);

    let mut hired = crate::crew::test_member("gate-hired");
    hired.approvals = SubagentApprovals::AllowAll;
    assert!(refused(send(&phone.env, "crew_member_upsert", "gate-hire", upsert(&hired)).await));
    assert!(store.state().member("gate-hired").is_none());

    // Its agent opens the folder of a project the member works in.
    let mut with_project = member.clone();
    with_project.works_in = vec!["shop".into()];
    assert!(refused(send(&phone.env, "crew_member_upsert", "gate-project", upsert(&with_project)).await));

    member.name = "Renamed".into();
    assert_eq!(send(&phone.env, "crew_member_upsert", "gate-name", upsert(&member)).await, None);
    assert_eq!(store.state().member("gate-member").unwrap().name, "Renamed");

    // Allowed by the owner before: edits keep it, a new app does not join it.
    member.approvals = SubagentApprovals::AllowAll;
    store.upsert_member(member.clone(), None).unwrap();
    member.title = "Support".into();
    assert_eq!(send(&phone.env, "crew_member_upsert", "gate-title", upsert(&member)).await, None);
    let mut with_app = member.clone();
    with_app.mcp_servers = vec!["mail".into()];
    assert!(refused(send(&phone.env, "crew_member_upsert", "gate-app", upsert(&with_app)).await));
    // Without its mode, the agent starts where the user's own settings say.
    member.brain.mode = Some("default".into());
    store.upsert_member(member.clone(), None).unwrap();
    let mut unset = member.clone();
    unset.brain.mode = None;
    assert!(refused(send(&phone.env, "crew_member_upsert", "gate-unset", upsert(&unset)).await));
    member.approvals = SubagentApprovals::Ask;
    assert_eq!(send(&phone.env, "crew_member_upsert", "gate-ask", upsert(&member)).await, None);
    assert_eq!(store.state().member("gate-member").unwrap().approvals, SubagentApprovals::Ask);

    // The refusal was not recorded: the same command runs once approving is on.
    phone.auth.registry.write().set_can_approve(phone.auth.dir(), "off-phone", true).unwrap();
    assert_eq!(send(&phone.env, "crew_member_upsert", "gate-loose", upsert(&loose)).await, None);
    assert_eq!(store.state().member("gate-member").unwrap().approvals, SubagentApprovals::AllowAll);
}

#[tokio::test]
async fn a_group_can_be_edited_and_made_stricter_but_not_looser() {
    let phone = phone();
    let store = crate::crew::installed_for_test();
    let approvals = |id: &str| store.state().group(id).map(|group| group.approvals);
    let upsert = |id: &str, approvals: Option<&str>| {
        let mut group = json!({ "id": id, "name": "Desk" });
        if let Some(approvals) = approvals {
            group["approvals"] = json!(approvals);
        }
        json!({ "group": group })
    };
    let env = &phone.env;
    let kind = "crew_group_upsert";
    assert!(refused(send(env, kind, "g1", upsert("gate-group", Some("allowAll"))).await));
    assert_eq!(approvals("gate-group"), None, "nothing of a refused group is saved");
    assert_eq!(send(env, kind, "g2", upsert("gate-group", None)).await, None);
    assert_eq!(approvals("gate-group"), Some(SubagentApprovals::Ask));
    assert!(refused(send(env, kind, "g3", upsert("gate-group", Some("allowAll"))).await));
    assert_eq!(approvals("gate-group"), Some(SubagentApprovals::Ask));

    // Allowed by the owner before: an edit keeps it, and it can be undone.
    let mut group = store.state().group("gate-group").cloned().unwrap();
    group.approvals = SubagentApprovals::AllowAll;
    group.archived = true;
    store.upsert_group(group).unwrap();
    assert_eq!(send(env, kind, "g4", upsert("gate-group", None)).await, None);
    assert_eq!(approvals("gate-group"), Some(SubagentApprovals::AllowAll));
    assert!(store.state().group("gate-group").unwrap().archived);
    assert_eq!(send(env, kind, "g5", upsert("gate-group", Some("ask"))).await, None);
    assert_eq!(approvals("gate-group"), Some(SubagentApprovals::Ask));
}

#[tokio::test]
async fn a_rule_can_be_turned_off_or_deleted_but_not_on() {
    use crate::crew::requests::{ApprovalRequest, RequestState};
    let phone = phone();
    let store = crate::crew::installed_for_test();
    store.upsert_member(crate::crew::test_member("gate-rules"), None).unwrap();
    let request = ApprovalRequest {
        request_id: "gate-rule-request".into(),
        agent_id: "gate-agent".into(),
        session_id: "gate-chat".into(),
        turn_id: None,
        member_id: Some("gate-rules".into()),
        created_at: 1,
        tool_call_id: "draft".into(),
        kind: Some("edit".into()),
        title: "Draft".into(),
        tool_name: Some("mcp__mail__reply".into()),
        mcp_server: Some("mail".into()),
        options: vec![],
        preview: String::new(),
        draft: None,
        always_asks: None,
        rule_id: None,
        beyond_offer: false,
        found: Default::default(),
        unseen: None,
        state: RequestState::Pending,
        answer: None,
        resolved_at: None,
    };
    let rule = store.rule_from_request(&request, None, None).unwrap().id;
    let enabled = || store.state().rules.iter().find(|r| r.id == rule).map(|r| r.enabled);
    let set = |on: bool| json!({ "ruleId": rule, "enabled": on });

    assert_eq!(send(&phone.env, "crew_rule_set_enabled", "gate-rule-off", set(false)).await, None);
    assert_eq!(enabled(), Some(false));
    assert!(refused(send(&phone.env, "crew_rule_set_enabled", "gate-rule-on", set(true)).await));
    assert_eq!(enabled(), Some(false));
    // Refused before the ledger too.
    assert!(approve_before_ledger(&frame("crew_rule_set_enabled", "x", &set(true)), &phone.env).is_some());
    assert!(approve_before_ledger(&frame("crew_rule_set_enabled", "x", &set(false)), &phone.env).is_none());

    assert_eq!(
        send(&phone.env, "crew_rule_delete", "gate-rule-delete", json!({ "ruleId": rule })).await,
        None
    );
    assert_eq!(enabled(), None);
}

#[tokio::test]
async fn a_chat_cannot_be_switched_to_a_mode_that_asks_less() {
    let phone = phone();
    // An agent without a registry id and a chat without a record: it asks.
    let mode = |mode: &str| json!({ "agentId": "gone", "sessionId": "gate-chat", "modeId": mode });
    let option = |id: &str, value: Value| {
        json!({ "agentId": "gone", "sessionId": "gate-chat", "configId": id, "valueId": value })
    };
    for looser in ["bypassPermissions", "bypass", "acceptEdits", "auto", "agent-full-access"] {
        assert!(refused(send(&phone.env, "set_mode", "m", mode(looser)).await), "{looser}");
        assert!(refused(send(&phone.env, "set_config_option", "o", option("mode", json!(looser))).await), "{looser}");
    }
    assert!(refused(send(&phone.env, "set_config_option", "o", option("approval_policy", json!("never"))).await));
    assert!(refused(send(&phone.env, "set_config_option", "a", option("auto_approve", json!(true))).await));
    // These reach the handler, which finds no such agent.
    for (kind, payload) in [
        ("set_mode", mode("plan")),
        ("set_mode", mode("default")),
        ("set_config_option", option("mode", json!("default"))),
        ("set_config_option", option("model", json!("auto"))),
    ] {
        let code = send(&phone.env, kind, "n", payload.clone()).await;
        assert!(code.is_some() && !refused(code), "{kind} {payload}");
    }
}

/// The agent of a chat runs, so the refusal knows which one it is.
#[tokio::test]
async fn a_running_agents_mode_is_judged_by_what_it_means_there() {
    let phone = phone();
    let env = &phone.env;
    let chat = |name: &str, kind: &str| {
        let agent = crate::acp::AgentId(format!("{name}-agent"));
        env.acp.install_scripted_agent(agent.clone(), name, vec![]);
        env.acp.set_test_agent_kind(&agent, &format!("acp-registry:{kind}"));
    };
    let switch = |name: &str, mode: &str| {
        let payload = json!({ "agentId": format!("{name}-agent"), "sessionId": name, "modeId": mode });
        async move { send(env, "set_mode", "m", payload).await }
    };
    chat("gate-goose", "goose");
    for mode in ["auto", "smart_approve"] {
        assert!(refused(switch("gate-goose", mode).await), "{mode}");
    }
    for mode in ["approve", "chat"] {
        assert_eq!(switch("gate-goose", mode).await, None, "{mode}");
    }
    // Both modes of OpenCode are alike to it.
    chat("gate-opencode", "opencode");
    for mode in ["plan", "build"] {
        assert_eq!(switch("gate-opencode", mode).await, None, "{mode}");
    }
    // An ordinary chat may go back to where its agent starts.
    chat("gate-codex-chat", "codex-acp");
    assert_eq!(switch("gate-codex-chat", "agent").await, None);
    assert!(refused(switch("gate-codex-chat", "agent-full-access").await));

    // A member that asks may not, but it may go back to its chosen mode.
    let _groups = groups(&phone);
    let store = crate::crew::installed_for_test();
    for (id, mode, open, shut) in [
        ("gate-unset", None, "read-only", "agent"),
        ("gate-chosen", Some("workspace-write"), "workspace-write", "agent"),
    ] {
        let mut member = crate::crew::test_member(id);
        member.brain.agent_id = "acp-registry:codex-acp".into();
        member.brain.mode = mode.map(str::to_string);
        let view = store.upsert_member(member, None).unwrap();
        let hire = view.state.member(id).unwrap().created_at;
        let member = crate::crew::MemberId::parse(id).unwrap();
        store.set_member_chat(&member, hire, Some(id)).unwrap();
        chat(id, "codex-acp");
        assert_eq!(switch(id, open).await, None, "{id}");
        assert!(refused(switch(id, shut).await), "{id}");
    }
}

/// Without the store of the groups the host cannot tell for whom a member's
/// chat works, so all of them count as asking, and no other chat does.
#[tokio::test]
async fn a_members_chat_counts_as_asking_while_the_groups_cannot_be_read() {
    let phone = phone();
    let env = &phone.env;
    let store = crate::crew::installed_for_test();
    let id = "gate-no-groups";
    let mut member = crate::crew::test_member(id);
    member.brain.agent_id = "acp-registry:codex-acp".into();
    member.approvals = SubagentApprovals::AllowAll;
    let view = store.upsert_member(member, None).unwrap();
    let hire = view.state.member(id).unwrap().created_at;
    let member = crate::crew::MemberId::parse(id).unwrap();
    store.set_member_chat(&member, hire, Some(id)).unwrap();
    for name in [id, "gate-no-member"] {
        let agent = crate::acp::AgentId(format!("{name}-agent"));
        env.acp.install_scripted_agent(agent.clone(), name, vec![]);
        env.acp.set_test_agent_kind(&agent, "acp-registry:codex-acp");
    }
    let switch = |name: &str, mode: &str| {
        let payload = json!({ "agentId": format!("{name}-agent"), "sessionId": name, "modeId": mode });
        async move { send(env, "set_mode", "m", payload).await }
    };
    let open = groups(&phone);
    assert_eq!(switch(id, "agent").await, None);
    drop(open);
    assert!(refused(switch(id, "agent").await));
    assert_eq!(switch(id, "read-only").await, None);
    assert_eq!(switch("gate-no-member", "agent").await, None);
}

/// The host makes a member ask only on an agent it knows an asking mode of.
#[tokio::test]
async fn a_member_that_asks_may_not_lose_its_mode_on_an_unknown_agent() {
    let phone = phone();
    let store = crate::crew::installed_for_test();
    let mut member = crate::crew::test_member("gate-moved");
    member.brain.mode = Some("default".into());
    store.upsert_member(member.clone(), None).unwrap();
    member.brain.mode = None;
    member.brain.agent_id = "acp-registry:someone".into();
    let upsert = |member: &crate::crew::CrewMember| json!({ "member": member });
    let env = &phone.env;
    assert!(refused(send(env, "crew_member_upsert", "moved-1", upsert(&member)).await));
    member.brain.agent_id = "acp-registry:goose".into();
    assert_eq!(send(env, "crew_member_upsert", "moved-2", upsert(&member)).await, None);
}

#[tokio::test]
async fn linking_to_another_account_is_refused() {
    let phone = phone();
    assert!(refused(send(&phone.env, "connect.link", "link", json!({ "sessionToken": "unused" })).await));
}

#[tokio::test]
async fn devices_added_or_promoted_start_with_approving_off() {
    let phone = phone();
    {
        let mut registry = phone.auth.registry.write();
        registry.upsert(phone.auth.dir(), device("viewer", Access::ViewOnly, None)).unwrap();
        let mut pending = device("pending", Access::ViewOnly, None);
        pending.approval = Approval::Pending;
        pending.approval_code_hash = Some(crate::web::auth::devices::approval_code_hash("123456"));
        registry.upsert(phone.auth.dir(), pending).unwrap();
    }
    let promote = json!({ "deviceId": "viewer", "access": "full-control" });
    assert_eq!(send(&phone.env, "devices.set_access", "promote", promote).await, None);
    let approve = json!({ "deviceId": "pending", "approvalCode": "123456", "access": "full-control" });
    assert_eq!(send(&phone.env, "devices.approve", "approve", approve).await, None);
    for id in ["viewer", "pending"] {
        let added = phone.auth.device(id).unwrap();
        assert_eq!(added.access, Access::FullControl, "{id}");
        assert_eq!(added.can_approve, Some(false), "{id}");
        let on = json!({ "deviceId": id, "canApprove": true });
        assert!(refused(send(&phone.env, "device_set_can_approve", &format!("on-{id}"), on).await), "{id}");
    }
}

/// A removed device that signed in through Troupe Connect.
fn removed_connect_device(id: &str, can_approve: Option<bool>) -> Device {
    let mut removed = device(id, Access::FullControl, can_approve);
    removed.origin = DeviceOrigin::Connect;
    removed.revoked = true;
    removed
}

#[tokio::test]
async fn a_removed_device_with_approving_off_is_deleted_only_by_one_that_may_approve() {
    let phone = phone();
    for (id, can_approve) in [("removed-off", Some(false)), ("removed-unset", None)] {
        let removed = removed_connect_device(id, can_approve);
        phone.auth.registry.write().upsert(phone.auth.dir(), removed).unwrap();
    }
    let forget = |id: &str| json!({ "deviceId": id });

    assert!(refused(send(&phone.env, "devices.forget", "forget-off", forget("removed-off")).await));
    assert_eq!(phone.auth.device("removed-off").unwrap().can_approve, Some(false), "the record stays");
    // So a new Troupe Connect sign-in still starts with approving off.
    let signed_in = phone
        .auth
        .enroll_connect_device(
            "new-profile-key",
            None,
            None,
            Access::FullControl,
            10,
            crate::web::host_policy::RemotePolicy::Unrestricted,
        )
        .unwrap()
        .device;
    assert_eq!(signed_in.can_approve, Some(false));

    // A record that holds nothing off can be deleted.
    assert_eq!(send(&phone.env, "devices.forget", "forget-unset", forget("removed-unset")).await, None);
    assert!(phone.auth.device("removed-unset").is_none());

    // The same device may delete the other one once it may approve.
    phone.auth.registry.write().set_can_approve(phone.auth.dir(), "off-phone", true).unwrap();
    assert_eq!(send(&phone.env, "devices.forget", "forget-off", forget("removed-off")).await, None);
    assert!(phone.auth.device("removed-off").is_none());
}

#[tokio::test]
async fn the_host_itself_is_never_held_back() {
    let phone = phone();
    // The host's own app on a signed socket: still the device, with the
    // host-local proof.
    phone.env.browser_principal.set("host-local".to_string()).unwrap();
    phone
        .auth
        .registry
        .write()
        .upsert(phone.auth.dir(), device("viewer", Access::ViewOnly, None))
        .unwrap();
    let store = crate::crew::installed_for_test();
    let mut member = crate::crew::test_member("gate-host-member");
    member.approvals = SubagentApprovals::AllowAll;
    let upsert = json!({ "member": member });
    assert_eq!(send(&phone.env, "crew_member_upsert", "host-upsert", upsert).await, None);
    assert!(store.state().member("gate-host-member").is_some());

    let promote = json!({ "deviceId": "viewer", "access": "full-control" });
    assert_eq!(send(&phone.env, "devices.set_access", "host-promote", promote).await, None);
    assert!(phone.auth.device("viewer").unwrap().may_approve());

    let removed = removed_connect_device("removed-off", Some(false));
    phone.auth.registry.write().upsert(phone.auth.dir(), removed).unwrap();
    let forget = json!({ "deviceId": "removed-off" });
    assert_eq!(send(&phone.env, "devices.forget", "host-forget", forget).await, None);
    assert!(phone.auth.device("removed-off").is_none());

    let own = json!({ "deviceId": "off-phone", "canApprove": true });
    assert_eq!(send(&phone.env, "device_set_can_approve", "host-own", own).await, None);
    assert!(phone.auth.device("off-phone").unwrap().may_approve());
}

#[tokio::test]
async fn a_rule_offer_can_be_turned_down_but_not_accepted() {
    use crate::crew::offers::rule_offers;
    let phone = phone();
    let store = crate::crew::installed_for_test();
    store.upsert_member(crate::crew::test_member("gate-offers"), None).unwrap();
    let hired_at = store.state().member("gate-offers").unwrap().created_at;
    for n in 0..5 {
        let at = hired_at + n;
        let yes = json!({
            "requestId": format!("gate-offer-{n}"), "agentId": "gate-agent", "sessionId": "gate-chat",
            "memberId": "gate-offers", "createdAt": at, "toolCallId": "call", "kind": "edit",
            "title": "Edit notes", "toolName": "Edit", "preview": "", "state": "answered",
            "options": [{ "kind": "allow_once", "optionId": "once" }],
            "answer": { "optionId": "once", "at": at, "edited": false },
        });
        store.requests.insert(serde_json::from_value(yes).unwrap()).unwrap();
    }
    let offers = || rule_offers(&store, Some("gate-offers"));
    let answer = |answer: &str| json!({ "offerId": offers()[0].id, "answer": answer });
    let kind = "crew_rule_offer_answer";
    let accept = answer("accept");
    assert!(refused(send(&phone.env, kind, "gate-offer-yes", accept.clone()).await));
    assert!(!store.state().rules.iter().any(|rule| rule.member_id == "gate-offers"));
    assert_eq!(offers().len(), 1);
    // Refused before the ledger.
    let keep = answer("keep_asking");
    assert!(approve_before_ledger(&frame(kind, "x", &accept), &phone.env).is_some());
    assert!(approve_before_ledger(&frame(kind, "x", &keep), &phone.env).is_none());
    assert_eq!(send(&phone.env, kind, "gate-offer-no", keep).await, None);
    assert!(offers().is_empty());
}

#[tokio::test]
async fn a_member_can_be_let_act_less_but_not_more() {
    use crate::automation::service::AutomationService;
    use crate::automation::test_support::{no_history, test_engine_with_chats, test_install, FakeChats};
    let phone = phone();
    let store = crate::crew::installed_for_test();
    store.upsert_member(crate::crew::test_member("gate-acts"), None).unwrap();
    let te = test_engine_with_chats(Some(FakeChats::delivering()));
    let service = Arc::new(AutomationService::new(te.engine.clone(), no_history()));
    let _installed = test_install::install(service);
    let kind = "crew_initiative_set";
    let set = |revision: u64, more: Value| {
        let mut payload = json!({ "memberId": "gate-acts", "baseRevision": revision });
        for (name, value) in more.as_object().unwrap() { payload[name] = value.clone(); }
        payload
    };
    let env = &phone.env;
    let act = set(0, json!({ "level": "act" }));
    assert!(refused(send(env, kind, "gate-act", act.clone()).await));
    assert!(approve_before_ledger(&frame(kind, "x", &act), env).is_some());
    let more = set(0, json!({ "level": "suggest", "maxActsPerDay": 11 }));
    assert!(refused(send(env, kind, "gate-more", more).await));
    // Over another revision nothing is saved, so the form says so.
    let stale = set(7, json!({ "level": "act" }));
    assert_eq!(send(env, kind, "gate-stale", stale).await.as_deref(), Some("REVISION_CONFLICT"));

    let fewer = set(0, json!({ "level": "suggest", "maxActsPerDay": 5 }));
    assert_eq!(send(env, kind, "gate-fewer", fewer).await, None);
    let back = set(1, json!({ "maxActsPerDay": 6 }));
    assert!(refused(send(env, kind, "gate-back", back).await));

    // Allowed by the owner: this device may leave it, and lower it.
    phone.auth.registry.write().set_can_approve(phone.auth.dir(), "off-phone", true).unwrap();
    let act = set(1, json!({ "level": "act" }));
    assert_eq!(send(env, kind, "gate-owner", act).await, None);
    phone.auth.registry.write().set_can_approve(phone.auth.dir(), "off-phone", false).unwrap();
    // In another zone the day begins again, and what it counts with it.
    let zone = |zone: &str| json!({ "days": ["mon"], "from": "08:00", "to": "20:00", "timezone": zone });
    let moved = set(2, json!({ "hours": zone("Pacific/Kiritimati") }));
    assert!(refused(send(env, kind, "gate-zone", moved).await));
    let same = set(2, json!({ "level": "act", "maxActsPerDay": 5, "maxLooksPerDay": 3 }));
    assert_eq!(send(env, kind, "gate-same", same).await, None);
    let quiet = set(3, json!({ "level": "quiet", "maxActsPerDay": 1 }));
    assert_eq!(send(env, kind, "gate-quiet", quiet).await, None);
    let moved = set(4, json!({ "hours": zone("Pacific/Kiritimati") }));
    assert_eq!(send(env, kind, "gate-zone-quiet", moved).await, None);
}

/// The agent reads in such a folder without asking from then on.
#[tokio::test]
async fn a_folder_can_be_taken_from_a_member_but_not_given_or_put_back() {
    let phone = phone();
    let env = &phone.env;
    let store = crate::crew::installed_for_test();
    let id = "gate-folders";
    store.upsert_member(crate::crew::test_member(id), None).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_str().unwrap();
    let add = json!({ "memberId": id, "path": path });
    assert!(refused(send(env, "crew_folder_add", "folder-1", add.clone()).await));
    let count = || store.state().member(id).unwrap().folders.len();
    assert_eq!(count(), 0);

    let added = store.add_folder(serde_json::from_value(add).unwrap()).await.unwrap();
    let remove = |undone: bool| json!({ "memberId": id, "folderId": added.folder_id, "undone": undone });
    assert_eq!(send(env, "crew_folder_remove", "folder-2", remove(false)).await, None);
    assert_eq!(count(), 0);
    assert!(refused(send(env, "crew_folder_remove", "folder-3", remove(true)).await));
    assert_eq!(count(), 0);
}

/// Everybody's agent opens its folder from then on.
#[tokio::test]
async fn no_project_can_be_given_to_the_crew() {
    let phone = phone();
    let env = &phone.env;
    let store = crate::crew::installed_for_test();
    let add = json!({ "projects": ["gate-project"] });
    assert!(refused(send(env, "crew_projects_set", "projects-1", add).await));
    assert!(store.state().projects.is_empty());
    let none = json!({ "projects": [] });
    assert_eq!(send(env, "crew_projects_set", "projects-2", none).await, None);
}

/// Who connects a phone gives somebody a way to write. Ending that, or making
/// it quiet, is open to every device that may change something.
#[tokio::test]
async fn a_messenger_can_be_ended_and_made_quiet_but_not_connected() {
    use crate::crew::messenger::{test_host::TestHost, test_install, test_server};

    let phone = phone();
    let telegram = test_server::StandIn::start().await;
    let host = TestHost::with_dina(&telegram).await;
    let _installed = test_install::install(Arc::clone(&host.messenger));
    let env = &phone.env;
    let asked = telegram.calls_of("getMe").len();
    let connect = json!({ "kind": "telegram", "key": test_server::KEY });
    assert!(refused(send(env, "crew_messenger_connect", "phone-connect", connect).await));
    let again = json!({ "kind": "telegram" });
    assert!(refused(send(env, "crew_messenger_connect", "phone-again", again).await));
    assert_eq!(telegram.calls_of("getMe").len(), asked, "nobody was asked");

    let tells = |tells: bool| json!({ "tells": tells });
    assert_eq!(send(env, "crew_messenger_set", "phone-quiet", tells(false)).await, None);
    assert!(refused(send(env, "crew_messenger_set", "phone-loud", tells(true)).await));
    assert!(!host.messenger.view().unwrap().tells);
    assert_eq!(send(env, "crew_messenger_disconnect", "phone-end", json!({})).await, None);
    assert!(host.messenger.view().unwrap().contact.is_none());
}

/// With a look a member works without asking again, so it takes a device that
/// may approve.
#[tokio::test]
async fn a_look_from_here_does_not_count() {
    let phone = phone();
    let _groups = groups(&phone);
    let rooms = crate::crew::rooms::installed().unwrap();
    // Of a member who is not there the words are forgotten.
    let member = crate::crew::test_member("gate-look");
    crate::crew::installed_for_test().upsert_member(member, None).unwrap();
    let talk = troupe_crew_words::talks::Talk::Member("gate-look".into());
    rooms.store().wrote_for_test(&talk, "turn:1");
    let listed = || rooms.store().unseen(|_, _| true).unwrap();
    let unseen = listed();
    let look = json!({ "memberId": "gate-look", "rev": unseen[0].rev });
    assert!(refused(send(&phone.env, "crew_talk_seen", "look-1", look.clone()).await));
    assert_eq!(listed(), unseen);
    phone.auth.registry.write().set_can_approve(phone.auth.dir(), "off-phone", true).unwrap();
    assert_eq!(send(&phone.env, "crew_talk_seen", "look-2", look).await, None);
    assert!(listed().is_empty());
}
