#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What a member's call does to the jobs of its chat.

use super::*;
use crate::crew::rooms::works::tests::{by_words, new_work, part, seat, seen, told};
use crate::crew::rooms::works::TurnEnd;

const CHAT: &str = "chat";

fn offered(turn: &str) -> Told {
    told(CHAT, turn, TurnBy::Person { words: None })
}

fn call(works: &mut Vec<Work>, told: Told) -> Result<(usize, Vec<String>), WorkRefused> {
    hear(works, told, &seat("ana", 1), 0)
}

fn refusal(works: &[Work], told: Told) -> WorkRefused {
    call(&mut works.to_vec(), told).unwrap_err()
}

#[test]
fn only_the_words_of_the_person_start_a_job_without_a_press() {
    let started = new_work(told(CHAT, "answer", by_words()));
    assert_eq!(started.state, CrewWorkState::Working);
    assert_eq!(started.words.as_deref(), Some("until you have all three"));
    for by in [TurnBy::Person { words: None }, TurnBy::Host] {
        let offer = new_work(told(CHAT, "answer", by));
        assert_eq!(offer.state, CrewWorkState::Offered);
    }
}

#[test]
fn a_new_offer_replaces_a_halted_job_and_not_a_running_one() {
    let mut works = vec![new_work(told(CHAT, "first", by_words()))];
    let mut other = offered("second");
    other.goal = "Another job".to_string();
    assert_eq!(refusal(&works, other.clone()), WorkRefused::OneAtATime);

    works[0].turn_over(TurnEnd::HandOffLimit, 0);
    assert_eq!(works[0].state, CrewWorkState::Halted);
    let (at, _) = call(&mut works, other.clone()).unwrap();
    assert_eq!(works[at].state, CrewWorkState::Offered);
    let replaced = (CrewWorkState::Ended, Some(CrewWorkWhy::Replaced));
    assert_eq!((works[0].state, works[0].why), replaced);

    // The same answer calls again: its card changes, there is no second one.
    let mut open = works.split_off(1);
    other.parts.push(part("Four", false));
    call(&mut open, other).unwrap();
    assert_eq!((open.len(), open[0].parts.len()), (1, 4));
}

#[test]
fn without_the_persons_words_a_job_neither_ends_nor_gets_smaller() {
    let mut works = vec![new_work(told(CHAT, "answer", by_words()))];
    works[0].begin_round("round");
    let round = |parts: Vec<CrewWorkPart>| Told {
        parts,
        ..told(CHAT, "round", TurnBy::Round)
    };
    let mut fewer = round(vec![seen("One")]);
    fewer.total = Some(1);
    assert_eq!(refusal(&works, fewer), WorkRefused::NeedsWords);
    let mut stop = round(vec![seen("One")]);
    stop.next = Wish::UserStopped;
    assert_eq!(refusal(&works, stop), WorkRefused::NeedsWords);

    let (_, left_out) = call(&mut works, round(vec![seen("TWO")])).unwrap();
    assert_eq!(left_out, ["One", "Three"]);
    let done: Vec<bool> = works[0].parts.iter().map(|part| part.done).collect();
    assert_eq!(done, [true, false, false]);
    // A second call of the round is compared with the start of the round.
    let all = vec![seen("One"), seen("Two"), part("Three", false)];
    assert!(call(&mut works, round(all)).unwrap().1.is_empty());

    let mut two = told(CHAT, "message", by_words());
    (two.total, two.parts) = (Some(2), vec![seen("One"), seen("Two")]);
    call(&mut works, two).unwrap();
    assert_eq!((works[0].total, works[0].parts.len()), (Some(2), 2));
    let mut stop = told(CHAT, "message", by_words());
    stop.next = Wish::UserStopped;
    call(&mut works, stop).unwrap();
    assert_eq!(works[0].why, Some(CrewWorkWhy::Stopped));
}

