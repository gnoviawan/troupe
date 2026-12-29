use serde_json::json;

use super::*;
use crate::crew_rules::rules;

fn offer(extra: Value) -> RuleOffer {
    let mut out = json!({"id": "o", "memberId": "leo", "label": "Label mail", "toolName": "mcp__gmail__label_mail",
        "mcpServer": "gmail", "yeses": 5, "lastAt": 9});
    out.as_object_mut().expect("an offer").extend(extra.as_object().expect("fields").clone());
    serde_json::from_value(out).expect("an offer")
}

fn files(tool: &str) -> RuleOffer {
    offer(json!({"label": tool, "toolName": tool, "mcpServer": null, "allFilesInFolder": true}))
}

#[test]
fn an_offer_for_an_app_says_that_it_covers_more_than_the_five() {
    let mail = offer(json!({}));
    assert_eq!(
        mail.question("Leo"),
        "You said yes 5 times to \"Label mail\" in Gmail. Should Leo do it without asking from now on?"
    );
    assert_eq!(
        mail.covers("Leo"),
        "Every time Leo uses \"Label mail\" in Gmail, in your chat and in every group, not only the 5 you said yes to. One that Troupe can't tell is harmless still asks."
    );
}

#[test]
fn an_offer_for_files_names_the_folder_and_what_still_asks() {
    for (tool, work) in [("Read", "reading files"), ("Edit", "changing files"), ("Write", "writing files")] {
        assert!(files(tool).question("Leo").contains(&format!("5 times to {work}.")), "{tool}");
        let covers = files(tool).covers("Leo");
        assert!(covers.starts_with("Covers every file in the folder of Leo's chat, in your chat and in every group, not only the 5"), "{covers}");
        assert!(covers.ends_with("Protected files and files anywhere else still ask."), "{covers}");
    }
}

#[test]
fn an_offer_for_commands_says_every_command() {
    let shell = offer(json!({"label": "Bash", "toolName": "Bash", "mcpServer": null}));
    assert_eq!(shell.covers("Leo"), "Covers every command Leo runs, in your chat and in every group, not only the 5 you said yes to.");
}

#[test]
fn a_rule_for_every_command_is_not_named_after_the_one_it_came_from() {
    let title = |matcher: Value| {
        let rule = json!({"id": "r", "memberId": "leo", "label": "npm test -- auth", "enabled": true, "match": matcher});
        rules(&json!({ "rules": [rule] })).expect("rules").remove(0).title()
    };
    assert_eq!(title(json!({"toolName": "Bash", "kind": "execute"})), "Running commands");
    assert_eq!(title(json!({"toolName": "run", "mcpServer": "shop", "kind": "execute"})), "npm test -- auth", "an app's own tool");
}

#[test]
fn a_rule_says_what_it_covers_and_not_what_its_label_came_from() {
    let of = |extra: Value| {
        let mut rule = json!({"id": "r", "memberId": "leo", "label": "npm test -- auth", "enabled": true});
        rule.as_object_mut().expect("a rule").extend(extra.as_object().expect("fields").clone());
        rules(&json!({ "rules": [rule] })).expect("rules").remove(0).covers()
    };
    assert_eq!(of(json!({})), None, "a host that does not say");
    assert_eq!(of(json!({"match": {"toolName": "Bash", "kind": "execute"}})).as_deref(), Some("Covers every command"));
    assert_eq!(of(json!({"match": {"toolName": "Edit", "kind": "edit"}})).as_deref(), Some("Covers changing files in any folder"));
    assert_eq!(
        of(json!({"match": {"toolName": "Edit", "kind": "edit"}, "offered": true})).as_deref(),
        Some("Covers changing files in the folder of the chat")
    );
    assert_eq!(
        of(json!({"match": {"toolName": "mcp__gmail__send_reply", "mcpServer": "gmail", "kind": "other"}})).as_deref(),
        Some("Covers every \"Send reply\" in Gmail")
    );
    assert_eq!(of(json!({"match": {"mcpServer": "gmail"}})).as_deref(), Some("Covers everything in Gmail"));
}

#[test]
fn an_offer_is_allowed_once_its_member_has_the_rule_and_it_is_on() {
    let rule = |member: &str, enabled: bool| {
        rules(&json!({"rules": [{"id": "r", "memberId": member, "label": "Label mail", "enabled": enabled,
            "match": {"toolName": "mcp__gmail__label_mail", "mcpServer": "gmail", "kind": "other"}}]}))
        .expect("rules")
    };
    assert!(offer(json!({})).is_allowed(&rule("leo", true)));
    assert!(!offer(json!({})).is_allowed(&rule("leo", false)));
    assert!(!offer(json!({})).is_allowed(&rule("mia", true)));
}

#[test]
fn what_was_done_alone_is_read_leniently_and_tools_that_read_the_same_are_one() {
    let read = done_alone(&json!({"total": 9, "groups": [
        {"memberId": "leo", "ruleId": "r", "label": "Read", "count": 1, "lastAt": 9},
        {"memberId": "leo", "label": "Label mail", "count": 5, "lastAt": 8},
        {"memberId": "leo"},
        {"memberId": "leo", "label": "Label mail", "count": 2, "lastAt": 7},
    ]}))
    .expect("groups");
    let shown: Vec<_> = read.iter().map(|group| (group.title(), group.times())).collect();
    assert_eq!(shown, [("Reading files".to_owned(), "once".to_owned()), ("Label mail".to_owned(), "7 times".to_owned())]);
    assert_eq!((read[0].key().as_str(), read[1].last_at), ("r", 8));
    assert!(done_alone(&json!({})).is_none());
}

#[test]
fn a_rule_of_one_folder_or_one_app_is_not_for_files_everywhere() {
    let anywhere = |change: fn(&mut serde_json::Value)| {
        let mut rule = json!({"id": "r", "memberId": "leo", "label": "Edit", "enabled": true, "match": {"toolName": "Edit"}});
        change(&mut rule);
        rules(&json!({ "rules": [rule] })).expect("rules").remove(0).changes_files_anywhere()
    };
    assert!(anywhere(|_| {}));
    assert!(anywhere(|rule| rule["match"]["toolName"] = json!("Write")));
    assert!(!anywhere(|rule| rule["match"]["toolName"] = json!("Read")));
    assert!(!anywhere(|rule| rule["match"]["mcpServer"] = json!("shop")));
    assert!(!anywhere(|rule| rule["offered"] = json!(true)), "only the folder of its chat");
    assert!(!anywhere(|rule| rule["enabled"] = json!(false)));
}
