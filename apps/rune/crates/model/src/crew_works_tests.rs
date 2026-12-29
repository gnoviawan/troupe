use serde_json::{Value, json};
use troupe_protocol::ws::{CrewWork, CrewWorkAnswer as Answer};

use super::{
    About, News, Press, Proof, Reader, Rows, Works, count, earlier, file_in, goes_on_from, is_its_turn, is_line, line, news, part_word, presses, proof, rows, stays,
    round_words, took_answer, words,
};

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
fn a_job_goes_on_from_its_first_turn_with_another_ai() {
    for (state, why, goes_on) in [
        ("working", Value::Null, true),
        ("waiting", json!("ai_limit"), true),
        ("halted", json!("ai_limit"), true),
        ("halted", json!("stuck"), false),
        ("ended", json!("stopped"), false),
    ] {
        let work = read(json!({"state": state, "why": why}));
        assert_eq!(goes_on_from(&work, "u1"), goes_on, "{state} {why}");
        assert!(!goes_on_from(&work, "u2"));
    }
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

/// The teammate got another AI after the first round, and with it another chat for the group.
#[test]
fn a_job_of_a_group_keeps_its_turns_when_its_chat_is_a_new_one() {
    let works = list(&[work(json!({"chatId": "new", "groupId": "shop", "state": "working", "roundTurns": ["r1", "r2"]}))]);
    assert_eq!(works.under("old", "u1").count(), 1);
    assert!(works.of_turn("old", "r1").is_some() && works.of_turn("new", "r2").is_some());
    assert_eq!(works.turns_of(&works.all()[0]).count(), 3);
    assert!(works.running_in("old").is_none());
}

#[test]
fn an_offer_says_how_far_it_is() {
    assert_eq!(says(json!({})), "Not done yet, 2 of 5. Bima can keep going until it is done.");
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
    let on_card = card(json!({"state": "working", "phase": "round", "words": "until you have five", "rounds": 1}), &about(None), true);
    assert_eq!(on_card, pair("2 of 5 · round 1 of 10", "You wrote: “until you have five”"), "the card has room for both");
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

/// The card's line, marked with # when it is a heading, and what stands over the buttons.
fn card(fields: Value, about: &About<'_>, asks: bool) -> (String, Option<String>) {
    let words = words(&read(fields), about, Reader { asks, phone: false });
    (if words.heading { format!("# {}", words.line) } else { words.line }, words.more)
}

fn pair(line: &str, more: &str) -> (String, Option<String>) {
    (line.to_owned(), (!more.is_empty()).then(|| more.to_owned()))
}

#[test]
fn a_card_that_stands_still_says_what_it_wants_and_why() {
    let of = |why: &str| {
        card(json!({"state": "halted", "why": why, "rounds": 10, "said": "The other shops have no website"}), &about(None), true)
    };
    assert_eq!(of("limit"), pair("# Keep going?", "10 rounds used. 2 of 5 so far."));
    let stuck = "3 rounds brought nothing new. 2 of 5 so far. The other shops have no website.";
    assert_eq!(of("stuck"), pair("# Bima is stuck", stuck));
    assert_eq!(of("cannot"), pair("# It can't be done", "The other shops have no website. 2 of 5 so far."));
    assert_eq!(of("failed"), pair("# Something went wrong", "Two rounds in a row ended with an error. 2 of 5 so far."));
    assert_eq!(of("asks"), pair("Needs you: 2 of 5 so far", "Bima has a question. Answer below and the work goes on."));
    let in_group = card(json!({"state": "halted", "why": "asks", "groupId": "shop-team"}), &about(None), true);
    assert_eq!(in_group.1.as_deref(), Some("Bima has a question. Answer with @Bima and the work goes on."));
    assert_eq!(of("ai_limit"), pair("Stands still at 2 of 5", "ChatGPT's limit is reached."));
    let often = "They asked each other as often as you allow. Say below whether they may go on.";
    assert_eq!(of("hand_offs"), pair("Stands still at 2 of 5", often));
    assert_eq!(of("restarted").0, "Stands still at 2 of 5");
    assert!(of("restarted").1.is_some_and(|more| more.ends_with("Look before you go on.")));
    assert_eq!(of("bored"), pair("Stands still at 2 of 5", ""), "a reason of a newer host");
    let offer = "Bima can keep going until it is done.";
    assert_eq!(card(json!({}), &about(None), true), pair("Not done yet, 2 of 5.", offer));
}

#[test]
fn a_card_that_waits_says_until_when_and_for_what() {
    let next = about(Some("at 14:00"));
    let reply = json!({"state": "waiting", "said": "Waiting for the reply from Takengon Beans"});
    let why = "Waiting for the reply from Takengon Beans.";
    assert_eq!(card(reply.clone(), &next, true), pair("2 of 5 · Bima looks again at 14:00", why));
    assert_eq!(card(reply.clone(), &about(None), true), pair("2 of 5 · Bima looks again later", why));
    assert_eq!(card(reply, &About { paused: true, ..next }, true), pair("Paused at 2 of 5", why));
    let limit = json!({"state": "waiting", "why": "ai_limit"});
    assert_eq!(card(limit, &next, true), pair("2 of 5 · goes on by itself at 14:00", "ChatGPT's limit is reached."));
}

/// In a group at 320 px the line has 121 px beside Stop, which is 18 letters, and two lines at most.
#[test]
fn on_a_phone_the_line_says_how_far_it_is_and_breaks_at_no_number() {
    let of = |fields: Value, next: Option<&str>| {
        let mut all = json!({"state": "working", "rounds": 10, "workedMs": 6 * MINUTE});
        all.as_object_mut().expect("fields").extend(fields.as_object().expect("fields").clone());
        let words = words(&read(all), &about(next), Reader { asks: true, phone: true });
        (words.line.replace('\u{a0}', "_"), words.more)
    };
    let line = |fields: Value| of(fields, None).0;
    assert_eq!(line(json!({"phase": "round"})), "2_of_5 · round_10_of_10");
    assert_eq!(line(json!({"phase": null})), "2_of_5 · round_10_of_10");
    assert_eq!(line(json!({"phase": "last_look"})), "2_of_5 · last check");
    assert_eq!(line(json!({"phase": "free_place"})), "2_of_5 · waits for Bima");
    assert_eq!(line(json!({"phase": "your_message"})), "2_of_5 · your message first");
    assert_eq!(line(json!({"phase": "needs_you"})), "Needs you: 2_of_5 so far");
    let seen = json!({"text": "A shop", "done": true, "found": "seen"});
    let done = json!({"state": "ended", "why": "done", "rounds": 7, "workedMs": 85 * MINUTE, "total": 2, "parts": [seen, seen]});
    assert_eq!(line(done), "Done, 2_of_2 · 7_rounds · 1_h_25_min");
    let waits = of(json!({"state": "waiting", "said": "Waiting for the reply from Takengon Beans"}), Some("tomorrow at 08:00"));
    let until = "Waiting for the reply from Takengon Beans. Bima looks again tomorrow at 08:00.";
    assert_eq!(waits, pair("2_of_5 · waits", until), "when it goes on stands over the buttons");
}

#[test]
fn who_may_only_look_is_asked_for_nothing() {
    let of = |fields: Value| card(fields, &about(None), false);
    assert_eq!(of(json!({})), pair("Not done yet, 2 of 5.", ""));
    let limit = json!({"state": "halted", "why": "limit", "rounds": 10});
    assert_eq!(of(limit), pair("Stands still at 2 of 5", "10 rounds used. 2 of 5 so far."));
    assert_eq!(of(json!({"state": "halted", "why": "asks"})), pair("Needs you: 2 of 5 so far", "Bima has a question."));
    let often = "They asked each other as often as you allow.";
    assert_eq!(of(json!({"state": "halted", "why": "hand_offs"})), pair("Stands still at 2 of 5", often));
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
fn a_file_is_found_however_its_proof_is_written() {
    let home = "/home/owner/.troupe/crew/bima";
    let whole = format!("{home}/prices.csv");
    for words in ["prices.csv", "`prices.csv`", "[the list](prices.csv)", "prices.csv:12", "~/.troupe/crew/bima/prices.csv"] {
        assert_eq!(file_in(words, home), "prices.csv", "{words}");
    }
    assert_eq!(file_in(&format!("file://{whole}"), home), whole);
    assert_eq!(file_in("~/.troupe/crew/bima/lists/Price list.csv", home), "lists/Price list.csv");
    assert_eq!(file_in("~/Documents/prices.csv", home), "~/Documents/prices.csv", "that is not in the folder");
}

#[test]
fn a_part_says_when_nobody_checked_it() {
    let of = |found: &str, done: bool| read(json!({"parts": [{"text": "A part", "done": done, "found": found}]}));
    assert_eq!(part_word(&of("seen", true).parts[0], false), "Done");
    assert_eq!(part_word(&of("unchecked", true).parts[0], false), "Done · not checked");
    assert_eq!(part_word(&of("unchecked", true).parts[0], true), "Not checked");
    assert_eq!(part_word(&of("missing", false).parts[0], true), "Not yet", "a word that nobody takes for a button");
}

#[test]
fn more_than_were_asked_for_is_not_more_than_all() {
    let done = |text: &str| json!({"text": text, "done": true, "found": "seen"});
    let three = json!([done("Gayo"), done("Takengon"), done("Aceh")]);
    assert_eq!(count(&read(json!({"parts": three, "total": 2}))).as_deref(), Some("2 of 2"));
    assert_eq!(count(&read(json!({"total": null}))).as_deref(), Some("2 of 3"));
}

/// "0 of 1" is how a machine says "not yet".
#[test]
fn a_job_of_one_part_is_done_or_is_not_and_counts_nothing() {
    let of = |fields: Value, done: bool| {
        let part = json!([{"text": "The new price", "done": done, "found": if done { "seen" } else { "missing" }}]);
        let mut all = json!({"goal": "Pak Budi's answer", "total": null, "parts": part, "state": "working", "rounds": 3});
        all.as_object_mut().expect("fields").extend(fields.as_object().expect("fields").clone());
        all
    };
    let open = |fields: Value| card(of(fields, false), &about(Some("at 14:00")), true).0;
    assert_eq!(open(json!({"state": "offered", "rounds": 0})), "Not done yet.");
    assert_eq!(open(json!({"phase": "round"})), "Round 3 of 10");
    assert_eq!(open(json!({"rounds": 0})), "Not done yet");
    assert_eq!(open(json!({"phase": "your_message"})), "Goes on after your message");
    assert_eq!(open(json!({"phase": "needs_you"})), "Needs you");
    assert_eq!(open(json!({"state": "waiting"})), "Bima looks again at 14:00");
    assert_eq!(open(json!({"state": "waiting", "why": "ai_limit"})), "Goes on by itself at 14:00");
    assert_eq!(open(json!({"state": "halted", "why": "restarted"})), "Stands still");
    let spent = card(of(json!({"state": "halted", "why": "limit", "rounds": 10}), false), &about(None), true);
    assert_eq!(spent, pair("# Keep going?", "10 rounds used."));
    let ended = |fields: Value, done: bool| {
        let mut all = json!({"state": "ended", "why": "done"});
        all.as_object_mut().expect("fields").extend(fields.as_object().expect("fields").clone());
        says(of(all, done))
    };
    assert_eq!(ended(json!({"workedMs": 24 * MINUTE}), true), "Done · 3 rounds · 24 min");
    let word = json!({"parts": [{"text": "The new price", "done": true, "found": "unchecked"}]});
    assert_eq!(ended(word, true), "Done. That is only Bima's word.");
    assert_eq!(ended(json!({"why": "stopped"}), false), "Stopped by you");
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

#[test]
fn an_answer_says_which_round_it_is_unless_the_card_does() {
    let of = |turn: &str, fields: Value| {
        let mut all = json!({"state": "working", "phase": "round", "rounds": 3, "roundTurns": ["r1", "r2", "r3"]});
        all.as_object_mut().expect("fields").extend(fields.as_object().expect("fields").clone());
        round_words(&read(all), turn)
    };
    assert_eq!(of("r2", json!({})).as_deref(), Some("round 2 of 10"));
    assert_eq!(of("r3", json!({})), None, "the card names the round that runs");
    assert_eq!(of("r3", json!({"phase": "your_message"})).as_deref(), Some("round 3 of 10"), "here it says something else");
    assert_eq!(of("r3", json!({"state": "ended", "why": "done"})).as_deref(), Some("round 3 of 10"));
    assert_eq!(of("r3", json!({"roundsMax": 2, "phase": "last_look"})).as_deref(), Some("last check"));
    assert_eq!(of("r1", json!({"rounds": 1, "roundTurns": ["r1"], "words": "Find five."})).as_deref(), Some("round 1 of 10"));
    assert_eq!(of("u1", json!({})), None, "what came before the job is no round");
}

#[test]
fn the_last_answer_there_is_never_stands_behind_the_row() {
    let of = |fields: Value| {
        let mut all = json!({"state": "working", "roundTurns": ["r1", "r2", "r3"]});
        all.as_object_mut().expect("fields").extend(fields.as_object().expect("fields").clone());
        earlier(&read(all)).to_vec()
    };
    assert_eq!(of(json!({"phase": "round"})), ["r1"], "the third has said nothing yet");
    assert_eq!(of(json!({"phase": "needs_you"})), ["r1"]);
    assert_eq!(of(json!({"phase": null})), ["r1"], "the third may be queued and nobody said so");
    assert_eq!(of(json!({"phase": "free_place"})), ["r1"], "the third waits for its turn");
    assert_eq!(of(json!({"state": "halted", "why": "stuck"})), ["r1", "r2"]);
    assert_eq!(of(json!({"state": "ended", "why": "done"})), ["r1", "r2"]);
    assert!(of(json!({"phase": "round", "roundTurns": ["r1", "r2"]})).is_empty());
    assert!(of(json!({"roundTurns": []})).is_empty());
}

#[test]
fn an_answer_in_between_changes_the_job_or_leaves_it_as_it_is() {
    let waits = |until: i64| read(json!({"state": "waiting", "nextAt": until}));
    assert!(stays(&waits(NOW + 1), &waits(NOW + 1)));
    assert!(!stays(&waits(NOW + 1), &waits(NOW + 2)), "it waits longer now");
    let asks = |said: &str| read(json!({"state": "halted", "why": "asks", "said": said}));
    assert!(!stays(&asks("Which size?"), &asks("Which colour?")));

    let works = |phase: Option<&str>| read(json!({"state": "working", "phase": phase}));
    let ended = |why: &str| read(json!({"state": "ended", "why": why}));
    for was in [waits(NOW + 1), asks("Which size?"), works(None), works(Some("your_message"))] {
        assert!(took_answer(&was, &ended("done")));
        assert!(!took_answer(&was, &ended("stopped")), "they did that themselves");
        assert!(!took_answer(&was, &works(Some("round"))), "it goes on");
    }
    assert!(!took_answer(&works(Some("round")), &ended("done")), "that was the round");

    let job = |state: &str| read(json!({"state": state, "turnId": "u1", "roundTurns": ["r1"]}));
    let is_its = |state: &str, turns: [&str; 3]| turns.map(|turn| is_its_turn(&job(state), turn));
    assert_eq!(is_its("working", ["u1", "r1", "u2"]), [true, true, false]);
    assert_eq!(is_its("offered", ["u1", "r1", "u2"]), [false; 3], "what came before an offer is an answer like any other");
}

#[test]
fn the_person_hears_once_that_a_job_is_done_or_needs_them() {
    let job = |rev: u64, state: &str, why: Option<&str>| read(json!({"rev": rev, "state": state, "why": why}));
    let working = job(6, "working", None);
    assert_eq!(news(&working, &job(7, "ended", Some("done"))), Some(News::Done));
    assert_eq!(news(&working, &job(7, "halted", Some("asks"))), Some(News::Asks));
    assert_eq!(news(&job(6, "waiting", None), &job(7, "halted", Some("ai_limit"))), Some(News::Asks));
    assert_eq!(news(&working, &job(7, "waiting", None)), None, "it goes on by itself");
    assert_eq!(news(&job(6, "halted", Some("asks")), &job(7, "working", None)), None);
    for why in ["stopped", "declined", "left", "replaced"] {
        assert_eq!(news(&working, &job(7, "ended", Some(why))), None, "{why} is no news of the teammate");
    }
    assert_eq!(news(&working, &job(7, "ended", Some("chat_gone"))), Some(News::Asks), "it is not done and goes on no more");
    assert_eq!(news(&working, &job(6, "ended", Some("done"))), None, "the same word again");
    assert_eq!(news(&job(1, "offered", None), &job(7, "ended", Some("done"))), None, "the answer itself is told");

    let asked = |rev: u64, said: &str| read(json!({"rev": rev, "state": "halted", "why": "asks", "said": said}));
    let first = asked(6, "Which size?");
    assert_eq!(news(&first, &asked(7, "Which colour?")), Some(News::Asks), "another question");
    assert_eq!(news(&first, &asked(7, "Which size?")), None);
    assert_eq!(news(&first, &job(7, "halted", Some("asks"))), None, "the answer took the question back and still runs");
    assert_eq!(news(&first, &job(7, "halted", Some("failed"))), Some(News::Asks));
    assert_eq!(news(&first, &job(7, "ended", Some("done"))), Some(News::Done), "the answer was all it needed");
}
