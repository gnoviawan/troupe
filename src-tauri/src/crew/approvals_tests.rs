#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;
use crate::crew::requests::{preview, RequestStore};

fn request() -> ApprovalRequest {
    ApprovalRequest {
        request_id: "permission-one".into(), agent_id: "agent".into(), session_id: "chat".into(),
        member_id: Some("ana".into()), created_at: now_ms(), tool_call_id: "call".into(),
        kind: Some("edit".into()), title: "Reply in thread".into(), tool_name: Some("mcp__mail__reply".into()),
        mcp_server: Some("mail".into()), options: vec![json!({"kind":"allow_once", "optionId":"once"}), json!({"kind":"reject_once", "optionId":"no"})],
        preview: String::new(), state: RequestState::Pending, answer: None, resolved_at: None,
    }
}

fn member() -> CrewMember {
    let mut member = crate::crew::test_member("ana");
    member.mcp_servers = vec!["mail-id".into()];
    member
}

fn registry() -> Vec<crate::automation::mcp::McpServerEntry> {
    crate::automation::mcp::parse_registry(&json!({"_version":1,"data":[{"id":"mail-id","name":"mail","command":"mail-mcp"}]}))
}

fn guarded(member: &CrewMember, entry: &ApprovalRequest, raw: Option<&Value>) -> bool {
    let empty = json!({});
    super::must_ask(member, entry, &GuardContext::from_raw(raw.or(Some(&empty))), &registry())
}

#[test]
fn each_fixed_guard_blocks_auto_allow() {
    let member = member();
    let entry = request();
    assert!(!guarded(&member, &entry, None));
    let mut delete = entry.clone(); delete.kind = Some("delete".into());
    assert!(guarded(&member, &delete, None));
    let mut app = entry.clone(); app.mcp_server = Some("other".into());
    assert!(guarded(&member, &app, None));
    for name in ["make_payment_link", "refund", "charge_card", "Pay customer"] {
        let mut payment = entry.clone(); payment.tool_name = Some(name.into());
        assert!(guarded(&member, &payment, None), "{name}");
        payment.tool_name = entry.tool_name.clone(); payment.title = name.into();
        assert!(guarded(&member, &payment, None), "{name}");
    }
    let mut no_once = entry.clone(); no_once.options = vec![json!({"kind":"allow_always","optionId":"forever"})];
    assert!(guarded(&member, &no_once, None));
    assert!(guarded(&member, &entry, Some(&json!({"recipients": vec!["person"; 11]}))));
    assert!(!guarded(&member, &entry, Some(&json!({"recipients": vec!["person"; 10]}))));
    assert_eq!(always_asks().as_array().unwrap().len(), 5);
}

#[test]
fn rules_match_all_fields_and_never_cross_members() {
    let dir = tempfile::tempdir().unwrap(); let store = CrewStore::open(dir.path());
    store.upsert_member(member(), None).unwrap();
    let entry = request();
    let rule = store.rule_from_request(&entry, Some("Reply to customers"), Some("phone".into())).unwrap();
    assert!(rule.matches(&entry));
    for field in ["member", "tool", "server", "kind"] {
        let mut changed = entry.clone();
        match field {
            "member" => changed.member_id = Some("ben".into()),
            "tool" => changed.tool_name = Some("mcp__mail__send".into()),
            "server" => changed.mcp_server = Some("other".into()),
            _ => changed.kind = Some("delete".into()),
        }
        assert!(!rule.matches(&changed));
    }
    store.change_rule(&rule.id, Some(false)).unwrap();
    assert_eq!(store.approve_request(&mut request(), &GuardContext::from_raw(Some(&json!({}))), &registry()).unwrap(), None);
    store.change_rule(&rule.id, Some(true)).unwrap();
    assert_eq!(store.approve_request(&mut request(), &GuardContext::from_raw(Some(&json!({}))), &registry()).unwrap().as_deref(), Some("once"));
    let reopened = CrewStore::open(dir.path());
    assert_eq!(reopened.state().rules[0].uses, 1);
    assert_eq!(reopened.state().rules[0].created_by_device.as_deref(), Some("phone"));
    assert!(reopened.state().rules[0].last_used_at.is_some());
    store.change_rule(&rule.id, None).unwrap();
    assert!(store.state().rules.is_empty());
}

#[test]
fn allow_all_is_host_enforced_and_still_meets_guard() {
    let dir = tempfile::tempdir().unwrap(); let store = CrewStore::open(dir.path());
    let mut member = member(); member.approvals = SubagentApprovals::AllowAll;
    store.upsert_member(member, None).unwrap();
    assert_eq!(store.approve_request(&mut request(), &GuardContext::from_raw(Some(&json!({}))), &registry()).unwrap().as_deref(), Some("once"));
    let mut entry = request(); entry.kind = Some("delete".into());
    assert_eq!(store.approve_request(&mut entry, &GuardContext::from_raw(Some(&json!({}))), &registry()).unwrap(), None);
    assert_eq!(store.requests.view()["requests"][0]["state"], "auto_allowed");
}