#[test]
fn a_smaller_number_alone_changes_the_total_and_nothing_else() {
    let less = |by| Told {
        goal: "Two suppliers".to_string(),
        total: Some(2),
        parts: vec![seen("One"), part("Two", false)],
        takes_away: TakesAway::Number,
        ..told(CHAT, "message", by)
    };
    let mut works = vec![new_work(told(CHAT, "answer", by_words()))];
    let only_two = || less(TurnBy::Person { words: None });
    let (_, left_out) = call(&mut works, only_two()).unwrap();
    assert_eq!(works[0].total, Some(2));
    assert_eq!(works[0].goal, "Three suppliers");
    assert_eq!(
        (left_out, works[0].parts.len()),
        (vec!["Three".to_string()], 3)
    );

    let mut more = only_two();
    (more.goal, more.total) = ("Three suppliers".to_string(), Some(4));
    assert_eq!(refusal(&works, more), WorkRefused::NeedsWords);

    // One that does not go on stays as it is.
    let mut works = vec![new_work(offered("answer"))];
    let (at, _) = call(&mut works, only_two()).unwrap();
    assert_eq!(works[at].state, CrewWorkState::Offered);
}

/// "Find logos too, until you have three", while the suppliers go on.
#[test]
fn the_persons_words_for_another_job_leave_the_running_one_as_it_is() {
    let logos = Told {
        goal: "Three logos".to_string(),
        parts: vec![part("First logo", false)],
        ..told(CHAT, "message", by_words())
    };
    let mut works = vec![new_work(told(CHAT, "answer", by_words()))];
    assert_eq!(refusal(&works, logos.clone()), WorkRefused::OneAtATime);

    // The goal in other words, and one of its parts.
    let mut changed = told(CHAT, "message", by_words());
    changed.goal = "Two suppliers from Aceh".to_string();
    changed.parts.pop();
    call(&mut works, changed).unwrap();
    assert_eq!(works[0].goal, "Two suppliers from Aceh");
    assert_eq!((works.len(), works[0].parts.len()), (1, 2));

    // One that waits for an answer is not running: the new one takes its place.
    (works[0].state, works[0].why) = (CrewWorkState::Halted, Some(CrewWorkWhy::Asks));
    call(&mut works, logos).unwrap();
    assert_eq!(works[0].goal, "Two suppliers from Aceh");
    assert_eq!(works[0].why, Some(CrewWorkWhy::Replaced));
    assert_eq!((works.len(), works[1].state), (2, CrewWorkState::Working));
}

#[test]
fn the_persons_words_can_take_the_number_away() {
    let mut five = told(CHAT, "answer", by_words());
    five.total = Some(5);
    let mut works = vec![new_work(five)];
    let done = |by| Told {
        parts: vec![seen("One"), seen("Two"), seen("Three")],
        next: Wish::Done,
        ..told(CHAT, "message", by)
    };
    call(&mut works, done(TurnBy::Person { words: None })).unwrap();
    assert_eq!(works[0].total, Some(5));
    let mut one_open = done(by_words());
    one_open.parts[2].found = Some(CrewWorkFound::Missing);
    call(&mut works, one_open).unwrap();
    assert_eq!(works[0].total, Some(5));

    call(&mut works, done(by_words())).unwrap();
    assert_eq!(works[0].total, None);
    works[0].turn_over(TurnEnd::Finished, 0);
    assert_eq!(works[0].why, Some(CrewWorkWhy::Done));
}

#[test]
fn what_comes_after_the_last_look_gets_one_of_its_own() {
    let looked = |by, more: usize| {
        let mut works = vec![new_work(told(CHAT, "answer", by_words()))];
        works[0].begin_round("round");
        works[0].last_look = LastLook::Made;
        let mut call_of_it = told(CHAT, "round", by);
        for at in 0..more {
            call_of_it.parts.push(part(&at.to_string(), false));
        }
        call(&mut works, call_of_it).unwrap();
        works.remove(0)
    };
    assert_eq!(looked(TurnBy::Round, 0).last_look, LastLook::Made);
    assert_eq!(looked(TurnBy::Round, 1).last_look, LastLook::No);
    assert_eq!(looked(by_words(), 2).last_look, LastLook::No);
    let mut goes_on = looked(TurnBy::Round, 0);
    goes_on.start(None, 0);
    assert_eq!(goes_on.last_look, LastLook::No, "the person wants more");
}

