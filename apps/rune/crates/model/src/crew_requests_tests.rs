use serde_json::{Value, json};

use super::*;

fn entry(id: &str, state: &str, created: u64) -> Value {
    json!({
        "requestId": id, "agentId": "a", "sessionId": "chat-leo", "memberId": "leo",
        "createdAt": created, "toolCallId": format!("call-{id}"), "kind": "other",
        "title": "Send reply to Pak Budi", "toolName": "mcp__gmail__send_reply", "mcpServer": "gmail",
        "options": [
            {"optionId": "always", "name": "Always", "kind": "allow_always"},
            {"optionId": "once", "name": "Allow", "kind": "allow_once"},
            {"optionId": "no", "name": "Reject", "kind": "reject_once"},
            {"optionId": "never", "name": "Never", "kind": "reject_always"}
        ],
        "preview": "[{\"fieldBytes\":2,\"value\":\"[text: 120 bytes]\"}]",
        "state": state, "answer": null
    })
}

fn ledger(list: Vec<Value>) -> Value {
    json!({ "requests": list })
}

#[test]
fn pending_comes_first_oldest_first_then_resolved_by_resolve_time() {
    let mut a = Approvals::default();
    let mut old_answered = entry("r1", "answered", 1);
    old_answered["resolvedAt"] = json!(50);
    let mut new_answered = entry("r2", "answered", 2);
    new_answered["resolvedAt"] = json!(90);
    a.apply(&ledger(vec![
        old_answered,
        entry("a-new", "pending", 20),
        new_answered,
        entry("p-old", "pending", 10),
    ]))
    .unwrap();
    let ids: Vec<&str> = a.requests.iter().map(|r| r.request_id.as_str()).collect();
    assert_eq!(ids, ["p-old", "a-new", "r2", "r1"]);
    assert_eq!(a.pending_count(), 2);
}

#[test]
fn a_finding_of_a_kind_this_client_does_not_know_keeps_its_sentence() {
    let mut strange = entry("p1", "pending", 1);
    strange["findings"] = json!([
        {"kind": "alike", "about": "to", "value": "orders@roaster-pay.example", "says": "New here: orders@roaster-pay.example."},
        {"kind": "weather", "about": "sky", "says": "It rains there."}
    ]);
    strange["moreFindings"] = json!(2);
    strange["people"] = json!(46);
    strange["needsScreen"] = json!(true);
    let mut a = Approvals::default();
    a.apply(&ledger(vec![strange, entry("p2", "pending", 2)])).unwrap();

    let r = a.get("p1").unwrap();
    let about = |f: &Finding| (f.kind, f.about);
    assert_eq!(r.findings.iter().map(about).collect::<Vec<_>>(), [(FindingKind::Alike, FindingAbout::To), (FindingKind::Other, FindingAbout::Other)]);
    assert_eq!(r.findings[0].value.as_deref(), Some("orders@roaster-pay.example"));
    assert_eq!(r.findings[1].says, "It rains there.");
    assert_eq!((r.more_findings, r.people, r.needs_screen), (2, Some(46), true));
    // An older host sends none of it.
    let plain = a.get("p2").unwrap();
    assert!(plain.findings.is_empty() && plain.people.is_none() && !plain.needs_screen);
}

#[test]
fn watch_updates_replace_the_ledger_and_collapse_what_resolved_here() {
    let mut a = Approvals::default();
    a.apply(&ledger(vec![entry("p1", "pending", 1), entry("p2", "pending", 2)])).unwrap();
    // p1 is answered on another device, p2 expires: both leave the pending list.
    let mut answered = entry("p1", "answered", 1);
    answered["answer"] = json!({"optionId":"once","at":5,"deviceName":"Dina's phone","edited":false});
    let resolved = a.apply(&ledger(vec![answered.clone(), entry("p2", "expired", 2), entry("p3", "pending", 3)])).unwrap();
    assert_eq!(a.pending().map(|r| r.request_id.as_str()).collect::<Vec<_>>(), ["p3"]);
    // Both collapse to a line that says what became of them.
    let gone = |id: &str| Resolved { id: id.into(), was_pending: true, auto: false };
    assert_eq!(resolved, [gone("p1"), gone("p2")]);
    assert_eq!(a.get("p2").unwrap().outcome("Leo", None), "No longer waiting");
    assert_eq!(a.get("p1").unwrap().outcome("Leo", None), "Allowed to send · from Dina's phone");
    // The same ledger again resolves nothing new.
    assert!(a.apply(&ledger(vec![answered, entry("p3", "pending", 3)])).unwrap().is_empty());
    // A rule that allowed something never waited here, and still says so.
    let auto = a.apply(&ledger(vec![entry("p4", "auto_allowed", 4), entry("p3", "pending", 3)])).unwrap();
    assert_eq!(auto, [Resolved { id: "p4".into(), was_pending: false, auto: true }]);
    // The first ledger of a link that saw nothing before has no news.
    let mut fresh = Approvals::default();
    assert!(fresh.apply(&ledger(vec![entry("p4", "auto_allowed", 4)])).unwrap().is_empty());
}

