#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;
use crate::crew::requests::{preview, RequestStore};

pub(super) fn request() -> ApprovalRequest {
    ApprovalRequest {
        request_id: "permission-one".into(), agent_id: "agent".into(), session_id: "chat".into(), turn_id: None,
        member_id: Some("ana".into()), created_at: now_ms(), tool_call_id: "call".into(),
        kind: Some("edit".into()), title: "Reply in thread".into(), tool_name: Some("mcp__mail__reply".into()),
        mcp_server: Some("mail".into()), options: vec![json!({"kind":"allow_once", "optionId":"once"}), json!({"kind":"reject_once", "optionId":"no"})],
        preview: String::new(), draft: None, always_asks: None, rule_id: None, beyond_offer: false, found: Default::default(), unseen: None, state: RequestState::Pending, answer: None, resolved_at: None,
    }
}

pub(super) fn member() -> CrewMember {
    let mut member = crate::crew::test_member("ana");
    member.mcp_servers = vec!["mail-id".into()];
    member
}

pub(super) fn registry() -> Vec<crate::automation::mcp::McpServerEntry> {
    crate::automation::mcp::parse_registry(&json!({"_version":1,"data":[
        {"id":"mail-id","name":"mail","command":"mail-mcp"}, {"id":"crm-id","name":"My CRM","command":"crm-mcp"},
    ]}))
}

fn must_ask(member: &CrewMember, entry: &ApprovalRequest, context: &GuardContext, registry: &[crate::automation::mcp::McpServerEntry]) -> bool {
    fired_guard(member, entry, context, registry).is_some()
}

fn guarded(member: &CrewMember, entry: &ApprovalRequest, raw: Option<&Value>) -> bool {
    let empty = json!({});
    must_ask(member, entry, &GuardContext::from_raw(raw.or(Some(&empty))), &registry())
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
    assert_eq!(always_asks().as_array().unwrap().len(), 7);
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
    assert_eq!(store.approve_request(&mut request(), &GuardContext::from_raw(Some(&json!({}))), &registry(), false).unwrap(), None);
    store.change_rule(&rule.id, Some(true)).unwrap();
    assert_eq!(store.approve_request(&mut request(), &GuardContext::from_raw(Some(&json!({}))), &registry(), false).unwrap().as_deref(), Some("once"));
    store.save_rule_uses();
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
    assert_eq!(store.approve_request(&mut request(), &GuardContext::from_raw(Some(&json!({}))), &registry(), false).unwrap().as_deref(), Some("once"));
    let mut entry = request(); entry.kind = Some("delete".into());
    assert_eq!(store.approve_request(&mut entry, &GuardContext::from_raw(Some(&json!({}))), &registry(), false).unwrap(), None);
    assert_eq!(store.requests.view()["requests"][0]["state"], "auto_allowed");
}

#[test]
fn a_public_post_asks_past_a_rule_and_allow_everything() {
    let dir = tempfile::tempdir().unwrap(); let store = CrewStore::open(dir.path());
    let mut member = member(); member.approvals = SubagentApprovals::AllowAll;
    store.upsert_member(member, None).unwrap();
    let mut post = request();
    post.tool_name = Some("mcp__mail__create_post".into()); post.kind = Some("other".into()); post.title = "Create post".into();
    store.rule_from_request(&post, None, None).unwrap();
    let context = GuardContext::from_raw(Some(&json!({"text": "We are live"})));
    assert_eq!(store.approve_request(&mut post, &context, &registry(), false).unwrap(), None);
    assert_eq!(post.always_asks.as_deref(), Some("public_posting"));
    // A generic tool names the post in its arguments.
    let mut generic = request();
    let context = GuardContext::from_raw(Some(&json!({"tool_slug": "TWITTER_CREATE_POST"})));
    assert_eq!(store.approve_request(&mut generic, &context, &registry(), false).unwrap(), None);
    assert_eq!(generic.always_asks.as_deref(), Some("public_posting"));
    // The tool names the network and the arguments the action.
    let mut managed = request(); managed.tool_name = Some("mcp__twitter__manage".into());
    let ask = |input: Value| fired_guard(&store.state().members[0], &managed, &GuardContext::from_raw(Some(&input)), &registry());
    assert_eq!(ask(json!({"action": "post", "text": "We are live"})), Some("public_posting"));
    assert_ne!(ask(json!({"action": "read"})), Some("public_posting"));
    for (tool, action) in [("mcp__youtube__manage", "upload_video"), ("mcp__gateway__medium_api", "create")] {
        let mut named = request(); named.tool_name = Some(tool.into());
        let context = GuardContext::from_raw(Some(&json!({"action": action, "title": "We are live"})));
        assert_eq!(store.approve_request(&mut named, &context, &registry(), false).unwrap(), None);
        assert_eq!(named.always_asks.as_deref(), Some("public_posting"), "{tool} {action}");
    }
    assert_eq!(ask(json!({"text": "read"})), Some("public_posting"), "text is not an action");
    managed.tool_name = Some("manage_posts".into());
    let context = GuardContext::from_raw(Some(&json!({"text": "create"})));
    assert_ne!(fired_guard(&store.state().members[0], &managed, &context, &registry()), Some("public_posting"));
}

