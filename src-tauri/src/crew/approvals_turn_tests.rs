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

/// A request to run a command, as agents name their shell.
fn command(tool: &str, kind: &str) -> ApprovalRequest {
    ApprovalRequest {
        kind: Some(kind.into()),
        title: "ls".into(),
        tool_name: Some(tool.into()),
        mcp_server: None,
        ..request()
    }
}

#[test]
fn in_work_a_member_began_alone_only_a_rule_for_what_is_harmless_passes() {
    use SubagentApprovals::{AllowAll, Ask};
    // (the request, the arguments, whether a guard fires, whether it asks in
    // such work also with a rule)
    let ls = json!({ "command": "ls" });
    let tools = [
        (call("create_draft"), json!({}), false, false),
        (
            call("label_mail"),
            json!({ "action": "archive" }),
            false,
            false,
        ),
        (call("send_mail"), json!({}), false, true),
        (call("forward_mail"), json!({}), false, true),
        (
            call("manage_mail"),
            json!({ "action": "send" }),
            false,
            true,
        ),
        (call("delete_draft"), json!({}), true, false),
        (call("create_post"), json!({}), true, true),
        (command("Bash", "execute"), ls.clone(), false, true),
        (command("shell", "other"), ls.clone(), false, true),
        // Only the kind tells, or only the arguments.
        (command("Go", "execute"), json!({}), false, true),
        (call("label_mail"), ls.clone(), false, true),
        (call("run_command"), ls, false, true),
        (
            call("manage_mail"),
            json!({ "action": "run_script" }),
            false,
            true,
        ),
        (call("browser_click"), json!({ "ref": "e1" }), false, true),
        (
            call("computer"),
            json!({ "action": "left_click" }),
            false,
            true,
        ),
        (call("create_event"), json!({}), false, false),
        (
            call("create_event"),
            json!({ "attendees": ["mia@x"] }),
            false,
            true,
        ),
        // A web address can carry text out.
        (command("WebFetch", "fetch"), json!({}), false, true),
        (
            call("load_page"),
            json!({ "url": "https://x" }),
            false,
            true,
        ),
        (call("save_note"), json!({ "path": "a.md" }), false, true),
        // Not in the folder of the chat, as far as the host knows.
        (
            command("Edit", "edit"),
            json!({ "file_path": "/a.md" }),
            false,
            true,
        ),
        (
            command("NotebookEdit", "other"),
            json!({ "notebook_path": "/a.ipynb" }),
            false,
            true,
        ),
        (
            call("save_note"),
            json!({ "output_file": "/root/.claude/settings.json" }),
            false,
            true,
        ),
        // Other names for who gets it, flags that send, packed arguments.
        (
            call("create_event"),
            json!({ "attendee_emails": ["mia@x"] }),
            false,
            true,
        ),
        (
            call("create_permission"),
            json!({ "user_email": "mia@x" }),
            false,
            true,
        ),
        (
            call("update_event"),
            json!({ "sendUpdates": "all" }),
            false,
            true,
        ),
        (call("create_draft"), json!({ "send": true }), false, true),
        (
            call("create_event"),
            json!({ "payload": "{\"attendees\": [\"mia\"]}" }),
            false,
            true,
        ),
        (call("get_share_link"), json!({}), false, true),
        (call("shortcut"), json!({}), false, true),
        // The arguments of a hub have to say something harmless.
        (
            call("run_tool"),
            json!({ "slug": "GITHUB_CREATE_ISSUE_COMMENT", "payload": {} }),
            false,
            true,
        ),
        (
            call("run_tool"),
            json!({ "tool": "create_note", "arguments": { "title": "Hello" } }),
            false,
            false,
        ),
    ];
    for approvals in [Ask, AllowAll] {
        for rule in [false, true] {
            for asks_first in [false, true] {
                for (asked, arguments, guard, asks) in &tools {
                    let tool = asked.tool_name.as_deref().unwrap();
                    let case = format!("{approvals:?}, rule {rule}, {tool}, group {asks_first}");
                    let (_dir, store) = store(approvals);
                    if rule {
                        store.rule_from_request(asked, None, None).unwrap();
                    }
                    let decide = |began_alone: bool| {
                        let mut entry = asked.clone();
                        let context = GuardContext {
                            began_alone,
                            ..GuardContext::from_raw(Some(arguments))
                        };
                        let option = store
                            .approve_request(&mut entry, &context, &registry(), asks_first)
                            .unwrap();
                        assert_eq!(entry.always_asks.is_some(), *guard, "{case}");
                        assert_eq!(entry.rule_id.is_some(), option.is_some() && rule, "{case}");
                        option.is_some()
                    };
                    assert_eq!(decide(true), rule && !guard && !asks, "{case}");
                    // The same call in work a person asked for.
                    let all = approvals == AllowAll && !asks_first;
                    assert_eq!(decide(false), (rule || all) && !guard, "{case}");
                }
            }
        }
    }
}

