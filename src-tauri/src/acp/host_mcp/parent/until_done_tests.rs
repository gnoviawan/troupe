#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What a member reads after it told of a job.

use super::*;
use crate::acp::host_mcp::crew_until_done::UntilDonePartInput;
use crate::acp::host_mcp::gateway_harness::Harness;
use crate::crew::rooms::works::tests::{by_words, new_work, told};
use crate::crew::rooms::works::TurnBy;

fn answered(by: TurnBy) -> Answered {
    Answered {
        work: new_work(told("chat", "answer", by)),
        quote: Quote::None,
        not_there: Vec::new(),
        not_opened: Vec::new(),
        left_out: Vec::new(),
    }
}

#[test]
fn an_offer_says_that_the_user_has_a_button() {
    let text = reply(&answered(TurnBy::Host)).result.unwrap();
    let expected = json!({
        "state": "offered", "done": 1, "total": 3, "round": 0, "rounds": 10,
        "notThere": [], "notOpened": [], "leftOut": [], "note": OFFERED,
    });
    assert_eq!(text, expected);
}

/// A member repeats to the user what it reads here.
#[test]
fn the_note_says_what_really_comes_next() {
    let note = |next: Wish, done: usize| {
        let mut told = told("chat", "answer", by_words());
        let mut answered = answered(by_words());
        told.parts
            .iter_mut()
            .take(done)
            .for_each(|part| part.done = true);
        (answered.work.parts, answered.work.wish) = (told.parts, Some(next));
        reply(&answered).result.unwrap()["note"].clone()
    };
    assert_eq!(note(Wish::GoOn, 1), GOES_ON);
    assert_eq!(note(Wish::Done, 3), RESULT);
    assert_eq!(note(Wish::Done, 2), GOES_ON, "a part is still open");
    assert_eq!(note(Wish::AskUser, 1), ASKS);
    assert_eq!(note(Wish::Cannot, 1), CANNOT);
    assert_eq!(note(Wish::Wait, 1), LATER);
    let mut halted = answered(by_words());
    (halted.work.state, halted.work.wish) = (CrewWorkState::Halted, None);
    assert_eq!(reply(&halted).result.unwrap()["note"], STANDS_STILL);
}

#[test]
fn what_the_host_found_can_be_repaired_in_the_same_turn() {
    let found = Answered {
        quote: Quote::NotFound,
        not_there: vec!["prices.csv".to_string()],
        not_opened: vec!["Takengon".to_string()],
        left_out: vec!["Gayo".to_string()],
        ..answered(by_words())
    };
    let reply = reply(&found);
    assert!(reply.ok);
    let text = reply.result.unwrap();
    assert_eq!(text["state"], "working");
    assert_eq!(text["notThere"], json!(["prices.csv"]));
    assert_eq!(text["notOpened"], json!(["Takengon"]));
    assert_eq!(text["leftOut"], json!(["Gayo"]));
    let note = text["note"].as_str().unwrap();
    for says in [NOT_SAID, NOT_THERE, NOT_OPENED, LEFT_OUT, GOES_ON] {
        assert!(note.contains(says), "{note}");
    }
}

fn input() -> UntilDoneInput {
    UntilDoneInput {
        goal: "Three suppliers".to_string(),
        total: Some(3),
        parts: vec![UntilDonePartInput {
            text: "Gayo".to_string(),
            done: false,
            proof: None,
        }],
        next: UntilDoneNext::GoOn,
        why: None,
        look_again_in: None,
        user_said: None,
    }
}

#[test]
fn only_a_member_goes_on_and_only_from_the_chat_that_is_at_work() {
    let crew = crate::crew::installed_for_test();
    let member = crate::crew::test_member("mcp-until-done");
    let view = crew.upsert_member(member, None).unwrap();
    let hire = view.state.member("mcp-until-done").unwrap().created_at;
    let member = crate::crew::MemberId::parse("mcp-until-done").unwrap();
    crew.set_member_chat(&member, hire, Some("mcp-until-done-chat"))
        .unwrap();
    let (harness, configs) = Harness::new(&[
        ("mcp-until-done-chat", None),
        ("mcp-until-done-of-nobody", Some("proj-1")),
    ]);
    let code = |at: usize, chat: &str| {
        let agent = &configs[at].agent_id;
        let told = harness.server().until_done(agent, chat, Some(input()));
        harness.runtime.block_on(told).code.unwrap()
    };
    assert_eq!(code(1, "mcp-until-done-of-nobody"), "not_a_member_chat");
    // No transcripts are installed here, so a member's call gets that far.
    assert_eq!(code(0, "mcp-until-done-chat"), "CREW_ROOMS_UNAVAILABLE");
    // A second chat of the same agent at work: nobody knows which one asks.
    let agent = &configs[0].agent_id;
    harness.server().begin_turn(agent, "mcp-until-done-group");
    assert_eq!(code(0, "mcp-until-done-chat"), "no_turn");
}