#[test]
fn boot_expires_pending_and_preserves_device_and_edit_answer() {
    let dir = tempfile::tempdir().unwrap(); let store = RequestStore::open(dir.path());
    let entry = request(); store.insert(entry.clone()).unwrap();
    let mut answered = entry; answered.request_id = "answered".into(); store.insert(answered).unwrap();
    store.answer("answered", Some("no".into()), Some(("device".into(), Some("Phone".into()))), Some("Use this")).unwrap();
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
    store.answer("permission-one", Some("once".into()), None, None).unwrap();
    let after = store.view();
    assert_eq!(after["requests"].as_array().unwrap().len(), 50);
    assert_eq!(after["requests"][0]["requestId"], "permission-one");
}

#[test]
fn sparse_unknown_input_and_mode_switches_always_ask() {
    let member = member();
    let mut entry = request();
    assert!(must_ask(&member, &entry, &GuardContext::default(), &registry()));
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
    assert!(must_ask(&member, &entry, &GuardContext::from_raw(Some(&json!({}))), &[]));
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
    store.answer("permission-one", Some("once".into()), None, None).unwrap_err();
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
    assert!(store.answer("permission-one", Some("no".into()), Some(("phone".into(), Some("Phone".into()))), Some("Use this")).is_err());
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
        assert!(store.approve_request(&mut entry, &GuardContext::from_raw(Some(&json!({}))), &registry(), false).is_err());
        assert!(store.requests.is_expired(&entry.request_id));
    });
    assert_eq!(store.requests.view()["requests"][0]["state"], "expired");
}

fn backups(dir: &std::path::Path, tag: &str) -> usize {
    std::fs::read_dir(dir).unwrap().filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().starts_with(&format!("crew-requests.json.{tag}"))).count()
}

#[test]
fn a_ledger_write_failure_still_delivers_the_request() {
    let dir = tempfile::tempdir().unwrap();
    let store = RequestStore::open(dir.path());
    let path = dir.path().join("crew-requests.json");
    std::fs::create_dir(&path).unwrap();
    // Never fails, never gates: the entry stays pending in memory for the card.
    store.record_delivery(request(), || true);
    assert!(store.pending("permission-one").is_ok());
    assert_eq!(store.view()["requests"][0]["state"], "pending");
    assert!(store.insert({ let mut r = request(); r.request_id = "second".into(); r }).is_err());
    assert!(store.pending("second").is_ok());
}

#[test]
fn corrupt_or_newer_ledgers_are_backed_up_and_the_store_stays_writable() {
    for bytes in [&b"{not json"[..], &br#"{"version":2,"requests":[]}"#[..]] {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("crew-requests.json"), bytes).unwrap();
        let store = RequestStore::open(dir.path());
        assert_eq!(backups(dir.path(), "corrupt"), 1);
        assert!(!dir.path().join("crew-requests.json").exists(), "only the copy has it");
        store.insert(request()).unwrap();
        let reopened = RequestStore::open(dir.path());
        assert_eq!(reopened.view()["requests"][0]["requestId"], "permission-one");
        assert_eq!(backups(dir.path(), "corrupt"), 1);
    }
}

#[test]
fn an_unreadable_ledger_is_moved_aside_and_the_store_stays_writable() {
    let dir = tempfile::tempdir().unwrap();
    // A folder in the ledger's place cannot be read as a file.
    std::fs::create_dir(dir.path().join("crew-requests.json")).unwrap();
    let store = RequestStore::open(dir.path());
    assert_eq!(backups(dir.path(), "unreadable"), 1);
    store.insert(request()).unwrap();
    assert_eq!(RequestStore::open(dir.path()).view()["requests"][0]["requestId"], "permission-one");
}

#[test]
fn a_request_drained_before_it_was_recorded_ends_expired() {
    let dir = tempfile::tempdir().unwrap();
    let store = RequestStore::open(dir.path());
    // The turn ended between register_permission and the ledger write: the
    // drain expired an id the ledger did not hold yet.
    store.expire(&["permission-one".into()]).unwrap();
    store.record_delivery(request(), || false);
    assert!(store.is_expired("permission-one"));
    assert!(store.pending("permission-one").is_err());
    let mut live = request(); live.request_id = "live".into();
    store.record_delivery(live, || true);
    assert!(store.pending("live").is_ok());
}