/// In work that the user wrote on their phone a rule counts as always, but none
/// for a command, whatever the tool for it is called.
#[test]
fn a_rule_for_a_command_does_not_count_in_work_from_the_phone() {
    let ls = json!({ "command": "ls" });
    for (asked, arguments, allowed) in [
        (call("create_draft"), json!({}), true),
        (command("Edit", "edit"), json!({}), true),
        (command("Bash", "execute"), ls.clone(), false),
        (command("shell", "other"), ls.clone(), false),
        (call("run_command"), ls, false),
    ] {
        let tool = asked.tool_name.as_deref().unwrap();
        let (_dir, store) = store(SubagentApprovals::Ask);
        store.rule_from_request(&asked, None, None).unwrap();
        let passes = |on_phone: bool| {
            let context = GuardContext {
                on_phone,
                ..GuardContext::from_raw(Some(&arguments))
            };
            // Such work asks first, whatever the member is set to.
            let option = store.approve_request(&mut asked.clone(), &context, &registry(), on_phone);
            option.unwrap().is_some()
        };
        assert!(passes(false), "{tool}");
        assert_eq!(passes(true), allowed, "{tool}");
    }
}

/// Work that is not from the phone, while the user has not seen what they wrote
/// there: it asks as if it were, and says why only when nothing else has it ask.
#[test]
fn unseen_words_have_a_member_ask_and_the_request_says_so_when_that_is_why() {
    use SubagentApprovals::{AllowAll, Ask};
    let mail = || (call("send_email"), json!({}));
    let ls = || (command("Bash", "execute"), json!({ "command": "ls" }));
    let talk = Talk::Member("ana".to_string());
    // (the member, the work asks anyway, a rule for it, allowed, says why)
    for (approvals, asks_anyway, (asked, raw), rule, allowed, says) in [
        (AllowAll, false, mail(), false, false, true),
        (AllowAll, false, mail(), true, true, false),
        (AllowAll, true, mail(), false, false, false),
        (Ask, false, mail(), false, false, false),
        (AllowAll, false, ls(), true, false, true),
        (Ask, false, ls(), true, false, true),
        (Ask, false, ls(), false, false, false),
    ] {
        let tool = asked.tool_name.clone().unwrap();
        let case = format!("{approvals:?}, {asks_anyway}, {tool}, {rule}");
        let (_dir, store) = store(approvals);
        if rule {
            store.rule_from_request(&asked, None, None).unwrap();
        }
        let passes = |unseen: Option<Option<Talk>>| {
            let context = GuardContext {
                unseen: unseen.map(|talk| BecauseUnseen { talk, asks_anyway }),
                ..GuardContext::from_raw(Some(&raw))
            };
            let mut asked = asked.clone();
            let asks_first = asks_anyway || context.unseen.is_some();
            let option = store.approve_request(&mut asked, &context, &registry(), asks_first);
            (option.unwrap().is_some(), asked.unseen)
        };
        let why = says.then(|| talk.clone());
        assert_eq!(passes(Some(Some(talk.clone()))), (allowed, why), "{case}");
        assert_eq!(passes(Some(None)), (allowed, None), "{case}, unreadable");
        assert_eq!(passes(None).1, None, "{case}, seen");
    }
}

/// What always asks does so with and without a look.
#[test]
fn a_request_that_always_asks_does_not_say_that_it_waits_for_a_look() {
    let (_dir, store) = store(SubagentApprovals::AllowAll);
    let mut payment = request();
    payment.title = "Refund customer".into();
    let context = GuardContext {
        unseen: Some(BecauseUnseen {
            talk: Some(Talk::Member("ana".to_string())),
            asks_anyway: false,
        }),
        ..plain()
    };
    let option = store.approve_request(&mut payment, &context, &registry(), true);
    assert_eq!(option.unwrap(), None);
    assert_eq!(payment.always_asks.as_deref(), Some("payments"));
    assert_eq!(payment.unseen, None);
}

