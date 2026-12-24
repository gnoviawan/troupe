#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What a group's word on a turn and the host's own tools change in the
//! decision about one request.

use super::tests::{member, registry, request};
use super::*;

fn plain() -> GuardContext {
    GuardContext::from_raw(Some(&json!({})))
}

fn store(approvals: SubagentApprovals) -> (tempfile::TempDir, CrewStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    let mut member = member();
    member.approvals = approvals;
    store.upsert_member(member, None).unwrap();
    (dir, store)
}

#[test]
fn a_group_that_asks_outranks_allow_all_but_not_a_rule_and_a_guard_outranks_all() {
    use SubagentApprovals::{AllowAll, Ask};
    // (the member, the group asks, a saved rule, allowed without the user)
    let cases = [
        (Ask, false, false, false),
        (Ask, false, true, true),
        (Ask, true, false, false),
        (Ask, true, true, true),
        (AllowAll, false, false, true),
        (AllowAll, false, true, true),
        (AllowAll, true, false, false),
        (AllowAll, true, true, true),
    ];
    for (approvals, asks_first, rule, allowed) in cases {
        let case = format!("{approvals:?}, group asks {asks_first}, rule {rule}");
        let (_dir, store) = store(approvals);
        if rule {
            store.rule_from_request(&request(), None, None).unwrap();
        }
        let mut entry = request();
        let option = store
            .approve_request(&mut entry, &plain(), &registry(), asks_first)
            .unwrap();
        assert_eq!(option.as_deref(), allowed.then_some("once"), "{case}");
        assert_eq!(entry.always_asks, None, "{case}");

        let mut payment = request();
        payment.request_id = "payment".into();
        payment.title = "Refund customer".into();
        let option = store
            .approve_request(&mut payment, &plain(), &registry(), asks_first)
            .unwrap();
        assert_eq!(option, None, "{case}, guarded");
        assert_eq!(payment.always_asks.as_deref(), Some("payments"), "{case}");
    }
}

/// A request of the member for one tool of its app, of the kind apps report.
fn call(tool: &str) -> ApprovalRequest {
    ApprovalRequest {
        kind: Some("other".into()),
        title: "Work on mail".into(),
        tool_name: Some(format!("mcp__mail__{tool}")),
        ..request()
    }
}

#[test]
fn a_rule_from_an_offer_never_covers_a_call_that_may_do_more_than_it_says() {
    // (the tool, the arguments, whether a rule from an offer covers the call)
    // What the host recognises as harmless is tested in `harmless_tests`.
    let calls = [
        ("label_mail", json!({ "id": 1 }), true),
        ("create_event", json!({ "title": "Lunch" }), true),
        ("create_event", json!({ "attendees": ["mia@x"] }), false),
        (
            "create_event",
            json!({ "attendee_emails": ["mia@x"] }),
            false,
        ),
        ("read_rows", json!({ "sql_query": "DELETE FROM a" }), false),
        ("label_mail", json!("{\"id\": 1}"), false),
        ("kirim_pesan", json!({}), false),
        ("reply", json!({}), false),
        ("run_command", json!({ "command": "ls" }), false),
        // One yes to such a tool says nothing about the next call.
        ("label_mail", json!({ "action": "archive" }), false),
        ("manage_messages", json!({ "action": "list" }), false),
        (
            "run_tool",
            json!({ "tool_slug": "GMAIL_CREATE_DRAFT" }),
            false,
        ),
    ];
    for (tool, arguments, covered) in calls {
        for offered in [true, false] {
            let case = format!("{tool} {arguments}, offered {offered}");
            let (_dir, store) = store(SubagentApprovals::Ask);
            let made = if offered {
                store.save_rule(&call(tool), "A rule", None, true)
            } else {
                store.rule_from_request(&call(tool), None, None)
            };
            assert_eq!(made.unwrap().offered, offered, "{case}");
            let mut entry = call(tool);
            let context = GuardContext::from_raw(Some(&arguments));
            let option = store
                .approve_request(&mut entry, &context, &registry(), false)
                .unwrap();
            assert_eq!(entry.always_asks, None, "{case}");
            // A yes to such a call offers nothing either.
            assert_eq!(entry.beyond_offer, !covered, "{case}");
            // What a person allowed by hand stays as it is.
            assert_eq!(option.is_some(), covered || !offered, "{case}");
        }
    }
}

#[test]
fn a_guard_reads_the_name_with_the_apps_own_in_front() {
    let (_dir, store) = store(SubagentApprovals::Ask);
    let mut entry = ApprovalRequest {
        tool_name: Some("mcp__trash__trash_create_note".into()),
        mcp_server: Some("trash".into()),
        ..call("create_note")
    };
    store.save_rule(&entry, "A rule", None, true).unwrap();
    let option = store.approve_request(&mut entry, &plain(), &registry(), false);
    assert_eq!(option.unwrap(), None);
    assert!(!entry.beyond_offer, "the rest of the name is harmless");
    assert_eq!(entry.always_asks.as_deref(), Some("delete"));
}