#[test]
fn titles_are_redacted_and_capped() {
    let bash = |t: &str| redact_title(t, Some("Bash"), Some("execute"));
    assert_eq!(bash(r#"curl -H "Authorization: Bearer sk-live-abcdef0123456789" https://api.example.com"#), "curl …");
    assert_eq!(bash("git push origin main"), "git push …");
    assert_eq!(bash("API_TOKEN=hunter2secret npm run deploy"), "npm run …");
    assert_eq!(bash("/usr/bin/ls"), "ls …", "a program of another folder is another program");
    assert_eq!(bash("/tmp/x/deploy now"), "deploy now …");
    assert_eq!(bash("npm test"), "npm test");
    assert_eq!(redact_title("rm -rf build", None, Some("execute")), "rm …");
    let other = |t: &str| redact_title(t, Some("WebFetch"), Some("fetch"));
    let url = other("Fetch https://user:pa55word@api.example.com/v1/items?token=abc123&x=1");
    assert_eq!(url, "Fetch https://[redacted]@api.example.com/v1/items?[redacted]");
    assert!(!url.contains("pa55word") && !url.contains("abc123"));
    assert_eq!(other("Fetch https://example.com/docs/page"), "Fetch https://example.com/docs/page");
    let hook = other("Post https://hooks.example.com/services/T00000000/B00000000/XXXXXXXXXXXXXXXXXXXXXXXX1");
    assert!(!hook.contains("XXXXXXXXXXXXXXXXXXXXXXXX1"), "{hook}");
    for secret in ["ghp_0123456789abcdefABCDEF", "sk-ant-0123456789", "eyJhbGciOiJIUzI1NiJ9.payload", "a1B2c3D4e5F6g7H8i9J0k1L2m3"] {
        let text = redact_title(&format!("Use {secret} now"), Some("mcp__mail__reply"), Some("edit"));
        assert!(!text.contains(secret), "{text}");
        assert_eq!(text, "Use [redacted] now");
    }
    assert_eq!(redact_title("Login password=hunter2", None, Some("edit")), "Login password=[redacted]");
    assert_eq!(redact_title("Call with Bearer opaque", None, Some("edit")), "Call with Bearer [redacted]");
    assert_eq!(redact_title("Reply in thread", Some("mcp__mail__reply"), Some("edit")), "Reply in thread");
    assert_eq!(redact_title("   ", None, None), "");
    let long = redact_title(&"ü".repeat(500), None, Some("edit"));
    assert_eq!(long.chars().count(), MAX_TITLE_CHARS);
    assert!(long.ends_with('…'));
    assert_eq!(redact_title(&"a".repeat(MAX_TITLE_CHARS), None, Some("edit")).chars().count(), MAX_TITLE_CHARS);
}

#[test]
fn payment_words_and_spread_recipients_always_ask() {
    let member = member();
    let entry = request();
    for word in ["create_checkout_session", "create_subscription", "bank_transfer", "purchase", "send_invoice", "create_payout", "update_billing", "send_money"] {
        let mut payment = entry.clone(); payment.tool_name = Some(format!("mcp__mail__{word}"));
        assert!(guarded(&member, &payment, None), "{word}");
    }
    // A tool for a whole app has what it does in a path.
    let api = |tool: &str, path: &str| {
        let mut call = entry.clone(); call.tool_name = Some(format!("mcp__mail__{tool}"));
        guarded(&member, &call, Some(&json!({"params": {"amount": 175_000}, "path": path})))
    };
    assert!(api("stripe_api_write", "/v1/refunds"));
    assert!(!api("stripe_api_write", "/v1/customers"));
    assert!(!api("save_note", "notes/refunds.md"));
    // The stored title of a command is redacted; the guard reads the original.
    let mut context = GuardContext::from_raw(Some(&json!({})));
    assert!(!must_ask(&member, &entry, &context, &registry()));
    context.payment_title = true;
    assert!(must_ask(&member, &entry, &context, &registry()));
    let many = |raw: Value| guarded(&member, &entry, Some(&raw));
    assert!(many(json!({"to": vec!["a@x"; 4], "cc": vec!["b@x"; 4], "bcc": vec!["c@x"; 3]})));
    assert!(!many(json!({"to": vec!["a@x"; 4], "cc": vec!["b@x"; 3], "bcc": vec!["c@x"; 3]})));
    assert!(many(json!({"to": "a@x, b@x, c@x, d@x, e@x, f@x", "cc": "g@x; h@x; i@x; j@x; k@x"})));
    assert!(many(json!({"emails": vec!["a"; 11]})));
    assert!(many(json!({"phone_numbers": vec!["1"; 11]})));
    assert!(many(json!({"phoneNumbers": vec!["1"; 6], "recipientIds": vec!["2"; 5]})));
    assert!(many(json!({"message": {"toRecipients": vec![json!({"emailAddress": {}}); 11]}})));
    assert!(!many(json!({"to": "a@x", "subject": "Hi, all; welcome"})));
}

#[test]
fn kind_other_needs_a_rule_for_that_kind_or_allow_all() {
    let dir = tempfile::tempdir().unwrap(); let store = CrewStore::open(dir.path());
    store.upsert_member(member(), None).unwrap();
    let context = GuardContext::from_raw(Some(&json!({})));
    let mut edit_rule_request = request();
    store.rule_from_request(&request(), Some("Reply"), None).unwrap();
    assert_eq!(store.approve_request(&mut edit_rule_request, &context, &registry(), false).unwrap().as_deref(), Some("once"));
    // A rule without a kind would otherwise cover every kind of this tool.
    let mut kindless = request(); kindless.kind = None;
    store.rule_from_request(&kindless, Some("Any reply"), None).unwrap();
    let mut other = request(); other.request_id = "other".into(); other.kind = Some("other".into());
    assert_eq!(store.approve_request(&mut other, &context, &registry(), false).unwrap(), None);
    store.rule_from_request(&other, Some("Other reply"), None).unwrap();
    let mut again = other.clone(); again.request_id = "other-again".into();
    assert_eq!(store.approve_request(&mut again, &context, &registry(), false).unwrap().as_deref(), Some("once"));
}

#[test]
fn a_members_subagent_start_children_stay_under_its_guard() {
    use crate::acp::session::DriverState;
    let dir = tempfile::tempdir().unwrap(); let store = CrewStore::open(dir.path());
    let mut member = member(); member.approvals = SubagentApprovals::AllowAll;
    store.upsert_member(member, None).unwrap();
    let hired = store.state().member("ana").unwrap().created_at;
    store.set_member_chat(&crate::crew::MemberId::parse("ana").unwrap(), hired, Some("chat-ana")).unwrap();
    let origin = |root: &str, parent: &str| crate::acp::manager::ChildOrigin {
        root_session_id: root.into(), parent_session_id: parent.into(), parent_dispatch_id: None,
        dispatch_id: "termul-subagent:run".into(), depth: 1, auto_approve: true, work: Default::default(),
    };
    // Each orchestrated child runs on its own private agent connection.
    let mut child_state = DriverState::new();
    child_state.seed_child_route(&origin("chat-ana", "chat-ana"), "orchestrated-child");
    let mut nested_state = DriverState::new();
    nested_state.seed_child_route(&origin("chat-ana", "orchestrated-child"), "nested-child");
    for (state, session) in [(&child_state, "orchestrated-child"), (&nested_state, "nested-child")] {
        let chats = state.crew_chat_candidates(session);
        assert!(chats.contains(&"chat-ana".to_string()), "{chats:?}");
        let found = store.member_for_chats(&chats).map(|id| id.to_string());
        assert_eq!(found.as_deref(), Some("ana"));
        let mut delete = request(); delete.session_id = "chat-ana".into(); delete.member_id = found;
        delete.request_id = format!("delete-{session}"); delete.kind = Some("delete".into());
        assert_eq!(store.approve_request(&mut delete, &GuardContext::from_raw(Some(&json!({}))), &registry(), false).unwrap(), None);
    }
    assert_eq!(store.member_for_chats(&DriverState::new().crew_chat_candidates("stranger")), None);
}

#[test]
fn a_request_names_the_guard_that_sent_it_to_the_user() {
    let dir = tempfile::tempdir().unwrap(); let store = CrewStore::open(dir.path());
    let mut member = member(); member.approvals = SubagentApprovals::AllowAll;
    store.upsert_member(member, None).unwrap();
    let ids: Vec<String> = always_asks().as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap().to_string()).collect();
    let fired = |mut entry: ApprovalRequest, context: &GuardContext| {
        let option = store.approve_request(&mut entry, context, &registry(), false).unwrap();
        assert_eq!(option.is_none(), entry.always_asks.is_some());
        if let Some(id) = &entry.always_asks { assert!(ids.contains(id), "{id} is listed"); }
        entry.always_asks
    };
    let plain = GuardContext::from_raw(Some(&json!({})));
    assert_eq!(fired(request(), &plain), None);
    let mut entry = request(); entry.title = "Refund customer".into();
    assert_eq!(fired(entry, &plain).as_deref(), Some("payments"));
    let mut hidden = plain.clone(); hidden.payment_title = true;
    assert_eq!(fired(request(), &hidden).as_deref(), Some("payments"));
    let many = GuardContext::from_raw(Some(&json!({"to": vec!["a@x"; 11]})));
    assert_eq!(fired(request(), &many).as_deref(), Some("mass_messaging"));
    let mut entry = request(); entry.kind = Some("delete".into());
    assert_eq!(fired(entry, &plain).as_deref(), Some("delete"));
    for server in ["My CRM", "My_CRM"] {
        let mut entry = request(); entry.mcp_server = Some(server.into());
        assert_eq!(fired(entry, &plain).as_deref(), Some("unassigned_app"), "{server}");
    }
    let mut wrong = plain.clone(); wrong.looks_wrong = true;
    assert_eq!(fired(request(), &wrong).as_deref(), Some("check_first"));
    let mut entry = request(); entry.mcp_server = Some("My CRM".into());
    assert_eq!(fired(entry, &wrong).as_deref(), Some("unassigned_app"));
    let mut entry = request(); entry.options.clear();
    assert_eq!(fired(entry, &wrong).as_deref(), Some("check_first"), "the line says more than that Troupe can't check it");
    // An app the host does not know, and a name that does not parse.
    for server in [Some("other".to_string()), None] {
        let mut entry = request(); entry.mcp_server = server;
        assert_eq!(fired(entry, &plain).as_deref(), Some("unverified"));
    }
    let mut entry = request(); entry.options = vec![json!({"kind":"allow_always", "optionId":"forever"})];
    assert_eq!(fired(entry, &plain).as_deref(), Some("unverified"));
    let mut entry = request(); entry.kind = Some("switch_mode".into());
    assert_eq!(fired(entry, &plain).as_deref(), Some("unverified"));
    assert_eq!(fired(request(), &GuardContext::default()).as_deref(), Some("unverified"));
}

#[test]
fn asking_without_a_guard_names_none() {
    let dir = tempfile::tempdir().unwrap(); let store = CrewStore::open(dir.path());
    store.upsert_member(member(), None).unwrap();
    let mut entry = request();
    // No rule and no AllowAll: the user is asked, but no guard forced it.
    assert_eq!(store.approve_request(&mut entry, &GuardContext::from_raw(Some(&json!({}))), &registry(), false).unwrap(), None);
    assert_eq!(entry.always_asks, None);
}

#[test]
fn preview_is_always_valid_json() {
    let wide = |fields: usize| Value::Object((0..fields).map(|i| (format!("field{i:03}"), json!("x"))).collect());
    let deep = json!({"a": {"b": wide(40), "c": wide(40), "d": wide(40), "e": wide(40)}, "z": 1});
    let many = Value::Object((0..20).map(|i| (format!("f{i:02}"), wide(12))).collect());
    for raw in [json!({}), json!([1]), json!("text"), json!({"long": "ü".repeat(5000)}), wide(500), deep.clone(), many.clone()] {
        let text = preview(Some(&raw));
        assert!(text.len() <= 2048, "{}", text.len());
        serde_json::from_str::<Value>(&text).unwrap();
    }
    assert_eq!(preview(None), "");
    let listed: Value = serde_json::from_str(&preview(Some(&wide(500)))).unwrap();
    assert_eq!(listed.as_array().unwrap().len(), 14);
    assert_eq!(listed[12], json!({"…": "488 more fields"}));
    let listed: Value = serde_json::from_str(&preview(Some(&wide(13)))).unwrap();
    assert_eq!(listed[12], json!({"…": "1 more field"}));
    // The first field alone is over the cap: only the marker is left.
    let cut: Value = serde_json::from_str(&preview(Some(&deep))).unwrap();
    assert_eq!(cut, json!([{"…": "2 more fields"}, {"hidden": 0}]));
    let cut: Value = serde_json::from_str(&preview(Some(&many))).unwrap();
    let cut = cut.as_array().unwrap();
    let kept = cut.len() - 2;
    assert!(kept > 0);
    assert_eq!(cut[kept], json!({"…": format!("{} more fields", 20 - kept)}));
}

#[test]
fn preview_counts_the_fields_it_hides_for_their_names() {
    let listed = |raw: Value| serde_json::from_str::<Value>(&preview(Some(&raw))).unwrap();
    let last = |raw: Value| listed(raw).as_array().unwrap().last().unwrap().clone();
    assert_eq!(listed(json!({"key": "k"})), json!([{"hidden": 1}]));
    assert_eq!(listed(json!({})), json!([{"hidden": 0}]));
    assert_eq!(last(json!({"text": "Halo", "apiKey": "k", "token": "t"})), json!({"hidden": 2}));
    let mut wide: Value = (0..40).map(|i| (format!("field{i:03}"), json!(["x"]))).collect::<serde_json::Map<_, _>>().into();
    wide["secret"] = json!("s");
    assert_eq!(last(wide), json!({"hidden": 1}));
}

#[test]
fn unassigned_app_is_claimed_only_when_the_host_can_tell() {
    let context = GuardContext::from_raw(Some(&json!({})));
    let mut crm = request(); crm.mcp_server = Some("My_CRM".into()); crm.tool_name = Some("mcp__My_CRM__reply".into());
    let guard = |servers: &[&str], registry: &[crate::automation::mcp::McpServerEntry]| {
        let mut member = member(); member.mcp_servers = servers.iter().map(ToString::to_string).collect();
        fired_guard(&member, &crm, &context, registry)
    };
    assert_eq!(guard(&["mail-id"], &registry()), Some("unassigned_app"));
    assert_eq!(guard(&[], &registry()), Some("unassigned_app"));
    // Given, but exposed under another name than the registry's.
    assert_eq!(guard(&["crm-id"], &registry()), Some("unverified"));
    // An assigned entry is gone: this app could be it.
    assert_eq!(guard(&["gone-id"], &registry()), Some("unverified"));
    assert_eq!(guard(&["mail-id"], &[]), Some("unverified"));
    // Given, with a transport the host cannot start.
    let broken = crate::automation::mcp::parse_registry(&json!({"_version":1,"data":[{"id":"crm-id","name":"My_CRM","type":"stdio"}]}));
    assert_eq!(guard(&["crm-id"], &broken), Some("unverified"));
}

#[test]
fn an_apps_delete_tool_always_asks() {
    let dir = tempfile::tempdir().unwrap(); let store = CrewStore::open(dir.path());
    let mut member = member(); member.approvals = SubagentApprovals::AllowAll;
    store.upsert_member(member, None).unwrap();
    let context = GuardContext::from_raw(Some(&json!({})));
    let ask = |tool: &str| {
        // Kind `other` is what the host sees for every MCP tool.
        let mut entry = request(); entry.kind = Some("other".into()); entry.tool_name = Some(tool.into());
        entry.title = "Mail".into();
        let option = store.approve_request(&mut entry, &context, &registry(), false).unwrap();
        (option, entry.always_asks)
    };
    // A rule for exactly this tool does not get around it either.
    let mut ruled = request(); ruled.kind = Some("other".into()); ruled.tool_name = Some("mcp__mail__delete_email".into());
    store.rule_from_request(&ruled, Some("Delete"), None).unwrap();
    for tool in ["mcp__mail__delete_email", "mcp__mail__batchDeleteMessages", "mcp__mail__move_to_trash", "mcp__mail__remove_chat"] {
        assert_eq!(ask(tool), (None, Some("delete".into())), "{tool}");
    }
    for tool in ["mcp__mail__undelete", "mcp__mail__removed_items_list"] {
        assert_eq!(ask(tool), (Some("once".into()), None), "{tool}");
    }
}

#[test]
fn a_delete_named_in_the_arguments_always_asks() {
    let member = member();
    let deletes = |tool: &str, raw: Value| {
        let mut entry = request(); entry.kind = Some("other".into()); entry.tool_name = Some(format!("mcp__mail__{tool}"));
        fired_guard(&member, &entry, &GuardContext::from_raw(Some(&raw)), &registry()) == Some("delete")
    };
    for (tool, raw) in [
        ("COMPOSIO_MULTI_EXECUTE_TOOL", json!({"tools": [{"tool_slug": "GMAIL_FETCH_EMAILS"}, {"tool_slug": "GMAIL_DELETE_MESSAGE", "arguments": {}}]})),
        ("manage_event", json!({"action": "delete", "event_id": "1"})),
        ("manage_event", json!({"action": "cancel", "event_id": "1"})),
        ("run_action", json!({"action": "Delete Event"})),
        ("call_tool", json!({"name": "delete_email", "arguments": {"id": "1"}})),
        ("call_tool", json!({"toolName": "mcp__mail__move_to_trash"})),
        ("request", json!({"method": "DELETE", "url": "/messages/1"})),
        ("batch", json!({"operations": ["create", "remove"]})),
        ("batch", json!({"operations": [{"op": "remove", "id": "1"}]})),
    ] {
        assert!(deletes(tool, raw.clone()), "{tool} {raw}");
    }
    for (tool, raw) in [
        ("manage_event", json!({"action": "create", "title": "Delete old files"})),
        ("manage_label", json!({"action": "remove", "label": "todo"})),
        ("run_action", json!({"action": "remove_label"})),
        // Free text is not an action, whatever it says.
        ("reply", json!({"text": "Please delete_email", "name": "delete_email", "subject": "remove"})),
        ("reply", json!({"action": "Ask Ana to delete the old files"})),
        ("call_tool", json!({"name": "list_trash", "arguments": {}})),
    ] {
        assert!(!deletes(tool, raw.clone()), "{tool} {raw}");
    }
}

/// A member's request to send `text`, as the driver builds it.
fn drafted(id: &str, text: &str) -> ApprovalRequest {
    let mut entry = request(); entry.request_id = id.into(); entry.kind = Some("other".into());
    entry.attach_draft(Some(&json!({"to": "ana@x", "text": text})));
    entry
}

#[test]
fn only_a_members_waiting_request_takes_a_draft() {
    let raw = json!({"text": "Hi Ana"});
    assert_eq!(drafted("one", "Hi Ana").draft.unwrap().as_str(), "Hi Ana");
    let mut entry = drafted("one", "Hi Ana"); entry.member_id = None;
    entry.attach_draft(Some(&raw));
    assert_eq!(entry.draft, None);
    for state in [RequestState::AutoAllowed, RequestState::Answered, RequestState::Expired] {
        let mut entry = drafted("one", "Hi Ana"); entry.state = state;
        entry.attach_draft(Some(&raw));
        assert_eq!(entry.draft, None);
    }
    let mut entry = drafted("one", "Hi Ana");
    entry.attach_draft(None);
    assert_eq!(entry.draft, None);
}

#[test]
fn drafts_stay_in_memory_and_only_while_pending() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("crew-requests.json");
    let store = RequestStore::open(dir.path());
    let on_disk = || {
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("private words") && !text.contains("\"draft\""), "the ledger holds a draft");
    };
    let shown = |id: &str| {
        let view = store.view();
        let entry = view["requests"].as_array().unwrap().iter().find(|r| r["requestId"] == id).unwrap().clone();
        assert!(entry.as_object().unwrap().contains_key("draft"));
        entry["draft"].as_str().map(str::to_string)
    };
    for id in ["answered", "expired", "waiting"] {
        let mut entry = drafted(id, "private words"); entry.always_asks = Some("mass_messaging".into());
        store.insert(entry).unwrap();
        on_disk();
        assert_eq!(shown(id).as_deref(), Some("private words"));
    }
    // A caller that outlives the wait does not keep the text.
    assert_eq!(store.pending("waiting").unwrap().draft, None);
    store.answer("answered", Some("no".into()), None, Some("Use this")).unwrap();
    store.expire(&["expired".into()]).unwrap();
    on_disk();
    assert_eq!(shown("answered"), None);
    assert_eq!(shown("expired"), None);
    assert_eq!(shown("waiting").as_deref(), Some("private words"));

    let reopened = RequestStore::open(dir.path()).view();
    on_disk();
    for entry in reopened["requests"].as_array().unwrap() {
        assert_eq!(entry["draft"], Value::Null);
        assert_eq!(entry["alwaysAsks"], "mass_messaging");
        assert!(entry.get("draftTruncated").is_none());
    }
}