#[test]
fn a_rule_for_a_file_tool_covers_only_the_chats_own_folder_in_work_begun_alone() {
    let (_dir, store) = store(SubagentApprovals::Ask);
    let edit = command("Edit", "edit");
    store.rule_from_request(&edit, None, None).unwrap();
    for (began_alone, in_own_folder, allowed) in [
        (true, true, true),
        (true, false, false),
        (false, false, true),
    ] {
        let context = GuardContext {
            began_alone,
            in_own_folder,
            ..GuardContext::from_raw(Some(&json!({ "file_path": "notes.md" })))
        };
        let option = store.approve_request(&mut edit.clone(), &context, &registry(), false);
        let case = format!("alone {began_alone}, own folder {in_own_folder}");
        assert_eq!(option.unwrap().is_some(), allowed, "{case}");
    }
}

/// Not even one that the user gave the member to work in.
#[tokio::test]
async fn a_folder_of_the_user_is_not_the_members_own_one() {
    let (_dir, store) = store(SubagentApprovals::Ask);
    let store = std::sync::Arc::new(store);
    let edit = command("Edit", "edit");
    store.rule_from_request(&edit, None, None).unwrap();
    let user = tempfile::tempdir().unwrap();
    let given = troupe_protocol::ws::CrewFolderAddPayload {
        member_id: "ana".into(),
        path: user.path().to_str().unwrap().into(),
        instead_of: None,
    };
    let given = store.add_folder(given).await.unwrap();
    let home = store.homes().root().join("ana").canonicalize().unwrap();
    let mut session = crate::acp::session::DriverState::new();
    session.set_session_root("chat".into(), home.clone());
    let mut decide = |call: &str, folder: &std::path::Path, began_alone: bool| {
        let file = folder.join("a.csv");
        session.note_crew_notification(&json!({ "sessionId": "chat", "update": {
            "sessionUpdate": "tool_call", "toolCallId": call, "kind": "edit", "title": "Edit",
            "status": "pending", "rawInput": { "file_path": file }, "locations": [{ "path": file }],
        }}));
        let asked = serde_json::from_value(json!({ "toolCallId": call })).unwrap();
        let mut context = session.crew_tool_details("chat", &asked).3;
        context.began_alone = began_alone;
        let option = store.approve_request(&mut edit.clone(), &context, &registry(), false);
        option.unwrap().is_some()
    };
    let folder = std::path::Path::new(&given.folders[0].path);
    assert!(decide("1", &home, true));
    assert!(!decide("2", folder, true), "it asks, as anywhere else");
    assert!(decide("3", folder, false), "the user asked for that work");
}

