use serde_json::{Value, json};
use troupe_protocol::ws::{CrewWork, CrewWorkAnswer as Answer};

use super::{About, Press, Proof, Rows, Works, count, is_line, line, part_word, presses, proof, rows};

const MINUTE: i64 = 60_000;
const NOW: i64 = 1_766_966_460_000;

/// Bima looks for five suppliers and has two.
fn work(fields: Value) -> Value {
    let mut out = json!({
        "id": "w1", "rev": 5, "memberId": "bima", "chatId": "crew-bima", "turnId": "u1", "goal": "Five suppliers", "total": 5,
        "parts": [
            {"text": "Koperasi Gayo Mandiri", "done": true, "found": "seen", "proof": "https://example.com/gayo"},
            {"text": "Takengon Beans", "done": true, "found": "unchecked", "proof": "Their number is in my first answer"},
            {"text": "Third supplier", "done": false},
        ],
        "state": "offered", "rounds": 0, "roundsMax": 10, "roundTurns": [], "workedMs": 0, "answers": ["go_on", "no"], "createdAt": 1,
    });
    for (key, value) in fields.as_object().expect("fields") {
        out[key] = value.clone();
    }
    out
}

fn read(fields: Value) -> CrewWork {
    serde_json::from_value(work(fields)).expect("a job")
}

fn about(next: Option<&str>) -> About<'_> {
    About { name: "Bima", ai: Some("ChatGPT"), paused: false, now: NOW, next }
}

fn says(fields: Value) -> String {
    line(&read(fields), &about(None))
}

fn list(rows: &[Value]) -> Works {
    let mut out = Works::default();
    assert!(out.replace(&json!({"works": rows})));
    out
}

#[test]
fn an_older_host_has_no_list_and_that_is_known() {
    let mut works = Works::default();
    assert!(!works.replace(&json!({"members": [], "groups": []})));
    assert!(!works.known());
    assert!(works.replace(&json!({"works": []})));
    assert!(works.known());
}

#[test]
fn the_newer_word_about_a_job_counts_in_either_order() {
    let mut works = list(&[work(json!({}))]);
    works.change(&json!({"works": [work(json!({"rev": 9, "state": "working"}))], "removed": []}));
    works.put(read(json!({"rev": 7})));
    assert!(works.running_in("crew-bima").is_some());
    works.change(&json!({"works": [], "removed": ["w1"]}));
    assert!(works.all().is_empty());
}

#[test]
fn a_job_stands_under_its_own_answer_only() {
    let works = list(&[work(json!({}))]);
    assert_eq!(works.under("crew-bima", "u1").count(), 1);
    assert_eq!(works.under("crew-bima", "u2").count(), 0);
    assert_eq!(works.under("crew-raka", "u1").count(), 0);
}

#[test]
fn an_offer_says_how_far_it_is_when_that_can_be_counted() {
    assert_eq!(says(json!({})), "Not done yet, 2 of 5. Bima can keep going until it is done.");
    assert_eq!(says(json!({"total": null, "parts": []})), "Not done yet. Bima can keep going until it is done.");
}

#[test]
fn a_job_that_goes_on_says_what_holds_it_up_or_how_long_it_takes() {
    let of = |fields: Value| {
        let mut all = json!({"state": "working", "rounds": 3, "workedMs": 5 * MINUTE, "answers": ["stop"]});
        all.as_object_mut().expect("fields").extend(fields.as_object().expect("fields").clone());
        all
    };
    assert_eq!(says(of(json!({}))), "2 of 5 · round 3 of 10 · 5 min", "between two rounds");
    assert_eq!(says(of(json!({"phase": "round", "workingSince": NOW - MINUTE}))), "2 of 5 · round 3 of 10 · 6 min");
    assert_eq!(says(of(json!({"phase": "round", "total": null, "parts": []}))), "Round 3 of 10 · 5 min");
    assert_eq!(says(of(json!({"phase": "last_look", "rounds": 11}))), "2 of 5 · Bima checks it once more");
    assert_eq!(says(of(json!({"phase": "free_place"}))), "2 of 5 · waits until Bima is free");
    assert_eq!(says(of(json!({"phase": "your_message"}))), "2 of 5 · goes on after your message");
    assert_eq!(says(of(json!({"phase": "needs_you"}))), "Needs you: 2 of 5 so far");
    assert_eq!(says(of(json!({"phase": "daydreams"}))), "2 of 5 · round 3 of 10 · 5 min", "a word of a newer host");
}