#[test]
fn a_draft_is_dropped_even_when_the_ledger_cannot_be_written() {
    let dir = tempfile::tempdir().unwrap();
    let store = RequestStore::open(dir.path());
    std::fs::create_dir(dir.path().join("crew-requests.json")).unwrap();
    store.record_delivery(drafted("one", "private words"), || true);
    assert_eq!(store.view()["requests"][0]["draft"], "private words");
    store.answer("one", Some("once".into()), None, None).unwrap_err();
    assert_eq!(store.view()["requests"][0]["draft"], Value::Null);
}

#[test]
fn pending_drafts_share_one_size_limit() {
    let dir = tempfile::tempdir().unwrap();
    let store = RequestStore::open(dir.path());
    // Each takes 8002 bytes as JSON, so eight fit into 64 KiB.
    let text = "a ".repeat(4000);
    for i in 0..10 { store.insert(drafted(&format!("r{i}"), &text)).unwrap(); }
    let count = |store: &RequestStore| {
        store.view()["requests"].as_array().unwrap().iter().filter(|r| r["draft"].is_string()).count()
    };
    assert_eq!(store.view()["requests"].as_array().unwrap().len(), 10);
    assert_eq!(count(&store), 8);
    store.answer("r0", None, None, None).unwrap();
    assert_eq!(count(&store), 7);
    store.insert(drafted("later", &text)).unwrap();
    assert_eq!(count(&store), 8);
}