#[test]
fn a_rule_that_is_off_or_another_members_does_not_count_in_work_begun_alone() {
    let (_dir, store) = store(SubagentApprovals::AllowAll);
    let mut ben = member();
    ben.id = "ben".into();
    store.upsert_member(ben, None).unwrap();
    let mut of_ben = call("create_draft");
    of_ben.member_id = Some("ben".into());
    store.rule_from_request(&of_ben, None, None).unwrap();
    let own = store
        .rule_from_request(&call("create_draft"), None, None)
        .unwrap();
    let alone = GuardContext {
        began_alone: true,
        ..plain()
    };
    let decide = || {
        let mut entry = call("create_draft");
        let option = store.approve_request(&mut entry, &alone, &registry(), false);
        (option.unwrap(), entry.rule_id)
    };
    assert_eq!(decide(), (Some("once".into()), Some(own.id.clone())));
    store.change_rule(&own.id, Some(false)).unwrap();
    assert_eq!(decide(), (None, None));
    store.change_rule(&own.id, None).unwrap();
    assert_eq!(decide(), (None, None));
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

/// The answer is still on its way. What else the member asks meanwhile goes to
/// the user, and an answer that does not count leaves nothing behind.
#[test]
fn a_rule_lets_nothing_through_before_its_answer_counted() {
    let (_dir, store) = store(SubagentApprovals::Ask);
    let is_allowed = |request_id: &str| {
        let mut entry = request();
        entry.request_id = request_id.into();
        let option = store.approve_request(&mut entry, &plain(), &registry(), false);
        option.unwrap().is_some()
    };
    let new = store.save_rule_off(&request(), None, None).unwrap();
    let new = new.expect("a new rule");
    assert!(!is_allowed("meanwhile"));
    store.drop_rule_left_off(&new).unwrap();
    assert!(store.state().rules.is_empty());

    let new = store.save_rule_off(&request(), None, None).unwrap();
    let rule = store.rule_from_request(&request(), None, None).unwrap();
    assert_eq!(new.as_ref(), Some(&rule.id));
    assert!(is_allowed("afterwards"));
    // Another device was too late with the same answer.
    assert_eq!(store.save_rule_off(&request(), None, None).unwrap(), None);
    store.drop_rule_left_off(&rule.id).unwrap();
    assert!(is_allowed("still"));

    // One that somebody turned off stays off until the answer counted.
    store.change_rule(&rule.id, Some(false)).unwrap();
    assert_eq!(store.save_rule_off(&request(), None, None).unwrap(), None);
    assert!(!is_allowed("turned off"));
}

/// The host stops between saving the rule and the answer.
#[test]
fn a_rule_whose_answer_never_counted_goes_at_the_next_start() {
    let (dir, store) = store(SubagentApprovals::Ask);
    let new = store.save_rule_off(&request(), None, None).unwrap();
    let new = new.expect("a new rule");
    assert!(CrewStore::open(dir.path()).state().rules.is_empty());

    // One that a person switched stays, on or off.
    store.change_rule(&new, Some(false)).unwrap();
    let rules = CrewStore::open(dir.path()).state().rules;
    assert_eq!(rules.len(), 1);
    // The answer counted, and the rule was turned off after that.
    store.change_rule(&new, None).unwrap();
    store.save_rule_off(&request(), None, None).unwrap();
    let rule = store.rule_from_request(&request(), None, None).unwrap();
    store.change_rule(&rule.id, Some(false)).unwrap();
    let rules = CrewStore::open(dir.path()).state().rules;
    assert_eq!((rules.len(), rules[0].enabled), (1, false));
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

#[test]
fn a_no_is_a_refusal_in_its_turn_and_an_edit_is_not() {
    let (_dir, store) = store(SubagentApprovals::Ask);
    let requests = &store.requests;
    let ask = |id: &str, turn: &str| {
        let mut entry = request();
        (entry.request_id, entry.turn_id) = (id.into(), Some(turn.into()));
        requests.insert(entry).unwrap();
    };
    let answer = |id: &str, option: Option<&str>, edit: Option<&str>| {
        let option = option.map(str::to_string);
        requests.answer(id, option, None, edit).unwrap();
    };
    for id in ["allowed", "edited", "ran-out"] {
        ask(id, "idea-1-self");
    }
    answer("allowed", Some("once"), None);
    answer("edited", Some("no"), Some("Another text"));
    requests.expire(&["ran-out".into()]).unwrap();
    assert!(!requests.refused_in("idea-1-self"));

    ask("refused", "idea-1-self");
    answer("refused", Some("no"), None);
    ask("closed", "idea-2-self");
    assert!(!requests.refused_in("idea-2-self"), "it still waits");
    answer("closed", None, None);
    for turn in ["idea-1-self", "idea-2-self"] {
        assert!(requests.refused_in(turn), "{turn}");
    }
    assert!(!requests.refused_in("idea-3-self"));
}

/// What a member asks in late work of a group's chat shows at that work, not at
/// the ended turn it is for.
#[test]
fn a_request_says_which_entry_of_the_group_shows_it() {
    let (_dir, store) = store(SubagentApprovals::Ask);
    for id in ["in-its-turn", "late"] {
        if id == "late" {
            store.requests.show_in(id, "late-entry".to_string());
            // Clients may read in between.
            store.requests.view();
        }
        let request = ApprovalRequest {
            request_id: id.to_string(),
            turn_id: Some("crew-1".to_string()),
            ..request()
        };
        store.requests.insert(request).unwrap();
    }
    let view = store.requests.view();
    let shown = view["requests"].as_array().unwrap();
    let entry = |id: &str| shown.iter().find(|entry| entry["requestId"] == id).unwrap();
    assert_eq!(entry("late")["entryId"], "late-entry");
    assert_eq!(entry("late")["turnId"], "crew-1", "for an older client");
    assert_eq!(entry("in-its-turn").get("entryId"), None);
}

#[test]
fn something_that_looks_wrong_asks_in_every_way_of_asking_less() {
    use SubagentApprovals::{AllowAll, Ask};
    let mut wrong = plain();
    wrong.looks_wrong = true;
    let mut wrong_alone = wrong.clone();
    wrong_alone.began_alone = true;
    // (the member, a saved rule, the work)
    let ways = [
        (AllowAll, false, &wrong),
        (Ask, true, &wrong),
        (AllowAll, true, &wrong),
        (Ask, true, &wrong_alone),
    ];
    for (approvals, rule, context) in ways {
        let (_dir, store) = store(approvals);
        if rule {
            store.rule_from_request(&request(), None, None).unwrap();
        }
        let mut entry = request();
        let option = store
            .approve_request(&mut entry, context, &registry(), false)
            .unwrap();
        assert_eq!(option, None);
        assert_eq!(entry.always_asks.as_deref(), Some("check_first"));
        assert!(store.state().rules.iter().all(|rule| rule.enabled));
    }
}