#[test]
fn the_words_that_began_it_stand_there_in_the_first_round() {
    let of = |rounds: u32| says(json!({"state": "working", "phase": "round", "words": "until you have five", "rounds": rounds}));
    assert_eq!(of(1), "You wrote: “until you have five”");
    assert_eq!(of(2), "2 of 5 · round 2 of 10");
}

#[test]
fn a_pause_holds_back_the_next_round_and_not_the_one_that_runs() {
    let paused = |phase: Value| {
        let work = read(json!({"state": "working", "phase": phase, "rounds": 3}));
        line(&work, &About { paused: true, ..about(None) })
    };
    assert_eq!(paused(json!(null)), "Paused at 2 of 5");
    assert_eq!(paused(json!("round")), "2 of 5 · round 3 of 10");
}

#[test]
fn the_end_says_what_is_only_the_teammates_word() {
    let seen = |found: &str| json!({"text": "A supplier", "done": true, "found": found});
    let of = |parts: Value| says(json!({"state": "ended", "why": "done", "total": 2, "parts": parts, "rounds": 7, "workedMs": 24 * MINUTE}));
    assert_eq!(of(json!([seen("seen"), seen("seen")])), "Done, 2 of 2 · 7 rounds · 24 min");
    assert_eq!(of(json!([seen("seen"), seen("unchecked")])), "Done, 2 of 2. 1 is only Bima's word.");
    assert_eq!(of(json!([seen("felt"), seen("unchecked")])), "Done, 2 of 2. 2 are only Bima's word.");
    assert_eq!(says(json!({"state": "ended", "why": "done", "total": null, "parts": []})), "Done. It is only Bima's word.");
}

#[test]
fn each_reason_to_stand_still_has_its_words() {
    let halted = |why: &str| says(json!({"state": "halted", "why": why, "rounds": 10, "said": "The other shops have no website"}));
    assert_eq!(halted("limit"), "10 rounds used. 2 of 5 so far.");
    assert_eq!(halted("stuck"), "3 rounds brought nothing new. 2 of 5 so far. The other shops have no website.");
    assert_eq!(halted("cannot"), "The other shops have no website. 2 of 5 so far.");
    assert_eq!(halted("asks"), "Bima has a question. Answer below and the work goes on.");
    assert_eq!(halted("ai_limit"), "ChatGPT's limit is reached. 2 of 5 so far.");
    assert_eq!(halted("failed"), "Two rounds in a row ended with an error. 2 of 5 so far.");
    assert!(halted("restarted").ends_with("Look before you go on."));
    assert_eq!(halted("bored"), "Stands still at 2 of 5", "a reason of a newer host");
    assert_eq!(says(json!({"state": "sleeping"})), "Stands still at 2 of 5");
    assert_eq!(says(json!({"state": "halted", "why": "limit", "rounds": 4})), "The time for this is used up. 2 of 5 so far.");
}

#[test]
fn what_goes_on_by_itself_says_when() {
    let waits = |fields: Value| line(&read(fields), &about(Some("at 14:00")));
    let said = json!({"state": "waiting", "said": "Waiting for the reply from Takengon Beans."});
    assert_eq!(waits(said), "Waiting for the reply from Takengon Beans. Bima looks again at 14:00.");
    assert_eq!(waits(json!({"state": "waiting", "why": "ai_limit"})), "ChatGPT's limit is reached. Goes on by itself at 14:00.");
}

#[test]
fn a_job_that_ended_early_says_how_far_it_came() {
    let ended = |why: &str| says(json!({"state": "ended", "why": why}));
    assert_eq!(ended("declined"), "Left at 2 of 5");
    assert_eq!(ended("stopped"), "Stopped by you at 2 of 5");
    assert_eq!(ended("left"), "Bima left at 2 of 5");
    assert_eq!(says(json!({"state": "ended", "why": "declined", "total": null, "parts": []})), "Left unfinished");
    assert!(is_line(&read(json!({"state": "ended", "why": "declined"}))));
    assert!(!is_line(&read(json!({"state": "ended", "why": "stopped", "rounds": 2}))), "what was found stays");
}