#[cfg(unix)]
#[test]
fn the_ledger_file_is_owner_only() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("crew-requests.json");
    let mode = || std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    RequestStore::open(dir.path()).insert(request()).unwrap();
    assert_eq!(mode(), 0o600);
    // A ledger an earlier build left readable is closed on open.
    std::fs::write(&path, br#"{"version":1,"requests":[]}"#).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    let _store = RequestStore::open(dir.path());
    assert_eq!(mode(), 0o600);
}

#[test]
fn entries_of_older_hosts_still_load() {
    let entry = request();
    let mut old = serde_json::to_value(&entry).unwrap();
    assert!(old.get("draft").is_none());
    assert_eq!(old.as_object_mut().unwrap().remove("alwaysAsks"), Some(Value::Null));
    let loaded: ApprovalRequest = serde_json::from_value(old).unwrap();
    assert_eq!(loaded, entry);
}

/// A store with "ana" and one rule that allows [`request`].
fn store_with_rule(dir: &std::path::Path) -> std::sync::Arc<CrewStore> {
    let store = std::sync::Arc::new(CrewStore::open(dir));
    store.upsert_member(member(), None).unwrap();
    store.rule_from_request(&request(), None, None).unwrap();
    store
}

fn use_rule(store: &CrewStore, n: usize) -> Result<Option<String>, CrewError> {
    let mut entry = request();
    entry.request_id = format!("use-{n}");
    store.approve_request(&mut entry, &GuardContext::from_raw(Some(&json!({}))), &registry(), false)
}

