use serde_json::{Map, Value, json};

use super::*;
use crate::acp::types::{ChatMessage, Role};

fn reply() -> Value {
    json!({
        "fingerprint": "fp1",
        "representative": "summarize open PRs",
        "occurrences": 4,
        "days": 3,
        "last_at": 1,
        "cadence": { "schedule": { "kind": "cron" }, "label": "weekdays at 09:00" },
    })
}

fn suggestion() -> Suggestion {
    parse_match(&reply()).unwrap().unwrap()
}

fn message(id: &str, role: Role, text: &str, sent_here: bool) -> ChatMessage {
    let mut rest = Map::new();
    if sent_here {
        rest.insert("sentHere".into(), json!(true));
    }
    ChatMessage {
        id: id.into(),
        role,
        blocks: vec![json!({ "type": "text", "text": text })],
        streaming: false,
        timestamp: 0.0,
        seq: None,
        host_seq: None,
        message_id: None,
        read_only_guard: None,
        rest,
    }
}

#[test]
fn a_match_reply_parses_or_reads_as_none() {
    let s = suggestion();
    assert_eq!(s.fingerprint, "fp1");
    assert_eq!(s.cadence_label, "weekdays at 09:00");
    assert_eq!(parse_match(&Value::Null), Ok(None));
    assert!(parse_match(&json!({ "fingerprint": "x" })).is_err());
}

#[test]
fn the_card_and_prompt_read_reacts_words() {
    let s = suggestion();
    assert_eq!(
        copy(&s),
        "You've asked something like \u{201c}summarize open PRs\u{201d} on 3 days (usually weekdays at 09:00). Make it a background automation?"
    );
    assert!(prompt(&s).starts_with("Turn this repeated request into a scheduled background automation: \u{ab}summarize open PRs\u{bb}. I've asked it on 3 days, usually weekdays at 09:00."));
}

#[test]
fn the_last_user_prompt_skips_agent_rows_and_subagent_updates() {
    let mut sub = message("u2", Role::User, "child", true);
    sub.rest.insert("subagentUpdate".into(), json!({ "id": "x" }));
    let messages = vec![message("u1", Role::User, "  hi  ", true), message("a1", Role::Agent, "yo", false), sub];
    assert_eq!(last_user_prompt(&messages), Some(("u1".into(), true, "hi".into())));
}

#[test]
fn only_a_prompt_sent_here_is_matched_and_only_once() {
    let mut o = Offers::default();
    let last = || Some(("u1".to_owned(), true, "hi".to_owned()));
    assert_eq!(o.want_match("s", Some("p"), last(), false), None, "setting off");
    assert_eq!(o.want_match("s", None, last(), true), None, "no project");
    assert_eq!(o.want_match("s", Some("p"), Some(("u0".into(), false, "x".into())), true), None, "not sent here");
    assert_eq!(o.want_match("s", Some("p"), last(), true), Some(("u1".into(), "hi".into())));
    assert_eq!(o.want_match("s", Some("p"), last(), true), None, "asked already");
}

#[test]
fn a_hit_shows_one_card_per_chat_until_answered() {
    let mut o = Offers::default();
    let snoozes = Snoozes::default();
    o.want_match("s", Some("p"), Some(("u1".into(), true, "hi".into())), true);
    assert!(o.matched("s", "p", "u1", Some(suggestion()), &snoozes, 0.0));
    assert_eq!(o.shown("s", Some("p"), true, &snoozes, 0.0).map(|s| s.fingerprint.as_str()), Some("fp1"));
    assert_eq!(o.shown("s", Some("p"), false, &snoozes, 0.0), None, "setting off hides it");
    assert_eq!(o.want_match("s", Some("p"), Some(("u2".into(), true, "again".into())), true), None, "one card per chat");
    o.answered("s");
    assert_eq!(o.shown("s", Some("p"), true, &snoozes, 0.0), None);
    assert_eq!(o.want_match("s", Some("p"), Some(("u3".into(), true, "x".into())), true), None, "still offered");
}

#[test]
fn not_now_hides_a_suggestion_for_a_day() {
    let mut o = Offers::default();
    let mut snoozes = Snoozes::default();
    o.want_match("s", Some("p"), Some(("u1".into(), true, "hi".into())), true);
    o.matched("s", "p", "u1", Some(suggestion()), &snoozes, 0.0);
    snoozes.snooze("p", "fp1", 1000.0);
    assert_eq!(o.shown("s", Some("p"), true, &snoozes, 2000.0), None);
    assert_eq!(snoozes.next_end(2000.0), Some(1000.0 + SNOOZE_MS));
    assert!(o.shown("s", Some("p"), true, &snoozes, 1000.0 + SNOOZE_MS + 1.0).is_some());
    let mut fresh = Offers::default();
    fresh.want_match("t", Some("p"), Some(("u9".into(), true, "x".into())), true);
    assert!(!fresh.matched("t", "p", "u9", Some(suggestion()), &snoozes, 2000.0), "a snoozed hit shows nothing");
}

#[test]
fn a_reply_for_an_older_prompt_installs_nothing() {
    let mut o = Offers::default();
    let snoozes = Snoozes::default();
    o.want_match("s", Some("p"), Some(("a".into(), true, "first".into())), true);
    o.want_match("s", Some("p"), Some(("b".into(), true, "second".into())), true);
    assert!(!o.matched("s", "p", "a", Some(suggestion()), &snoozes, 0.0), "prompt a is obsolete");
    assert!(o.matched("s", "p", "b", Some(suggestion()), &snoozes, 0.0), "the current prompt still offers");
}

#[test]
fn a_failed_match_is_asked_again_after_the_setting_turns_back_on() {
    let mut o = Offers::default();
    let last = || Some(("u1".to_owned(), true, "hi".to_owned()));
    assert!(o.want_match("s", Some("p"), last(), true).is_some());
    o.match_failed("s", "u1");
    assert_eq!(o.want_match("s", Some("p"), last(), true), None, "no retry loop while on");
    assert_eq!(o.want_match("s", Some("p"), last(), false), None);
    assert!(o.want_match("s", Some("p"), last(), true).is_some(), "asked again once back on");
}

#[test]
fn snoozes_round_trip_through_reacts_stored_shape() {
    let mut snoozes = Snoozes::default();
    snoozes.snooze("p", "fp1", 1000.0);
    let saved = snoozes.to_value();
    assert_eq!(saved, json!({ "p:fp1": 1000.0 + SNOOZE_MS }));
    let mut reloaded = Snoozes::default();
    reloaded.restore(Some(&json!({ "p:fp1": 1000.0 + SNOOZE_MS, "bad": "x", "p:fp2": 5.0 })));
    assert!(reloaded.is_snoozed("p", "fp1", 2000.0));
    assert!(!reloaded.is_snoozed("p", "fp1", 1001.0 + SNOOZE_MS));
    assert!(!reloaded.0.contains_key("bad"), "a non-number is dropped, as `load` does");
    let mut kept = Snoozes::default();
    kept.snooze("p", "fp1", 9000.0);
    kept.restore(Some(&saved));
    assert!(kept.is_snoozed("p", "fp1", 8000.0 + SNOOZE_MS), "a later local snooze wins");
    let mut none = Snoozes::default();
    none.restore(Some(&json!([1, 2])));
    assert!(none.0.is_empty());
}