#[test]
fn a_rule_from_an_offer_covers_a_file_only_in_the_chats_own_folder() {
    for tool in ["Read", "Edit", "Write"] {
        let request = ApprovalRequest {
            kind: Some(if tool == "Read" { "read" } else { "edit" }.into()),
            title: tool.into(),
            tool_name: Some(tool.into()),
            mcp_server: None,
            ..request()
        };
        for (offered, in_own_folder) in [(true, true), (true, false), (false, true), (false, false)]
        {
            let (_dir, store) = store(SubagentApprovals::Ask);
            store.save_rule(&request, tool, None, offered).unwrap();
            let context = GuardContext {
                in_own_folder,
                ..GuardContext::from_raw(Some(&json!({ "file_path": "/a.md" })))
            };
            let mut entry = request.clone();
            let option = store.approve_request(&mut entry, &context, &registry(), false);
            let case = format!("{tool}, offered {offered}, own folder {in_own_folder}");
            // A yes to a file elsewhere offers nothing either.
            assert_eq!(entry.beyond_offer, !in_own_folder, "{case}");
            assert_eq!(
                option.unwrap().is_some(),
                in_own_folder || !offered,
                "{case}"
            );
        }
    }
}

#[test]
fn a_rule_a_person_makes_again_by_hand_is_no_offer_any_more() {
    let (_dir, store) = store(SubagentApprovals::Ask);
    let first = store.save_rule(&request(), "Reply", None, true).unwrap();
    let again = store.rule_from_request(&request(), None, None).unwrap();
    assert_eq!((again.id, again.offered), (first.id, false));
    assert_eq!(store.state().rules.len(), 1);
}

#[test]
fn a_rule_that_allowed_something_is_on_the_entry_and_what_no_offer_covers_only_in_the_file() {
    let (dir, store) = store(SubagentApprovals::AllowAll);
    let decide = |request_id: &str| {
        let mut entry = request();
        entry.request_id = request_id.into();
        store
            .approve_request(&mut entry, &plain(), &registry(), false)
            .unwrap();
        entry.rule_id
    };
    assert_eq!(decide("by-the-setting"), None);
    let rule = store.rule_from_request(&request(), None, None).unwrap().id;
    let record = || std::fs::read(dir.path().join("crew.json")).unwrap();
    let before = record();
    assert_eq!(decide("by-the-rule"), Some(rule.clone()));
    assert_eq!(store.state().rules[0].uses, 1);
    assert_eq!(record(), before, "a use alone does not write the crew");

    let view = store.requests.view();
    let shown = view["requests"].as_array().unwrap();
    let entry = |id: &str| shown.iter().find(|entry| entry["requestId"] == id).unwrap();
    assert_eq!(entry("by-the-rule")["ruleId"], rule);
    assert_eq!(entry("by-the-setting").get("ruleId"), None);
    assert!(shown.iter().all(|entry| entry.get("beyondOffer").is_none()));
    let file = std::fs::read_to_string(dir.path().join("crew-requests.json")).unwrap();
    let saved: Value = serde_json::from_str(&file).unwrap();
    assert_eq!(saved["requests"][0]["beyondOffer"], true, "a reply sends");
    assert_eq!(saved["requests"][1]["ruleId"], rule);
}

#[test]
fn the_hosts_own_tools_are_allowed_once_and_leave_no_entry() {
    let (_dir, store) = store(SubagentApprovals::Ask);
    let decide = |context: GuardContext| {
        let mut entry = request();
        entry.kind = Some("other".into());
        entry.tool_name = Some("mcp__troupe__crew_hand_off".into());
        entry.mcp_server = Some("troupe".into());
        let option = store
            .approve_request(&mut entry, &context, &registry(), true)
            .unwrap();
        assert_eq!(entry.state, RequestState::Pending);
        option
    };
    // Also without the arguments, and with words a guard looks for.
    for (context, payment_title) in [
        (plain(), false),
        (GuardContext::default(), false),
        (plain(), true),
    ] {
        let own = GuardContext {
            own_tool: true,
            payment_title,
            ..context
        };
        assert_eq!(decide(own).as_deref(), Some("once"));
    }
    // The name alone is not enough.
    assert_eq!(decide(plain()), None);
    assert_eq!(store.requests.view()["requests"], json!([]));

    let mut forever = request();
    forever.options = vec![json!({"kind":"allow_always","optionId":"forever"})];
    let own = GuardContext {
        own_tool: true,
        ..plain()
    };
    let option = store.approve_request(&mut forever, &own, &registry(), false);
    assert_eq!(option.unwrap(), None);
}

#[test]
fn an_entry_keeps_its_turn_and_one_without_a_turn_loads() {
    let dir = tempfile::tempdir().unwrap();
    let mut entry = request();
    entry.turn_id = Some("crew-turn-1".into());
    let store = crate::crew::requests::RequestStore::open(dir.path());
    store.insert(entry).unwrap();
    let mut older = request();
    older.request_id = "older".into();
    store.insert(older).unwrap();

    let view = crate::crew::requests::RequestStore::open(dir.path()).view();
    let turn_of = |id: &str| {
        let requests = view["requests"].as_array().unwrap();
        requests
            .iter()
            .find(|request| request["requestId"] == id)
            .unwrap()
            .get("turnId")
            .cloned()
    };
    assert_eq!(turn_of("permission-one"), Some(json!("crew-turn-1")));
    assert_eq!(turn_of("older"), None);
}
