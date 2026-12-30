//! One test for each rule, in their order.

use super::*;
use crate::crew::rooms::works::tests::{in_round, part, seen, MINUTE};

const HOUR: u64 = 60 * MINUTE;

fn says(wish: Wish) -> Work {
    let mut work = in_round();
    work.wish = Some(wish);
    work
}

/// The member calls all parts done, the last one with `proven` or not.
fn says_done(proven: bool) -> Work {
    let mut work = says(Wish::Done);
    let mut last = seen("Three");
    if !proven {
        last.found = Some(CrewWorkFound::Unchecked);
    }
    work.parts = vec![seen("One"), seen("Two"), last];
    work
}

fn after(work: &Work, how: TurnEnd) -> Step {
    decide(work, how, 0)
}

#[test]
fn a_stop_of_the_person_ends_it_whatever_the_member_says() {
    let stopped = Step::End(CrewWorkWhy::Stopped);
    assert_eq!(after(&says_done(true), TurnEnd::Stopped), stopped);
}

#[test]
fn a_round_that_waits_for_the_person_stays_open() {
    assert_eq!(after(&says_done(true), TurnEnd::NeedsYou), Step::Stay);
}

#[test]
fn a_question_halts_it_until_the_person_writes() {
    let mut work = says(Wish::AskUser);
    work.turn_over(TurnEnd::Finished, 0);
    assert!(work.is_asking());
    assert_eq!(after(&work, TurnEnd::Finished), Step::Round);
}

/// Three questions in a row bring nothing new, and the answers do.
#[test]
fn whoever_answers_a_question_does_not_read_that_it_is_stuck() {
    let mut work = in_round();
    for round in ["round-2", "round-3", "round-4"] {
        work.wish = Some(Wish::AskUser);
        work.turn_over(TurnEnd::Finished, 0);
        assert!(work.is_asking());
        work.turn_over(TurnEnd::Finished, 0);
        assert_eq!((work.state, work.why), (CrewWorkState::Working, None));
        work.begin_round(round);
    }
}

#[test]
fn a_job_with_a_proof_for_each_part_is_done() {
    let done = Step::End(CrewWorkWhy::Done);
    assert_eq!(after(&says_done(true), TurnEnd::Finished), done);
    let mut two_of_three = says(Wish::Done);
    two_of_three.total = Some(3);
    two_of_three.parts = vec![seen("One"), seen("Two")];
    assert_eq!(after(&two_of_three, TurnEnd::Finished), Step::Round);
}

/// The reply with the result is not there, and there is no button on what is
/// done.
#[test]
fn a_job_is_not_done_when_the_turn_that_says_so_broke_off() {
    let work = says_done(true);
    assert_eq!(after(&work, TurnEnd::Failed), Step::Again { at: MINUTE });
    let cut_off = TurnEnd::CutOff {
        may_have_acted: true,
    };
    let restarted = Step::Halt(CrewWorkWhy::Restarted);
    assert_eq!(after(&says_done(false), cut_off), restarted);
}

/// Also when the limit is reached, and only once.
#[test]
fn an_unproven_part_gets_one_last_look() {
    let mut work = says_done(false);
    work.rounds_max = 1;
    work.turn_over(TurnEnd::Finished, 0);
    assert_eq!(work.last_look, LastLook::Due);
    // The person writes in between.
    assert_eq!(after(&work, TurnEnd::Finished), Step::LastLook);

    work.begin_round("last-look");
    let done = Step::End(CrewWorkWhy::Done);
    assert_eq!(after(&work, TurnEnd::Finished), done, "nothing taken back");
    work.rounds_max = 10;
    work.parts[2].done = false;
    work.wish = Some(Wish::GoOn);
    work.turn_over(TurnEnd::Finished, 0);
    assert_eq!(work.last_look, LastLook::Made);
    work.parts[2].done = true;
    work.wish = Some(Wish::Done);
    assert_eq!(after(&work, TurnEnd::Finished), done);
}

#[test]
fn what_the_member_cannot_do_halts_it() {
    let halted = Step::Halt(CrewWorkWhy::Cannot);
    assert_eq!(after(&says(Wish::Cannot), TurnEnd::Finished), halted);
}

#[test]
fn an_error_is_tried_again_once() {
    let mut work = in_round();
    assert_eq!(after(&work, TurnEnd::Failed), Step::Again { at: MINUTE });
    work.counts.failed = 1;
    let halted = Step::Halt(CrewWorkWhy::Failed);
    assert_eq!(after(&work, TurnEnd::Failed), halted);
}

/// The round counts as one that failed, and the job then stands still for the
/// reason that the person can do something about.
#[test]
fn a_member_that_goes_in_circles_gets_one_more_try() {
    let mut work = in_round();
    let how = TurnEnd::InCircles(5);
    assert_eq!(after(&work, how), Step::Again { at: MINUTE });
    assert_eq!(after(&says_done(true), how), Step::Again { at: MINUTE });
    for earlier in [TurnEnd::Failed, how] {
        let mut work = in_round();
        work.turn_over(earlier, 0);
        work.begin_round("again");
        assert_eq!(after(&work, how), Step::Halt(CrewWorkWhy::Stuck));
    }
    work.turn_over(how, 0);
    work.begin_round("again");
    let failed = Step::Halt(CrewWorkWhy::Failed);
    assert_eq!(after(&work, TurnEnd::Failed), failed);
    assert_eq!(
        after(&says(Wish::AskUser), how),
        Step::Halt(CrewWorkWhy::Asks)
    );
}

