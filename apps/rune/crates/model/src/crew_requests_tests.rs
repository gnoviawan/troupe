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
fn pending_comes_first_newest_first_then_resolved_by_resolve_time() {
    let mut a = Approvals::default();
    let mut old_answered = entry("r1", "answered", 1);
    old_answered["resolvedAt"] = json!(50);
    let mut new_answered = entry("r2", "answered", 2);
    new_answered["resolvedAt"] = json!(90);
    a.apply(&ledger(vec![
        old_answered,
        entry("p-old", "pending", 10),
        new_answered,
        entry("p-new", "pending", 20),
    ]))
    .unwrap();
    let ids: Vec<&str> = a.requests.iter().map(|r| r.request_id.as_str()).collect();
    assert_eq!(ids, ["p-new", "p-old", "r2", "r1"]);
    assert_eq!(a.pending_count(), 2);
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
    // Answered collapses to a line; expired drops out.
    assert_eq!(resolved, [Resolved { id: "p1".into(), was_pending: true, auto: false }]);
    assert_eq!(a.result_line(a.get("p1").unwrap()), "Sent · from Dina's phone");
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
fn options_map_to_once_buttons_and_never_offer_allow_always() {
    let r: ApprovalRequest = serde_json::from_value(entry("p", "pending", 1)).unwrap();
    let offer = r.offer(true);
    assert_eq!(offer.allow, Some(("once".to_owned(), "Send")));
    assert_eq!(offer.reject, Some(("no".to_owned(), "Don't send")));
    assert!(offer.edit);
    // Only allow_always: nothing to allow with.
    let mut only_always = entry("p", "pending", 1);
    only_always["options"] = json!([{"optionId":"always","name":"Always","kind":"allow_always"}]);
    let r: ApprovalRequest = serde_json::from_value(only_always).unwrap();
    let offer = r.offer(true);
    assert_eq!(offer.allow, None);
    assert!(!offer.edit, "edit needs a reject_once option");
    assert!(!offer.answerable(), "the chat's own prompt has to ask");
    // One once option is not enough: the card could not say no.
    let mut no_reject = entry("p", "pending", 1);
    no_reject["options"] = json!([
        {"optionId":"once","name":"Allow","kind":"allow_once"},
        {"optionId":"never","name":"Never","kind":"reject_always"}
    ]);
    let r: ApprovalRequest = serde_json::from_value(no_reject).unwrap();
    assert!(!r.offer(true).answerable());
}

#[test]
fn a_request_that_sends_nothing_reads_allow() {
    let mut v = entry("p", "pending", 1);
    v["title"] = json!("git push");
    v["toolName"] = json!("Bash");
    v["mcpServer"] = Value::Null;
    let r: ApprovalRequest = serde_json::from_value(v).unwrap();
    let offer = r.offer(false);
    assert_eq!(offer.allow.unwrap().1, "Allow");
    assert_eq!(offer.reject.unwrap().1, "Don't allow");
    assert!(!offer.edit, "edit is hidden on a host without crew_request_edit");
    assert_eq!(r.source().as_deref(), Some("Bash"));
}

#[test]
fn always_asks_hides_the_rule_switch() {
    let cats: Vec<AlwaysAsk> = serde_json::from_value(json!([
        {"id":"payments","label":"Paying, refunding or making payment links"},
        {"id":"delete","label":"Deleting email, chats or files"}
    ]))
    .unwrap();
    let plain: ApprovalRequest = serde_json::from_value(entry("p", "pending", 1)).unwrap();
    assert_eq!(plain.always_asks(&cats), None);
    assert!(plain.rule_switch(Support::Yes, &cats));
    assert!(!plain.rule_switch(Support::No, &cats), "an older host has no rules");

    let mut pay = entry("p", "pending", 1);
    pay["title"] = json!("Send invoice 0412 reminder");
    let pay: ApprovalRequest = serde_json::from_value(pay).unwrap();
    assert_eq!(pay.always_asks(&cats).as_deref(), Some("Paying, refunding or making payment links"));
    assert!(!pay.rule_switch(Support::Yes, &cats));

    let mut del = entry("p", "pending", 1);
    del["kind"] = json!("delete");
    let del: ApprovalRequest = serde_json::from_value(del).unwrap();
    assert!(del.always_asks(&cats).is_some());
    assert!(!del.rule_switch(Support::Yes, &cats));

    // A category the host does not list never matches.
    assert_eq!(pay.always_asks(&[]), None);

    // A request with no member or tool cannot become a rule.
    let mut bare = entry("p", "pending", 1);
    bare["memberId"] = Value::Null;
    let bare: ApprovalRequest = serde_json::from_value(bare).unwrap();
    assert!(!bare.rule_switch(Support::Yes, &cats));
}

#[test]
fn the_hosts_always_asks_answer_wins_over_the_guess() {
    let cats: Vec<AlwaysAsk> = serde_json::from_value(json!([
        {"id":"payments","label":"Paying, refunding or making payment links"}
    ]))
    .unwrap();
    let with = |title: &str, told: Value| -> ApprovalRequest {
        let mut v = entry("p", "pending", 1);
        v["title"] = json!(title);
        v["alwaysAsks"] = told;
        serde_json::from_value(v).unwrap()
    };
    // The host says so, whatever the words are.
    let told = with("Send reply to Pak Budi", json!("payments"));
    assert_eq!(told.always_asks(&cats).as_deref(), Some("Paying, refunding or making payment links"));
    assert!(!told.rule_switch(Support::Yes, &cats));
    // null is an answer too: no guard fired, so the word "invoice" means nothing.
    let clear = with("Send invoice 0412 reminder", Value::Null);
    assert_eq!(clear.always_asks(&cats), None);
    assert!(clear.rule_switch(Support::Yes, &cats));
    // A category this client has no label for still asks.
    assert!(with("Send", json!("unverified")).always_asks(&[]).is_some());
}

#[test]
fn a_draft_fills_the_preview_and_seeds_edit() {
    let mut v = entry("p", "pending", 1);
    v["draft"] = json!("Halo Pak Budi,\n\nMaaf.\n");
    let r: ApprovalRequest = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(r.preview_line(), Some(Preview::Text("Halo Pak Budi,\n\nMaaf.".into())));
    assert_eq!(r.edit_seed(), "Halo Pak Budi,\n\nMaaf.\n", "the exact text, last line break too");

    // No draft: the size summary, and Edit opens empty.
    v["draft"] = Value::Null;
    let r: ApprovalRequest = serde_json::from_value(v).unwrap();
    assert!(matches!(r.preview_line(), Some(Preview::Shape(_))));
    assert_eq!(r.edit_seed(), "");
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
fn a_cut_or_broken_shape_never_shows_its_json() {
    for raw in [
        r#"[{"fieldBytes":2,"value":"[text: 120 bytes]"},{"fieldBytes":4,"val"#,
        r#"{"a":"[text: 9"#,
        "\"[text: 5 by",
    ] {
        let mut v = entry("p", "pending", 1);
        v["preview"] = json!(raw);
        let r: ApprovalRequest = serde_json::from_value(v).unwrap();
        let Some(Preview::Shape(words)) = r.preview_line() else { panic!("a shape: {raw}") };
        assert!(words.starts_with("Contents not shown") && !words.contains(['{', '[', '"']), "{words}");
        assert_eq!(r.edit_seed(), "");
    }
}

#[test]
fn an_undelivered_edit_is_a_failure_not_an_edit() {
    let mut a = Approvals::default();
    let mut v = entry("e", "answered", 1);
    v["answer"] = json!({"optionId":"no","at":2,"edited":true,"followUp":"not_delivered"});
    a.apply(&ledger(vec![v])).unwrap();
    assert_eq!(
        a.failure(a.get("e").unwrap(), "Mia").as_deref(),
        Some("Not sent: Mia isn't running. Your version wasn't delivered")
    );
}

#[test]
fn result_lines_name_the_outcome_and_device() {
    let mut a = Approvals::default();
    let mut edited = entry("e", "answered", 1);
    edited["answer"] = json!({"optionId":"no","at":2,"edited":true,"followUp":"queued"});
    let mut rejected = entry("x", "answered", 1);
    rejected["answer"] = json!({"optionId":"no","at":2,"edited":false});
    let mut auto = entry("auto", "auto_allowed", 1);
    auto["answer"] = Value::Null;
    a.apply(&ledger(vec![edited, rejected, auto])).unwrap();
    assert_eq!(a.result_line(a.get("e").unwrap()), "Edit queued");
    assert_eq!(a.result_line(a.get("x").unwrap()), "Didn't send");
    assert_eq!(a.result_line(a.get("auto").unwrap()), "Allowed without asking");
    a.note_rules(&json!({"rules":[{"id":"r","memberId":"leo","label":"Gmail replies","match":{"mcpServer":"gmail"},"enabled":true}]}));
    assert_eq!(a.result_line(a.get("auto").unwrap()), "Allowed by rule Gmail replies");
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
    assert_eq!(a.result_line(a.get("auto").unwrap()), "Allowed by rule second");
}

#[test]
fn unknown_command_is_recognised_in_code_or_message() {
    assert!(unknown_command("not_implemented", ""));
    assert!(unknown_command("BAD_REQUEST", "Unknown command: crew_requests"));
    assert!(!unknown_command("VALIDATION_ERROR", "requestId is required"));
    assert!(!unknown_command(FOLLOW_UP_NOT_DELIVERED, "the tool was rejected"));
}

#[test]
fn preview_shapes_read_as_counts_and_only_a_draft_seeds_edit() {
    let r: ApprovalRequest = serde_json::from_value(entry("p", "pending", 1)).unwrap();
    assert_eq!(r.preview_line(), Some(Preview::Shape("Contents not shown · 1 detail, 120 bytes of text".into())));
    assert_eq!(r.edit_seed(), "", "a shape is not draft text");
    let mut v = entry("p", "pending", 1);
    v["preview"] = json!("Halo Pak Budi, maaf atas keterlambatannya.");
    let r: ApprovalRequest = serde_json::from_value(v).unwrap();
    assert_eq!(r.edit_seed(), "", "a preview may be cut, so it never becomes the text to send");
    assert_eq!(r.preview_line(), Some(Preview::Text("Halo Pak Budi, maaf atas keterlambatannya.".into())));
    let mut v = entry("p", "pending", 1);
    v["preview"] = json!(r#"[{"fieldBytes":2,"value":"[text: 120 bytes]"},{"…":"1 more field"}]"#);
    let r: ApprovalRequest = serde_json::from_value(v).unwrap();
    assert_eq!(r.preview_line(), Some(Preview::Shape("Contents not shown · 1 detail, 120 bytes of text or more".into())));
}

#[test]
fn ages_read_like_the_mockup() {
    assert_eq!(age(0, 30_000), "just now");
    assert_eq!(age(0, 8 * 60_000), "8 min ago");
    assert_eq!(age(0, 3 * 3_600_000), "3 h ago");
}