#[test]
fn a_frame_without_requests_is_refused_and_bad_entries_are_skipped() {
    let mut a = Approvals::default();
    assert!(a.apply(&json!({"members": []})).is_err());
    assert!(!a.loaded);
    a.apply(&ledger(vec![json!({"nope": 1}), entry("p1", "pending", 1)])).unwrap();
    assert_eq!(a.requests.len(), 1);
    assert!(a.loaded);
}

#[test]
fn a_new_link_asks_again_for_what_the_host_did_not_have() {
    let mut a = Approvals { edit: Support::No, rules: Support::No, ..Approvals::default() };
    a.relink();
    assert_eq!((a.edit, a.rules), (Support::Unknown, Support::Unknown));
    // What it had stays, so the buttons do not move while the link comes back.
    a.edit = Support::Yes;
    a.rules = Support::Yes;
    a.relink();
    assert_eq!((a.edit, a.rules), (Support::Yes, Support::Yes));
}

#[test]
fn an_undelivered_edit_is_a_failure_not_an_edit() {
    let mut a = Approvals::default();
    let mut v = entry("e", "answered", 1);
    v["answer"] = json!({"optionId":"no","at":2,"edited":true,"followUp":"not_delivered"});
    a.apply(&ledger(vec![v])).unwrap();
    assert_eq!(
        a.failure(a.get("e").unwrap(), "Mia").as_deref(),
        Some("Not sent, and Mia didn't get your version. Write to Mia in the chat")
    );
}

#[test]
fn result_lines_name_the_outcome_and_device() {
    let mut a = Approvals::default();
    let mut edited = entry("e", "answered", 1);
    edited["answer"] = json!({"optionId":"no","at":2,"edited":true,"followUp":"queued"});
    let mut delivered = entry("d", "answered", 1);
    delivered["answer"] = json!({"optionId":"no","at":2,"edited":true,"followUp":"delivered"});
    let mut rejected = entry("x", "answered", 1);
    rejected["answer"] = json!({"optionId":"no","at":2,"edited":false});
    let mut auto = entry("auto", "auto_allowed", 1);
    auto["answer"] = Value::Null;
    a.apply(&ledger(vec![edited, delivered, rejected, auto])).unwrap();
    let line = |id: &str| a.get(id).unwrap().outcome("Leo", None);
    assert_eq!(line("e"), "Not sent. Your version goes to Leo next");
    assert_eq!(line("d"), "Not sent. Your version went to Leo");
    assert_eq!(line("x"), "Not sent");
    assert_eq!(line("auto"), "Allowed without asking");
}

#[test]
fn only_a_rule_that_was_there_first_and_covers_the_kind_let_a_request_through() {
    let r: ApprovalRequest = serde_json::from_value(entry("r", "auto_allowed", 10)).unwrap();
    let rule = |created: Value, kind: Value| -> Rule {
        serde_json::from_value(json!({
            "id": "x", "memberId": "leo", "label": "Replies", "createdAt": created,
            "match": {"mcpServer": "gmail", "kind": kind},
        }))
        .unwrap()
    };
    assert!(rule(json!(9), json!("other")).let_through(&r));
    assert!(!rule(json!(11), json!("other")).let_through(&r), "made after it");
    assert!(!rule(Value::Null, json!("other")).let_through(&r), "nobody knows when");
    assert!(!rule(json!(9), Value::Null).let_through(&r), "the host wants \"other\" named");
}