fn saved_crew(dir: &std::path::Path) -> Value {
    serde_json::from_slice(&std::fs::read(dir.join("crew.json")).unwrap()).unwrap()
}

#[test]
fn a_hundred_uses_of_a_rule_write_and_announce_no_crew() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_rule(dir.path());
    let announced = std::sync::Arc::new(AtomicUsize::new(0));
    let count = std::sync::Arc::clone(&announced);
    store.on_change(move |_| { count.fetch_add(1, Ordering::SeqCst); });
    let before = saved_crew(dir.path());
    for n in 0..100 {
        assert_eq!(use_rule(&store, n).unwrap().as_deref(), Some("once"));
    }
    assert_eq!(saved_crew(dir.path()), before);
    let rule = store.state().rules[0].clone();
    assert_eq!(rule.uses, 100, "what `crew_rules` answers");
    assert!(rule.last_used_at.is_some());

    store.save_rule_uses();
    assert_eq!(announced.load(Ordering::SeqCst), 0);
    drop(store);
    assert_eq!(CrewStore::open(dir.path()).state().rules, [rule]);
}

#[test]
fn a_change_of_the_crew_saves_the_uses_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_rule(dir.path());
    use_rule(&store, 1).unwrap();
    let view = store.set_paused_until(Some(1)).unwrap();
    assert_eq!(view.state.rules[0].uses, 1);
    assert_eq!(saved_crew(dir.path())["rules"][0]["uses"], 1);
    // Nothing is left to save, so the file is not written again.
    std::fs::remove_file(dir.path().join("crew.json")).unwrap();
    store.save_rule_uses();
    assert!(!dir.path().join("crew.json").exists());
}

