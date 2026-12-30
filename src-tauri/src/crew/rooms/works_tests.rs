#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Jobs for the tests, and how rounds and time are counted.

use troupe_protocol::ws::CrewWorkFound;

use super::told::hear;
use super::*;

pub const MINUTE: u64 = 60_000;

pub fn part(text: &str, done: bool) -> CrewWorkPart {
    CrewWorkPart {
        text: text.to_string(),
        done,
        proof: None,
        found: None,
        done_at: None,
    }
}

pub fn seen(text: &str) -> CrewWorkPart {
    CrewWorkPart {
        found: Some(CrewWorkFound::Seen),
        ..part(text, true)
    }
}

/// Three suppliers of which the first is found, told in `turn` of `chat`.
pub fn told(chat: &str, turn: &str, by: TurnBy) -> Told {
    Told {
        chat: chat.to_string(),
        turn: turn.to_string(),
        began_at: 0,
        by,
        goal: "Three suppliers".to_string(),
        total: None,
        parts: vec![part("One", true), part("Two", false), part("Three", false)],
        takes_away: TakesAway::Nothing,
        next: Wish::GoOn,
        wait_ms: None,
        why: None,
    }
}

pub fn by_words() -> TurnBy {
    TurnBy::Person {
        words: Some("until you have all three".to_string()),
    }
}

pub fn seat(member: &str, hire: i64) -> Seat {
    Seat {
        member_id: member.to_string(),
        hire,
        group_id: None,
    }
}

/// The job of a call in a chat without one.
pub fn new_work(told: Told) -> Work {
    let mut works = Vec::new();
    hear(&mut works, told, &seat("ana", 1), 0).unwrap();
    works.remove(0)
}

/// A job in its first round, from the start of time on.
pub fn in_round() -> Work {
    let mut work = new_work(told("chat", "answer", by_words()));
    work.turn_over(TurnEnd::Finished, 0);
    work.begin_round("round-1");
    work.is_in(Some(CrewWorkPhase::Round), 0);
    work
}

#[test]
fn only_time_at_the_job_counts_and_a_failed_round_counts_once() {
    let mut work = in_round();
    work.is_in(Some(CrewWorkPhase::NeedsYou), 2 * MINUTE);
    work.is_in(Some(CrewWorkPhase::Round), 60 * MINUTE);
    work.turn_over(TurnEnd::Failed, 61 * MINUTE);
    assert_eq!((work.rounds, work.worked_ms), (1, 3 * MINUTE));
    assert_eq!(work.next_at, Some(62 * MINUTE));

    work.begin_round("round-1-again");
    assert_eq!(work.rounds, 1, "the same round");
    work.turn_over(TurnEnd::Finished, 63 * MINUTE);
    work.begin_round("round-2");
    assert_eq!(work.rounds, 2);
    assert_eq!(work.round_turns.len(), 3);
}

/// A start of the host forgets `working_since`.
#[test]
fn a_long_round_saves_its_time_while_it_runs() {
    let mut work = in_round();
    work.is_in(Some(CrewWorkPhase::Round), 4 * MINUTE);
    assert_eq!((work.worked_ms, work.working_since), (0, Some(0)));
    work.is_in(Some(CrewWorkPhase::Round), 6 * MINUTE);
    let saved = (6 * MINUTE, Some(6 * MINUTE));
    assert_eq!((work.worked_ms, work.working_since), saved);
    assert_eq!(work.worked(7 * MINUTE), 7 * MINUTE);
}

#[test]
fn the_chat_is_left_alone_before_a_round_but_not_after_a_press() {
    let mut work = in_round();
    work.turn_over(TurnEnd::Finished, MINUTE);
    assert_eq!(work.next_at, Some(MINUTE + PAUSE_MS));
    work.start(None, MINUTE);
    assert_eq!(work.next_at, None);
}

#[test]
fn three_more_hand_offs_are_no_more_rounds_and_no_more_time() {
    let mut work = in_round();
    work.counts.since_new = 1;
    work.turn_over(TurnEnd::HandOffLimit, MINUTE);
    assert!(work.halted_by_hand_offs());
    let (counts, most) = (work.counts, work.worked_max_ms);
    let mut last = work.clone();
    work.may_hand_off(MINUTE);
    assert_eq!((work.state, work.why), (CrewWorkState::Working, None));
    assert_eq!((work.counts, work.worked_max_ms), (counts, most));
    assert_eq!((work.rounds, work.rounds_max), (1, ROUNDS));

    last.rounds = last.rounds_max;
    last.may_hand_off(MINUTE);
    let halted = (CrewWorkState::Halted, Some(CrewWorkWhy::Limit));
    assert_eq!((last.state, last.why), halted);
    assert_eq!(last.rounds_max, ROUNDS);
}

#[test]
fn a_yes_after_the_limit_allows_more_rounds_and_time() {
    let mut work = in_round();
    work.rounds = work.rounds_max;
    work.turn_over(TurnEnd::Finished, 180 * MINUTE);
    assert_eq!(work.why, Some(CrewWorkWhy::Limit));
    work.start(None, 180 * MINUTE);
    assert_eq!((work.state, work.rounds_max), (CrewWorkState::Working, 20));
    assert_eq!(work.worked_max_ms, 360 * MINUTE);
    work.start(Some(5), 180 * MINUTE);
    assert_eq!(work.rounds_max, 15, "from here on");
}