/// A member that is told to stop says no more than that.
#[test]
fn a_stop_in_words_leaves_the_parts_on_the_card() {
    let mut works = vec![new_work(told(CHAT, "answer", by_words()))];
    let parts = works[0].parts.clone();
    let mut short = told(CHAT, "message", by_words());
    (short.goal, short.parts) = ("Stop".to_string(), Vec::new());
    assert_eq!(refusal(&works, short.clone()), WorkRefused::OneAtATime);
    short.goal = "Three suppliers".to_string();
    assert_eq!(refusal(&works, short.clone()), WorkRefused::NothingOpen);

    (short.goal, short.next) = ("Stop".to_string(), Wish::UserStopped);
    call(&mut works, short).unwrap();
    assert_eq!(works[0].why, Some(CrewWorkWhy::Stopped));
    assert_eq!(works[0].parts, parts);
    assert_eq!(works[0].goal, "Three suppliers");
}

#[test]
fn after_a_press_on_stop_the_same_turn_starts_and_offers_nothing() {
    for why in [CrewWorkWhy::Stopped, CrewWorkWhy::Declined] {
        let mut again = told(CHAT, "answer", by_words());
        again.began_at = 5;
        let mut works = vec![new_work(again.clone())];
        works[0].end(why, 7);
        assert_eq!(refusal(&works, again.clone()), WorkRefused::Over);
        again.by = TurnBy::Person { words: None };
        assert_eq!(refusal(&works, again), WorkRefused::Over);

        // The person writes again.
        let mut next = told(CHAT, "message", by_words());
        next.began_at = 8;
        call(&mut works, next).unwrap();
        assert_eq!(works[0].why, Some(why));
        assert_eq!(works[1].state, CrewWorkState::Working);
    }
}

#[test]
fn a_secret_is_refused_by_the_number_of_its_part_and_the_id_of_a_document_is_none() {
    let with = |proof: &str| {
        let mut told = offered("answer");
        told.parts[1].proof = Some(proof.to_string());
        call(&mut Vec::new(), told)
    };
    let id = "1aB9xK2mQ7pLr4TzV8wYc3NdE6fGh5JkS0uXiO";
    for proof in [
        format!("https://docs.example.com/document/d/{id}/edit#heading=h.1"),
        format!("The table (https://drive.example.com/open?id={id})."),
    ] {
        assert!(with(&proof).is_ok(), "{proof}");
    }
    let hook = ["https://hooks.example.com/services/T1/B2", id].join("/");
    for proof in [
        id.to_string(),
        "https://ana:hunter22@example.com/list".to_string(),
        format!("https://example.com/list?token={id}"),
        format!("https://example.com/list and {id}"),
        hook,
    ] {
        let refused = with(&proof).unwrap_err();
        assert_eq!(refused, WorkRefused::Secret { part: Some(2) }, "{proof}");
        assert!(refused.advice().starts_with("Part 2 of the list"));
    }
    let mut told = offered("answer");
    told.why = Some("The password is hunter22".to_string());
    assert_eq!(refusal(&[], told), WorkRefused::Secret { part: None });
}

#[test]
fn a_part_whose_proof_is_missing_is_not_done() {
    let mut told = offered("answer");
    told.parts[0].found = Some(CrewWorkFound::Missing);
    told.parts.push(part("Four", true));
    let work = new_work(told);
    assert!(!work.parts[0].done);
    let unchecked = (true, Some(CrewWorkFound::Unchecked));
    assert_eq!((work.parts[3].done, work.parts[3].found), unchecked);
}

#[test]
fn a_call_that_makes_no_job_is_refused() {
    let mut done = offered("answer");
    done.parts = vec![seen("One")];
    assert_eq!(refusal(&[], done), WorkRefused::NothingOpen);
    let mut many = offered("answer");
    many.parts = (0..21).map(|n| part(&n.to_string(), false)).collect();
    assert_eq!(refusal(&[], many), WorkRefused::TooMuch);
    let round = told(CHAT, "round", TurnBy::Round);
    assert_eq!(refusal(&[], round), WorkRefused::Over);
}