#[test]
fn the_buttons_are_those_the_host_takes() {
    let of = |fields: Value| presses(&read(fields), 25);
    let press = |answer, rounds, words| Press { answer, rounds, words };
    assert_eq!(of(json!({})), [press(Answer::GoOn, Some(25), "Keep going"), press(Answer::No, None, "No thanks")]);
    assert_eq!(of(json!({"state": "working", "answers": ["stop"]})), [press(Answer::Stop, None, "Stop")]);
    let halted = |why: &str| of(json!({"state": "halted", "why": why, "rounds": 10, "answers": ["go_on", "stop"]}));
    assert_eq!(halted("limit"), [press(Answer::GoOn, Some(10), "10 more rounds"), press(Answer::Stop, None, "Stop here")]);
    assert_eq!(halted("stuck")[0], press(Answer::GoOn, Some(5), "Try 5 more rounds"));
    assert_eq!(halted("cannot")[0], press(Answer::GoOn, None, "Try anyway"));
    assert_eq!(of(json!({"state": "ended", "why": "stopped", "answers": ["go_on"]})), [press(Answer::GoOn, None, "Keep going")]);
    assert!(of(json!({"answers": ["postpone"]})).is_empty(), "a press nobody here knows");
}

#[test]
fn with_many_parts_the_open_ones_have_a_row_each() {
    let part = |done: bool| json!({"text": "A shop", "done": done});
    let eight: Vec<Value> = (0..8).map(|n| part(n % 2 == 0)).collect();
    assert_eq!(rows(&read(json!({"parts": eight}))), Rows { shown: (0..8).collect(), done: vec![] });
    let nine: Vec<Value> = (0..9).map(|n| part(n != 3 && n != 7)).collect();
    assert_eq!(rows(&read(json!({"parts": nine}))), Rows { shown: vec![3, 7], done: vec![0, 1, 2, 4, 5, 6, 8] });
}

#[test]
fn a_proof_opens_only_what_can_be_opened() {
    let of = |found: &str, proof: &str| read(json!({"parts": [{"text": "A part", "done": true, "found": found, "proof": proof}]}));
    let link = of("unchecked", "https://example.com/gayo");
    assert_eq!(proof(&link.parts[0]), Some(Proof::Link { url: "https://example.com/gayo", words: None }));
    let said = of("seen", "The price is on (https://example.com/prices).");
    let words = "The price is on (https://example.com/prices).";
    assert_eq!(proof(&said.parts[0]), Some(Proof::Link { url: "https://example.com/prices", words: Some(words) }));
    assert_eq!(proof(&of("seen", "prices.xlsx").parts[0]), Some(Proof::File("prices.xlsx")));
    assert_eq!(proof(&of("missing", "prices.xlsx").parts[0]), Some(Proof::Missing("prices.xlsx")));
    assert_eq!(proof(&of("unchecked", "prices.xlsx").parts[0]), Some(Proof::Words("prices.xlsx")), "the host did not see it");
    assert_eq!(proof(&of("seen", "  ").parts[0]), None);
}

#[test]
fn a_part_says_when_nobody_checked_it() {
    let of = |found: &str, done: bool| read(json!({"parts": [{"text": "A part", "done": done, "found": found}]}));
    assert_eq!(part_word(&of("seen", true).parts[0], false), "Done");
    assert_eq!(part_word(&of("unchecked", true).parts[0], false), "Done · not checked");
    assert_eq!(part_word(&of("unchecked", true).parts[0], true), "Not checked");
    assert_eq!(part_word(&of("missing", false).parts[0], true), "Open");
}

#[test]
fn more_than_were_asked_for_is_not_more_than_all() {
    assert_eq!(count(&read(json!({"total": 1}))).as_deref(), Some("1 of 1"));
    assert_eq!(count(&read(json!({"total": null}))).as_deref(), Some("2 of 3"));
}

#[test]
fn a_turn_belongs_to_the_job_it_was_a_round_of_and_else_to_the_one_it_began() {
    let first = work(json!({"id": "w1", "state": "ended", "why": "stopped", "rounds": 2, "roundTurns": ["r1", "r2"]}));
    let next = work(json!({"id": "w2", "turnId": "r2", "state": "working", "rounds": 1, "roundTurns": ["r3"]}));
    let works = list(&[first, next, work(json!({"id": "left", "turnId": "u9", "state": "ended", "why": "declined"}))]);
    let of = |turn: &str| works.of_turn("crew-bima", turn).map(|work| work.id.as_str());
    assert_eq!(["u1", "r1", "r2", "r3"].map(of), [Some("w1"), Some("w1"), Some("w1"), Some("w2")]);
    assert_eq!((of("u9"), of("u5")), (None, None), "one line has no rows");
    assert!(works.of_turn("crew-raka", "r1").is_none());
    let turns = |id: &str| works.turns_of(works.get(id).expect("the job")).collect::<Vec<_>>();
    assert_eq!((turns("w1"), turns("w2")), (vec!["u1", "r1", "r2"], vec!["r3"]));
}