/// A round that the host cut off is none that failed, so the next one counts.
#[test]
fn rounds_cut_off_after_an_error_reach_the_limit() {
    let mut work = in_round();
    work.turn_over(TurnEnd::Failed, 0);
    work.begin_round("again");
    assert_eq!(work.rounds, 1);
    let cut_off = TurnEnd::CutOff {
        may_have_acted: false,
    };
    for rounds in 2..=4 {
        work.turn_over(cut_off, 0);
        work.begin_round("next");
        assert_eq!(work.rounds, rounds);
    }
}

#[test]
fn what_stops_a_round_from_outside_says_so() {
    let work = in_round();
    let limit = |until| after(&work, TurnEnd::AiLimit { until });
    assert_eq!(limit(None), Step::Halt(CrewWorkWhy::AiLimit));
    let waits = Step::Wait {
        until: HOUR,
        why: Some(CrewWorkWhy::AiLimit),
    };
    assert_eq!(limit(Some(HOUR)), waits);
    let halted = Step::Halt(CrewWorkWhy::AiLimit);
    let known = TurnEnd::AiLimit { until: Some(HOUR) };
    let late = HOUR + MAX_LATE_MS;
    let just_passed = decide(&work, known, late - 1);
    assert_eq!(just_passed, waits, "the chat may be a little late");
    assert_eq!(decide(&work, known, late), halted, "it does not go on");
    let mut last = in_round();
    last.rounds = last.rounds_max + 1;
    let until = Some(HOUR);
    assert_eq!(after(&last, TurnEnd::AiLimit { until }), halted);
    let cut_off = |may_have_acted| after(&work, TurnEnd::CutOff { may_have_acted });
    assert_eq!(cut_off(true), Step::Halt(CrewWorkWhy::Restarted));
    assert_eq!(cut_off(false), Step::Round);
    let hand_offs = Step::Halt(CrewWorkWhy::HandOffs);
    assert_eq!(after(&work, TurnEnd::HandOffLimit), hand_offs);
}

#[test]
fn three_rounds_without_a_newly_done_part_halt_it() {
    let mut work = in_round();
    work.counts.since_new = 2;
    let stuck = Step::Halt(CrewWorkWhy::Stuck);
    assert_eq!(after(&work, TurnEnd::Finished), stuck, "no report");
    // The done part under another name, and the old one open again.
    work.parts[0].done = false;
    work.parts.push(part("Number one", true));
    assert_eq!(after(&work, TurnEnd::Finished), stuck, "new words only");
    work.parts[1].done = true;
    assert_eq!(after(&work, TurnEnd::Finished), Step::Round);
}

#[test]
fn it_halts_at_the_limit_of_rounds_and_of_time() {
    let limit = Step::Halt(CrewWorkWhy::Limit);
    let mut work = in_round();
    let two = 2 * HOUR;
    assert_eq!(decide(&work, TurnEnd::Finished, two), Step::Round);
    assert_eq!(decide(&work, TurnEnd::Finished, 3 * HOUR), limit);
    work.rounds = work.rounds_max;
    assert_eq!(after(&work, TurnEnd::Finished), limit);
}

#[test]
fn it_waits_six_times_and_never_too_short_or_too_long() {
    let mut work = says(Wish::Wait);
    let wait = |until| Step::Wait { until, why: None };
    for (asked, got) in [(1, HOUR / 4), (HOUR, HOUR), (99 * HOUR, 24 * HOUR)] {
        work.wait_ms = Some(asked);
        assert_eq!(after(&work, TurnEnd::Finished), wait(got));
    }
    work.counts.since_new = 2;
    let counts = counts_after(&work, TurnEnd::Finished);
    assert_eq!((counts.looks, counts.since_new), (1, 2), "a look is no try");
    work.counts.looks = 6;
    let halted = Step::Halt(CrewWorkWhy::Cannot);
    assert_eq!(after(&work, TurnEnd::Finished), halted);

    // A message of the person does not end the wait.
    work.counts.looks = 0;
    work.turn_over(TurnEnd::Finished, 0);
    assert_eq!(after(&work, TurnEnd::Finished), Step::Stay);
}

#[test]
fn else_the_next_round_follows() {
    assert_eq!(after(&says(Wish::GoOn), TurnEnd::Finished), Step::Round);
}

#[test]
fn the_person_hears_of_a_turn_once_no_round_follows_it() {
    let known = TurnEnd::AiLimit { until: Some(HOUR) };
    let unknown = TurnEnd::AiLimit { until: None };
    let cut_off = |may_have_acted| TurnEnd::CutOff { may_have_acted };
    let cases = [
        (says(Wish::GoOn), TurnEnd::Finished, Telling::Later),
        (says(Wish::Wait), TurnEnd::Finished, Telling::Later),
        (says_done(false), TurnEnd::Finished, Telling::Later),
        (says(Wish::GoOn), TurnEnd::Failed, Telling::Later),
        (says(Wish::GoOn), known, Telling::Later),
        (says(Wish::GoOn), cut_off(false), Telling::Later),
        (says_done(true), TurnEnd::Finished, Telling::Over),
        (says(Wish::AskUser), TurnEnd::Finished, Telling::Asks),
        (says(Wish::Cannot), TurnEnd::Finished, Telling::Asks),
        (says(Wish::GoOn), unknown, Telling::Asks),
        (says(Wish::GoOn), cut_off(true), Telling::Asks),
        (says(Wish::GoOn), TurnEnd::Stopped, Telling::OfTheTurn),
    ];
    for (mut work, how, telling) in cases {
        assert_eq!(work.turn_over(how, 0), telling, "{how:?}");
        let goes_on = work.is_running();
        assert_eq!(goes_on, telling == Telling::Later, "{how:?}");
    }
}
