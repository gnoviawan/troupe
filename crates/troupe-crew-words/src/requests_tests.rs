use serde_json::{Value, json};

use super::*;
use crate::request_words::Missing;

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
fn a_draft_is_the_text_and_seeds_edit() {
    let mut v = entry("p", "pending", 1);
    v["draft"] = json!("Halo Pak Budi,\n\nMaaf.\n");
    let r: ApprovalRequest = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(r.words("Leo", None).text.as_deref(), Some("Halo Pak Budi,\n\nMaaf."));
    assert_eq!(r.edit_seed(), "Halo Pak Budi,\n\nMaaf.\n", "the exact text, last line break too");

    // No draft: the card says that it can't show it, and Edit opens empty.
    v["draft"] = Value::Null;
    let r: ApprovalRequest = serde_json::from_value(v).unwrap();
    assert_eq!((r.words("Leo", None).text, r.words("Leo", None).missing), (None, Missing::All));
    assert_eq!(r.edit_seed(), "");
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
        let words = r.words("Leo", None);
        assert_eq!((words.text, words.missing), (None, Missing::All), "{raw}");
        assert_eq!(r.edit_seed(), "");
    }
}

#[test]
fn a_preview_of_an_older_host_is_text_that_may_be_cut() {
    let mut v = entry("p", "pending", 1);
    v["preview"] = json!("Halo Pak Budi, maaf atas keterlambatannya.");
    let r: ApprovalRequest = serde_json::from_value(v).unwrap();
    assert_eq!(r.edit_seed(), "", "so it never becomes the text to send");
    let words = r.words("Leo", None);
    assert_eq!(words.text.as_deref(), Some("Halo Pak Budi, maaf atas keterlambatannya."));
    assert_eq!(words.missing, Missing::Maybe);
}

#[test]
fn what_is_new_besides_the_words_is_told_once() {
    let besides = |also: bool, before: &str, files: Value| {
        let mut v = entry("p", "pending", 1);
        v["draft"] = json!("Fresh beans are here. Come by on Friday.");
        v["before"] = json!(before);
        v["alsoChanged"] = json!(also);
        v["files"] = files;
        let r: ApprovalRequest = serde_json::from_value(v).unwrap();
        r.also_new(&r.changed().expect("an earlier text"))
    };
    let (other, same) = ("Fresh beans are here. Come by on Monday.", "Fresh beans are here. Come by on Friday.");
    assert_eq!(besides(true, other, json!([])), Some("Something besides the words is new too."));
    assert_eq!(besides(true, same, json!([])), Some("Something besides the words is new."));
    assert_eq!(besides(false, other, json!([])), None);
    let file = |changed: bool| json!([{"id": "f", "name": "beans.png", "kind": "picture", "state": "ready", "changed": changed}]);
    assert_eq!(besides(true, other, file(true)), None, "the picture says it");
    assert!(besides(true, other, file(false)).is_some());
}