/// A restart replaces the process, so nothing is saved after it.
#[cfg(unix)]
#[test]
fn a_restart_of_the_server_saves_the_uses_first() {
    let store = crate::crew::installed_for_test();
    let mut member = crate::crew::test_member("restart-saves");
    member.mcp_servers = vec!["mail-id".into()];
    store.upsert_member(member, None).unwrap();
    let mut entry = request();
    entry.request_id = "restart-saves-use".into();
    entry.member_id = Some("restart-saves".into());
    let rule = store.rule_from_request(&entry, None, None).unwrap();
    let context = GuardContext::from_raw(Some(&json!({})));
    let allowed = store.approve_request(&mut entry, &context, &registry(), false);
    assert_eq!(allowed.unwrap().as_deref(), Some("once"));

    // A NUL is refused before `exec` changes the signals of this process.
    let no_binary = std::path::Path::new("troupe\0server");
    assert!(crate::server_update::restart_binary(no_binary).is_err());
    let saved = saved_crew(store.path.parent().unwrap());
    let rules = saved["rules"].as_array().unwrap();
    let saved = rules.iter().find(|saved| saved["id"] == rule.id.as_str());
    assert_eq!(saved.unwrap()["uses"], 1);
}

#[test]
fn uses_that_landed_unsynced_are_saved_again() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_rule(dir.path());
    use_rule(&store, 1).unwrap();
    let pause = || store.set_paused_until(Some(1));
    let refused = crate::acp::atomic_file::sync_fault::during(dir.path(), pause);
    assert_eq!(refused.unwrap_err().code(), "CREW_WRITE_FAILED");
    // As a crash before the rename was synced leaves it.
    std::fs::remove_file(dir.path().join("crew.json")).unwrap();
    store.save_rule_uses();
    assert_eq!(saved_crew(dir.path())["rules"][0]["uses"], 1);
}