#[test]
fn boot_expires_pending_and_preserves_device_and_edit_answer() {
    let dir = tempfile::tempdir().unwrap(); let store = RequestStore::open(dir.path());
    let entry = request(); store.insert(entry.clone()).unwrap();
    let mut answered = entry; answered.request_id = "answered".into(); store.insert(answered).unwrap();
    store.answer("answered", Some("no".into()), Some(("device".into(), Some("Phone".into()))), true).unwrap();
    let store = RequestStore::open(dir.path());
    assert!(store.pending("permission-one").is_err());
    let view = store.view();
    let entries = view["requests"].as_array().unwrap();
    let expired = entries.iter().find(|r| r["requestId"] == "permission-one").unwrap();
    assert_eq!(expired["state"], "expired");
    assert!(expired["resolvedAt"].as_u64().unwrap() >= expired["createdAt"].as_u64().unwrap());
    let answered = entries.iter().find(|r| r["requestId"] == "answered").unwrap();
    assert_eq!(answered["answer"]["deviceId"], "device");
    assert_eq!(answered["answer"]["deviceName"], "Phone");
    assert_eq!(answered["answer"]["edited"], true);
    assert_eq!(answered["answer"]["optionId"], "no");
}

#[test]
fn preview_never_copies_secrets_and_is_bounded() {
    let raw = json!({"password":"hidden-password", "token":"hidden-token", "apiKey":"hidden-key", "message":"also-a-secret", "nested":{"Authorization":"hidden-auth"}, "long":"ü".repeat(5000)});
    let text = preview(Some(&raw));
    for secret in ["hidden-password", "hidden-token", "hidden-key", "also-a-secret", "hidden-auth"] { assert!(!text.contains(secret)); }
    assert!(text.len() <= 2048);
    assert_eq!(mcp_server("mcp__mail__reply").as_deref(), Some("mail"));
    assert_eq!(mcp_server("mcp__mail__"), None);
}

