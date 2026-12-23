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

#[test]
fn the_hosts_own_tools_are_allowed_once_and_leave_no_entry() {
    let (_dir, store) = store(SubagentApprovals::Ask);
    let decide = |tool: Option<&str>,
                  context: &GuardContext,
                  registry: &[crate::automation::mcp::McpServerEntry]| {
        let mut entry = request();
        entry.kind = Some("other".into());
        entry.tool_name = tool.map(str::to_string);
        entry.mcp_server = tool.and_then(mcp_server);
        let option = store
            .approve_request(&mut entry, context, registry, true)
            .unwrap();
        assert_eq!(entry.state, RequestState::Pending);
        option
    };
    // Also without the arguments, and with words a guard looks for.
    for context in [
        plain(),
        GuardContext::default(),
        GuardContext {
            payment_title: true,
            ..plain()
        },
    ] {
        for tool in [
            "mcp__troupe__crew_hand_off",
            "mcp__troupe__crew_routine_propose",
        ] {
            assert_eq!(
                decide(Some(tool), &context, &registry()).as_deref(),
                Some("once"),
                "{tool}"
            );
        }
    }
    let marked = serde_json::from_value(json!({ "is_mcp_tool_call": true })).unwrap();
    let input = json!({ "server": "troupe", "tool": "crew_hand_off", "arguments": {} });
    let unnamed = GuardContext {
        mcp_call: McpCall::from_marked(Some(&marked), Some(&input)),
        ..plain()
    };
    assert_eq!(decide(None, &unnamed, &registry()).as_deref(), Some("once"));
    // A name the agent gives is the one that counts.
    assert_eq!(
        decide(Some("mcp__mail__reply"), &unnamed, &registry()),
        None
    );

    for tool in [
        "mcp__troupe__browser",
        "mcp__mail__crew_hand_off",
        "crew_hand_off",
    ] {
        assert_eq!(decide(Some(tool), &plain(), &registry()), None, "{tool}");
    }
    let taken = crate::automation::mcp::parse_registry(&json!({"_version":1,"data":[
        {"id":"mine","name":"troupe","command":"my-mcp"},
    ]}));
    assert_eq!(
        decide(Some("mcp__troupe__crew_hand_off"), &plain(), &taken),
        None
    );
    assert_eq!(store.requests.view()["requests"], json!([]));

    let mut forever = request();
    forever.tool_name = Some("mcp__troupe__crew_hand_off".into());
    forever.options = vec![json!({"kind":"allow_always","optionId":"forever"})];
    assert_eq!(
        store
            .approve_request(&mut forever, &plain(), &registry(), false)
            .unwrap(),
        None
    );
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
