#![allow(clippy::unwrap_used)]
//! What is known of a turn when it ends.

use serde_json::json;
use troupe_protocol::ws::CrewNoteBy;

use super::*;
use crate::crew::remembered::plain;

fn begin(works: &Works, chat: &str, is_turn: bool) -> Option<(u64, Option<Ended>)> {
    let from = CrewNoteFrom {
        chat_id: Some(chat.to_string()),
        turn_id: Some(format!("turn of {chat}")),
        ..plain(CrewNoteBy::Member, 0)
    };
    works.begin(&("bima".to_string(), 1), chat, from, is_turn)
}

fn hear(works: &Works, type_: &'static str, payload: Value) {
    let sid = Some("own".to_string());
    works.hear(
        "own",
        &AcpEvent {
            sid,
            type_,
            payload,
        },
    );
}

fn says(works: &Works, role: &str, text: &str) {
    let payload = json!({ "role": role, "content": { "text": text } });
    hear(works, events::EVENT_MESSAGE_CHUNK, payload);
}

#[test]
fn the_answer_is_what_was_said_last() {
    let works = Works::default();
    let (number, _) = begin(&works, "own", true).unwrap();
    says(&works, "agent", "I begin.");
    let tool = json!({ "toolCall": { "locations": [{ "path": "/a/b.pdf" }] } });
    hear(&works, events::EVENT_TOOL_CALL, tool);
    says(&works, "agent", "\n");
    says(&works, "agent", "It is ");
    says(&works, "agent", "ready.");
    says(&works, "user", "Thanks");
    let helper = json!({
        "role": "agent", "content": { "text": "no" }, "parentToolCallId": "1",
    });
    hear(&works, events::EVENT_MESSAGE_CHUNK, helper);
    says(&works, "thought", "Done?");
    let ended = works.end(number).unwrap();
    assert_eq!(ended.answer, "It is ready.");
    assert_eq!(ended.tools, [PathBuf::from("/a/b.pdf")]);
    assert!(ended.is_alone);
    assert!(works.end(number).is_none());
}

#[test]
fn two_chats_at_once_are_both_not_alone() {
    let works = Works::default();
    let (first, _) = begin(&works, "own", true).unwrap();
    let (second, _) = begin(&works, "shop", true).unwrap();
    assert!(works.saved().iter().all(|work| !work.is_alone));
    assert!(!works.end(first).unwrap().is_alone);
    assert!(!works.end(second).unwrap().is_alone);
    let (third, _) = begin(&works, "own", true).unwrap();
    assert!(works.end(third).unwrap().is_alone);
}

#[test]
fn a_turn_knows_that_others_worked_right_before_it() {
    let works = Works::default();
    let ends = |chat: &str| {
        let (number, _) = begin(&works, chat, true).unwrap();
        works.end(number).unwrap()
    };
    assert!(!ends("own").follows_others);
    assert!(!ends("own").follows_others, "its own turn does not count");
    begin(&works, "shop", true).unwrap();
    assert!(ends("own").follows_others, "it still works");
    let works = Works::default();
    let (shop, _) = begin(&works, "shop", true).unwrap();
    works.end(shop).unwrap();
    let (number, _) = begin(&works, "own", true).unwrap();
    assert!(works.saved()[0].follows_others);
    assert!(works.end(number).unwrap().follows_others);
}

#[test]
fn a_turn_ends_what_the_agent_did_without_one() {
    let works = Works::default();
    begin(&works, "own", false).unwrap();
    assert!(begin(&works, "own", false).is_none(), "it is known already");
    says(&works, "agent", "See a.pdf");
    let (number, before) = begin(&works, "own", true).unwrap();
    assert_eq!(before.unwrap().answer, "See a.pdf");
    assert!(works.end_without_turn("own").is_none());
    let ended = works.end(number).unwrap();
    assert!(ended.is_alone && ended.answer.is_empty());
}

/// Set back by an hour, the clock says that the turn ended before it began.
#[test]
fn a_clock_that_goes_back_leaves_the_turn_as_long_as_it_was() {
    let works = Works::default();
    let (number, _) = begin(&works, "own", true).unwrap();
    works.0.lock().all[0].since += 3_600_000;
    let ended = works.end(number).unwrap();
    assert!(ended.since <= ended.now);
    assert_eq!(ended.from.at, ended.now);
}

#[test]
fn the_opening_of_an_answer_is_kept_for_a_while() {
    const TURN: &str = "turn of own";
    let works = Works::default();
    assert_eq!(works.opening("own", TURN), None);
    let (number, _) = begin(&works, "own", true).unwrap();
    says(&works, "agent", " \n");
    let opening = |turn: &str| works.opening("own", turn);
    assert_eq!(opening(TURN).as_deref(), Some(""), "it ends now");
    says(
        &works,
        "agent",
        &format!("Half of it. {}", "more ".repeat(5000)),
    );
    works.end(number).unwrap();
    let kept = opening(TURN).unwrap();
    assert!(kept.starts_with("Half of it.") && kept.len() <= 4096);
    assert_eq!(
        (opening("another"), works.opening("shop", TURN)),
        (None, None)
    );

    // Its AI had reached a limit, and the host went on with the turn.
    let from = CrewNoteFrom {
        chat_id: Some("own".to_string()),
        turn_id: Some("claude-limit-1".to_string()),
        goes_on_with: Some(TURN.to_string()),
        ..plain(CrewNoteBy::Member, 0)
    };
    let hire = ("bima".to_string(), 1);
    let (number, _) = works.begin(&hire, "own", from, true).unwrap();
    says(&works, "agent", "All of it.");
    works.end(number).unwrap();
    assert_eq!(opening(TURN).as_deref(), Some("All of it."));
}