#[tokio::test]
async fn responder_expiry_publishes_to_all_request_watchers() {
    use std::sync::Arc;
    use crate::web::watch::WatchKind;
    use crate::web::ws::{outbound_channel, Outbound};
    let dir = tempfile::tempdir().unwrap();
    let relay = Arc::new(crate::web::WsRelaySink::new());
    let store = CrewStore::open(dir.path());
    crate::crew::attach_watch(&store, relay.clone());
    let (a, mut a_rx) = outbound_channel(16, 15);
    let (b, mut b_rx) = outbound_channel(16, 15);
    for out in [&a, &b] {
        relay.watches().subscribe(WatchKind::Crew, "requests", out, || store.requests.view()).unwrap();
    }
    store.requests.insert(request()).unwrap();
    store.requests.expire(&["permission-one".into()]).unwrap();
    for rx in [&mut a_rx, &mut b_rx] {
        let Ok(Outbound::Watch(reset)) = rx.try_recv() else { panic!("initial state"); };
        assert_eq!(reset.state_value().unwrap()["requests"], json!([]));
        let Ok(Outbound::Watch(pending)) = rx.try_recv() else { panic!("pending delta"); };
        assert_eq!(pending.delta_value().unwrap()["requests"][0]["state"], "pending");
        let Ok(Outbound::Watch(expired)) = rx.try_recv() else { panic!("expiry delta"); };
        assert_eq!(expired.delta_value().unwrap()["requests"][0]["state"], "expired");
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn legacy_crew_migrates_rules_under_the_existing_writer() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("crew.json");
    std::fs::write(&path, serde_json::to_vec(&json!({"version":1,"members":[member()]})).unwrap()).unwrap();
    let store = CrewStore::open(dir.path());
    assert_eq!(store.state().version, 2);
    assert!(store.state().rules.is_empty());
    store.rule_from_request(&request(), None, None).unwrap();
    let disk: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(disk["version"], 2);
    assert_eq!(disk["rules"][0]["memberId"], "ana");
    store.let_go("ana").unwrap();
    assert!(store.state().rules.is_empty());
}

#[test]
fn recently_answered_old_requests_stay_in_the_resolved_window() {
    let dir = tempfile::tempdir().unwrap();
    let store = RequestStore::open(dir.path());
    let mut old = request(); old.created_at = 1;
    store.insert(old).unwrap();
    for i in 0..55 {
        let mut entry = request();
        entry.request_id = format!("resolved-{i}");
        entry.created_at = 100 + i;
        entry.state = RequestState::AutoAllowed;
        store.insert(entry).unwrap();
    }
    let before = store.view();
    assert_eq!(before["requests"][0]["requestId"], "permission-one");
    assert_eq!(before["requests"].as_array().unwrap().len(), 51);
    store.answer("permission-one", Some("once".into()), None, false).unwrap();
    let after = store.view();
    assert_eq!(after["requests"].as_array().unwrap().len(), 50);
    assert_eq!(after["requests"][0]["requestId"], "permission-one");
}

#[test]
fn sparse_unknown_input_and_mode_switches_always_ask() {
    let member = member();
    let mut entry = request();
    assert!(super::must_ask(&member, &entry, &GuardContext::default(), &registry()));
    entry.kind = None;
    assert!(guarded(&member, &entry, None));
    entry.kind = Some("switch_mode".into());
    assert!(guarded(&member, &entry, None));
    entry.kind = Some("edit".into());
    entry.title.clear();
    assert!(guarded(&member, &entry, None));
    entry.title = "Reply in thread".into();
    entry.tool_name = None;
    assert!(guarded(&member, &entry, None));
    entry.tool_name = Some("mcp__mail__reply".into());
    assert!(guarded(&member, &entry, Some(&json!({"toRecipients":vec!["one";6], "ccRecipients":vec!["two";6]}))));
    // Registry id differs from the name exposed to the agent.
    assert!(!guarded(&member, &entry, None));
    assert!(super::must_ask(&member, &entry, &GuardContext::from_raw(Some(&json!({}))), &[]));
}

#[test]
fn expiry_stays_visible_when_its_disk_write_fails() {
    let dir = tempfile::tempdir().unwrap();
    let store = RequestStore::open(dir.path());
    store.insert(request()).unwrap();
    let path = dir.path().join("crew-requests.json");
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    assert!(store.expire(&["permission-one".into()]).is_err());
    assert!(store.is_expired("permission-one"));
    assert_eq!(store.view()["requests"][0]["state"], "expired");
    assert!(store.pending("permission-one").is_err());
    store.answer("permission-one", Some("once".into()), None, false).unwrap_err();
    assert_eq!(store.view()["requests"][0]["answer"], Value::Null);
}

#[test]
fn a_recent_expiry_is_ordered_by_resolution_time() {
    let dir = tempfile::tempdir().unwrap();
    let store = RequestStore::open(dir.path());
    let mut old = request(); old.created_at = 1;
    store.insert(old).unwrap();
    for i in 0..55 {
        let mut newer = request(); newer.request_id = format!("newer-{i}");
        newer.created_at = 100 + i; newer.state = RequestState::AutoAllowed;
        store.insert(newer).unwrap();
    }
    store.expire(&["permission-one".into()]).unwrap();
    assert_eq!(store.view()["requests"][0]["requestId"], "permission-one");
    assert_eq!(store.view()["requests"][0]["createdAt"], 1);
}

#[test]
fn a_visible_but_unsynced_request_can_be_expired() {
    let dir = tempfile::tempdir().unwrap();
    let store = RequestStore::open(dir.path());
    crate::acp::atomic_file::sync_fault::during(dir.path(), || {
        assert!(store.insert(request()).is_err());
        assert!(store.pending("permission-one").is_ok());
        assert!(store.expire(&["permission-one".into()]).is_err());
        assert!(store.is_expired("permission-one"));
    });
    let disk: Value = serde_json::from_slice(&std::fs::read(dir.path().join("crew-requests.json")).unwrap()).unwrap();
    assert_eq!(disk["requests"][0]["state"], "expired");
}

#[test]
fn handed_off_answers_stay_visible_after_attribution_write_failure() {
    let dir = tempfile::tempdir().unwrap();
    let store = RequestStore::open(dir.path());
    store.insert(request()).unwrap();
    let path = dir.path().join("crew-requests.json");
    std::fs::remove_file(&path).unwrap(); std::fs::create_dir(&path).unwrap();
    assert!(store.answer("permission-one", Some("no".into()), Some(("phone".into(), Some("Phone".into()))), true).is_err());
    assert!(store.pending("permission-one").is_err());
    let view = store.view();
    assert_eq!(view["requests"][0]["answer"]["edited"], true);
    assert_eq!(view["requests"][0]["answer"]["deviceId"], "phone");
}

#[test]
fn unsynced_automatic_history_expires_before_manual_fallback() {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    let mut member = member(); member.approvals = SubagentApprovals::AllowAll;
    store.upsert_member(member, None).unwrap();
    let mut entry = request();
    crate::acp::atomic_file::sync_fault::during(dir.path(), || {
        // Force only the request-ledger sync to fail by pre-saving unchanged
        // rule state: AllowAll needs no Crew record mutation.
        assert!(store.approve_request(&mut entry, &GuardContext::from_raw(Some(&json!({}))), &registry()).is_err());
        assert!(store.requests.is_expired(&entry.request_id));
    });
    assert_eq!(store.requests.view()["requests"][0]["state"], "expired");
}
