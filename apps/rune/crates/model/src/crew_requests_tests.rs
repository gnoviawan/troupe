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
    a.apply(&ledger(vec![answered, entry("p2", "expired", 2), entry("p3", "pending", 3)])).unwrap();
    assert_eq!(a.pending().map(|r| r.request_id.as_str()).collect::<Vec<_>>(), ["p3"]);
    // Answered collapses to a line; expired drops out.
    let collapsed: Vec<&str> = a.collapsed().map(|r| r.request_id.as_str()).collect();
    assert_eq!(collapsed, ["p1"]);
    assert_eq!(a.result_line(a.get("p1").unwrap()), "Sent · from Dina's phone");
    // An entry the ledger pruned stops being remembered.
    a.apply(&ledger(vec![entry("p3", "pending", 3)])).unwrap();
    assert_eq!(a.collapsed().count(), 0);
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
fn result_lines_name_the_outcome_and_device() {
    let mut a = Approvals::default();
    let mut edited = entry("e", "answered", 1);
    edited["answer"] = json!({"optionId":"no","at":2,"edited":true,"followUp":"queued"});
    let mut rejected = entry("x", "answered", 1);
    rejected["answer"] = json!({"optionId":"no","at":2,"edited":false});
    let mut auto = entry("auto", "auto_allowed", 1);
    auto["answer"] = Value::Null;
    a.apply(&ledger(vec![edited, rejected, auto])).unwrap();
    assert_eq!(a.result_line(a.get("e").unwrap()), "Edited");
    assert_eq!(a.result_line(a.get("x").unwrap()), "Didn't send");
    assert_eq!(a.result_line(a.get("auto").unwrap()), "Allowed by a rule");
    a.note_rules(&json!({"rules":[{"id":"r","memberId":"leo","label":"Gmail replies","match":{"mcpServer":"gmail"},"enabled":true}]}));
    assert_eq!(a.result_line(a.get("auto").unwrap()), "Allowed by rule Gmail replies");
    // A rule-allowed request shows in its chat even though it was never pending here.
    assert_eq!(a.last_result_in("chat-leo").unwrap().request_id, "auto");
}

#[test]
fn unknown_command_is_recognised_in_code_or_message() {
    assert!(unknown_command("not_implemented", ""));
    assert!(unknown_command("BAD_REQUEST", "Unknown command: crew_requests"));
    assert!(!unknown_command("VALIDATION_ERROR", "requestId is required"));
    assert!(!unknown_command(FOLLOW_UP_NOT_DELIVERED, "the tool was rejected"));
}

#[test]
fn preview_shapes_read_as_counts_and_text_seeds_edit() {
    let r: ApprovalRequest = serde_json::from_value(entry("p", "pending", 1)).unwrap();
    assert_eq!(r.preview_line().as_deref(), Some("1 field · 1 text (120 bytes)"));
    assert_eq!(r.edit_seed(), "", "a shape is not draft text");
    let mut v = entry("p", "pending", 1);
    v["preview"] = json!("Halo Pak Budi, maaf atas keterlambatannya.");
    let r: ApprovalRequest = serde_json::from_value(v).unwrap();
    assert_eq!(r.edit_seed(), "Halo Pak Budi, maaf atas keterlambatannya.");
    assert_eq!(r.preview_line().as_deref(), Some("Halo Pak Budi, maaf atas keterlambatannya."));
}

#[test]
fn ages_read_like_the_mockup() {
    assert_eq!(age(0, 30_000), "just now");
    assert_eq!(age(0, 8 * 60_000), "8 min ago");
    assert_eq!(age(0, 3 * 3_600_000), "3 h ago");
}