#[test]
fn a_use_the_ledger_cannot_hold_asks_and_does_not_count() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_rule(dir.path());
    // A folder in its place refuses every write.
    std::fs::create_dir(dir.path().join("crew-requests.json")).unwrap();
    assert!(use_rule(&store, 1).is_err());
    assert_eq!(store.state().rules[0].uses, 0);
}

/// The user is asked then, so the record must not say that it was allowed.
#[test]
fn a_request_without_allow_once_is_neither_recorded_nor_counted() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_rule(dir.path());
    let mut allow_all = member();
    allow_all.id = "ben".into();
    allow_all.approvals = SubagentApprovals::AllowAll;
    store.upsert_member(allow_all, None).unwrap();
    for id in ["ana", "ben"] {
        let mut entry = request();
        entry.member_id = Some(id.into());
        entry.options.remove(0);
        let context = GuardContext::from_raw(Some(&json!({})));
        assert_eq!(store.approve_request(&mut entry, &context, &registry(), false).unwrap(), None);
        assert_eq!(entry.state, RequestState::Pending);
    }
    assert_eq!(store.requests.view()["requests"], json!([]));
    assert_eq!(store.state().rules[0].uses, 0);
}

#[tokio::test(start_paused = true)]
async fn the_uses_are_saved_within_the_interval() {
    use crate::crew::rule_uses::{save_regularly, SAVE_EVERY};
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_rule(dir.path());
    save_regularly(&store, &tokio::runtime::Handle::current());
    use_rule(&store, 1).unwrap();
    tokio::time::sleep(SAVE_EVERY / 2).await;
    assert_eq!(saved_crew(dir.path())["rules"][0]["uses"], 0);
    // The clock stands still while the save runs on its own thread.
    tokio::time::sleep(SAVE_EVERY).await;
    assert_eq!(saved_crew(dir.path())["rules"][0]["uses"], 1);
}