#[test]
fn the_rule_the_host_names_wins_over_one_that_only_matches() {
    let mut a = Approvals::default();
    let mut auto = entry("auto", "auto_allowed", 10);
    auto["ruleId"] = json!("second");
    let mut gone = entry("gone", "auto_allowed", 10);
    gone["ruleId"] = json!("deleted");
    a.apply(&ledger(vec![auto, gone, entry("old", "auto_allowed", 10)])).unwrap();
    let rule = |id: &str| json!({"id": id, "memberId": "leo", "label": id, "createdAt": 1, "match": {"mcpServer": "gmail", "kind": "other"}});
    a.note_rules(&json!({"rules": [rule("first"), rule("second")]}));
    let behind = |id: &str| a.rule_behind(a.get(id).unwrap()).map(|rule| rule.id.clone());
    assert_eq!(behind("auto").as_deref(), Some("second"));
    assert_eq!(behind("gone"), None, "another rule did not let it through");
    assert_eq!(behind("old").as_deref(), Some("first"), "an older host names none");
}

#[test]
fn unknown_command_is_recognised_in_code_or_message() {
    assert!(unknown_command("not_implemented", ""));
    assert!(unknown_command("BAD_REQUEST", "Unknown command: crew_requests"));
    assert!(!unknown_command("VALIDATION_ERROR", "requestId is required"));
    assert!(!unknown_command(FOLLOW_UP_NOT_DELIVERED, "the tool was rejected"));
}

#[test]
fn ages_read_like_the_mockup() {
    assert_eq!(age(0, 30_000), "just now");
    assert_eq!(age(0, 8 * 60_000), "8 min ago");
    assert_eq!(age(0, 3 * 3_600_000), "3 h ago");
}

#[test]
fn a_check_reads_as_a_no_and_says_who_looks() {
    let mut a = Approvals::default();
    let check = |id: &str, follow_up: &str| {
        let mut r = entry(id, "answered", 1);
        r["answer"] = json!({"optionId":"no","at":2,"edited":false,"checkAt":2,"followUp":follow_up});
        r
    };
    let mut phone = check("phone", "queued");
    phone["answer"]["deviceName"] = json!("Dina's phone");
    let mut offered = entry("offered", "pending", 3);
    offered["canCheck"] = json!(true);
    a.apply(&ledger(vec![check("q", "queued"), check("d", "delivered"), check("n", "not_delivered"), phone, offered, entry("old", "pending", 4)])).unwrap();
    let line = |id: &str| a.get(id).unwrap().outcome("Leo", None);
    assert_eq!((line("q"), line("d")), ("Not sent. Leo checks it.".to_owned(), "Not sent. Leo checks it.".to_owned()));
    assert_eq!(line("phone"), "Not sent. Leo checks it · from Dina's phone");
    let failure = |id: &str| a.failure(a.get(id).unwrap(), "Leo");
    assert_eq!(failure("n").as_deref(), Some("Not sent. Leo couldn't be asked."));
    assert!(failure("q").is_none() && failure("d").is_none());
    assert!(a.get("n").unwrap().check_failed() && !a.get("q").unwrap().check_failed());
    assert!(a.get("q").unwrap().is_follow_up_queued() && !a.get("d").unwrap().is_follow_up_queued());
    // An older computer offers nothing.
    assert!(a.get("offered").unwrap().can_check && !a.get("old").unwrap().can_check);
}

#[test]
fn what_is_new_in_a_draft_follows_the_list() {
    let draft = |before: Option<&str>, draft: &str, state: &str| {
        let mut r = entry("p1", state, 1);
        r["draft"] = json!(draft);
        r["before"] = json!(before);
        r
    };
    let mut a = Approvals::default();
    let mut told = |r: Value| {
        a.apply(&ledger(vec![r])).unwrap();
        a.changed("p1").map(Changed::says)
    };
    let friday = "We send it on Friday morning.";
    assert_eq!(told(draft(None, friday, "pending")), None, "nothing is known of an earlier one");
    let line = Some("Changed since you looked: 1 word.".to_owned());
    assert_eq!(told(draft(Some("We send it on Monday morning."), friday, "pending")), line);
    assert_eq!(told(draft(Some("We send it on Monday morning."), friday, "pending")), line, "the list came again");
    assert_eq!(told(draft(Some(friday), friday, "pending")).as_deref(), Some("The same words as before."));
    assert_eq!(told(draft(Some("We send it on Monday morning."), friday, "answered")), None, "nobody has to read it now");
}
