//! The jobs that teammates go on with, on Today, in the rail and in Activity: each stands once in
//! each of them, whatever its rounds and the parts they hand on do.

use model::crew::CrewPage;
use rune::Runtime;
use serde_json::{Value, json};

use crate::crew::routines::RunsOf;
use crate::crew::{until_at_end, until_at_work as at_work, until_cafes as cafes, until_day as day_of, until_job as job, until_next};
use crate::crew_groups_tests::{says, update};
use crate::crew_initiative_tests::text_of;
use crate::tests::{present, runtime_with, tap};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 1400.0);
const GOAL: &str = "Five suppliers for Gayo beans";
const CAFES: &str = "What six cafés nearby ask for a manual brew";
const WORKING: &str = "crew-today-working-now";
const ROW: &str = "crew-today-row-job-beans";

/// Bima's job between two rounds.
fn between() -> Value {
    at_work(&json!({"phase": null, "workingSince": null}))
}

fn drawn(s: State, size: (f32, f32)) -> Runtime<State> {
    let mut rt = runtime_with(s, size);
    rt.settle_all();
    rt
}

fn day(works: &[Value], sessions: &Value) -> State {
    let mut s = State::default();
    day_of(&mut s, works, sessions);
    s
}

/// How many texts on screen have these words in them.
fn times(rt: &Runtime<State>, words: &str) -> usize {
    rt.elements().iter().filter(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(words))).count()
}

fn label(rt: &Runtime<State>, key: &str) -> String {
    let found = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting);
    found.unwrap_or_else(|| panic!("no element keyed {key}")).label.unwrap_or_default()
}

fn date(rt: &Runtime<State>) -> String {
    text_of(rt, "crew-today-date").expect("the date").replace('\u{a0}', " ")
}

fn asks_bima() -> Value {
    json!({"requests": [{
        "requestId": "perm-bima", "agentId": "assistant", "sessionId": "crew-bima", "memberId": "bima", "state": "pending",
        "createdAt": crate::ids::now_ms() as i64, "title": "Send an email to Aceh Highland Coffee",
        "options": [{"optionId": "yes", "name": "Allow", "kind": "allow_once"}, {"optionId": "no", "name": "Reject", "kind": "reject_once"}],
    }]})
}

#[test]
fn a_job_of_a_group_stands_once_while_a_teammate_does_a_part_of_it() {
    for size in [DESKTOP, PHONE] {
        let mut s = State::default();
        crew::today_until_scene(&mut s);
        let rt = drawn(s, size);
        assert!(says(&rt, &format!("Mia is working on “{CAFES}” in Shop team")) && says(&rt, "3 of 6"), "{size:?}");
        assert_eq!(times(&rt, CAFES), 1, "{size:?}");
        let line = rt.elements().into_iter().find(|e| e.text.as_deref().is_some_and(|text| text.contains(CAFES))).expect("her line");
        assert!(size == DESKTOP || line.rect[3] > 50.0, "a phone has room for the group after a long title: {:?}", line.rect);
        assert!(!present(&rt, "crew-today-row-shop-raka"), "Raka's part is Mia's job");
        assert!(present(&rt, "crew-today-row-crew-leo") && !present(&rt, "crew-today-row-crew-bima"));
        assert!(date(&rt).contains("3 working · 1 done today"), "{size:?}: {}", date(&rt));
    }
    // What Raka does for the group and for nobody's job has a row of its own.
    let mut s = day(&[], &json!({"shop-raka": {"busy": true}}));
    let mia = cafes(&mut s, &json!({"roundTurns": ["crew-t-mia-1"]}));
    s.crew_works_watched(&json!({"works": [mia]}), false);
    assert!(present(&drawn(s, DESKTOP), "crew-today-row-shop-raka"));
}

#[test]
fn a_routine_whose_answer_goes_on_stands_once_from_the_offer_to_the_end() {
    const RAN: &str = "crew-today-done-search";
    let now = crate::ids::now_ms() as i64;
    let run = json!({
        "runId": "search", "routineId": "r", "routineName": "Weekly search", "memberId": "bima", "trigger": "scheduled",
        "scheduledFor": now, "startedAt": now, "finishedAt": now, "status": "succeeded", "chatId": "crew-bima",
    });
    let of_run = |mut work: Value| {
        work["turnId"] = json!("routine-search");
        work["endedAt"] = if work["state"] == "ended" { json!(now) } else { Value::Null };
        work
    };
    let mut s = day(&[of_run(job(&json!({})))], &json!({}));
    s.crew_ui.routines.fill(RunsOf::Today, &json!({"runs": [run]}));
    let mut rt = drawn(s, DESKTOP);
    assert!(present(&rt, RAN) && says(&rt, "2 of 5 so far"), "the offer stands at the run");
    assert!(times(&rt, GOAL) == 0 && !present(&rt, "crew-waiting"), "an offer needs no answer");

    update(&mut rt, |s| s.crew_works_watched(&json!({"works": [of_run(between())]}), false));
    assert!(present(&rt, ROW) && !present(&rt, RAN) && times(&rt, GOAL) == 1);

    let parts: Vec<Value> = (1..=5).map(|n| json!({"text": format!("Supplier {n}"), "done": true, "found": "seen"})).collect();
    update(&mut rt, |s| s.crew_works_watched(&json!({"works": [of_run(until_at_end(&parts))]}), false));
    assert!(present(&rt, "crew-today-done-beans") && says(&rt, "5 of 5") && !present(&rt, WORKING) && !present(&rt, RAN));
    assert!(times(&rt, GOAL) == 1 && date(&rt).contains("1 done today"), "{}", date(&rt));
}

#[test]
fn a_round_that_asks_for_a_yes_is_one_thing_that_needs_the_person() {
    // The request can be here before the job says that it waits for it.
    for phase in ["needs_you", "round"] {
        for size in [DESKTOP, PHONE] {
            let mut s = day(&[at_work(&json!({"phase": phase}))], &json!({"crew-bima": {"busy": true, "needsYou": true}}));
            s.crew_ui.approvals.apply(&asks_bima()).expect("a request");
            let rt = drawn(s, size);
            assert!(says(&rt, "1 thing needs you") && times(&rt, GOAL) == 0, "{phase} at {size:?}");
            assert!(!present(&rt, WORKING) && !present(&rt, ROW), "{phase} at {size:?}");
            if size == DESKTOP {
                assert!(label(&rt, "crew-member-bima").starts_with("Bima, 1 needs you"));
            }
        }
    }
}

#[test]
fn a_job_that_stands_still_is_one_row_that_leads_to_its_card() {
    let mut s = State::default();
    crew::until_between_scene(&mut s);
    // More was said since, so the card is far above the end of the chat.
    until_next(&mut s);
    let said = s.session.chat.acp.messages.get_mut("crew-bima").expect("his chat");
    let after = said.last().expect("his answer").timestamp;
    said.extend((0..60).map(|n| {
        let blocks = json!([{"type": "text", "text": format!("Answer {n}, in a line of its own.")}]);
        let row = json!({"id": format!("later-{n}"), "role": "agent", "blocks": blocks, "streaming": false, "timestamp": after + f64::from(n)});
        serde_json::from_value(row).expect("a message")
    }));
    let spent = at_work(&json!({"state": "halted", "phase": null, "why": "limit", "rounds": 10, "answers": ["go_on", "stop"]}));
    s.crew_works_watched(&json!({"works": [spent]}), false);
    s.crew.enter(CrewPage::Today);
    let mut rt = drawn(s, DESKTOP);
    assert!(says(&rt, "1 thing needs you") && says(&rt, "10 rounds used. 2 of 5 so far."));
    assert!(says(&rt, &format!("Bima needs your answer on “{GOAL}”")) && times(&rt, GOAL) == 1);
    assert!(!present(&rt, "crew-work-beans") && !present(&rt, WORKING), "a row, and no copy of the card");
    assert_eq!(label(&rt, "crew-member-bima"), "Bima, 1 needs you");

    tap(&mut rt, "crew-today-answer-job-beans");
    assert_eq!(rt.state.crew.crew_page, CrewPage::Member { id: "bima".into() });
    // The test runtime has no poll of its own.
    for _ in 0..6 {
        rt.update_if(|s, tx| s.crew_work_way_tick(tx));
        rt.frame(0.016);
    }
    let card = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("crew-work-beans")).expect("the card").rect;
    assert!(card[1] >= 0.0 && card[1] < DESKTOP.1, "the card is on screen: {card:?}");
}

#[test]
fn a_groups_job_counts_on_the_groups_row_and_on_no_teammates() {
    let open = |size: (f32, f32)| {
        let mut s = State::default();
        crew::today_until_needs_scene(&mut s);
        drawn(s, size)
    };
    let rt = open(DESKTOP);
    assert!(says(&rt, "2 things need you") && times(&rt, CAFES) == 1);
    assert!(says(&rt, "May I write to the three that have no menu online?"), "the question itself");
    assert!(label(&rt, "crew-rail-group-shop-team").starts_with("Shop team, 1 needs you"));
    assert!(!label(&rt, "crew-member-mia").contains("needs you"));
    let mut rt = open(PHONE);
    tap(&mut rt, "crew-today-row-job-cafes");
    assert_eq!(rt.state.crew.crew_page, CrewPage::Group { id: "shop-team".into() });
}

#[test]
fn between_two_rounds_the_rail_still_says_that_they_work() {
    let in_crew = || day(&[between()], &json!({}));
    let in_code = || {
        let mut s = State::default();
        crew::code_groups_scene(&mut s);
        s.crew_rooms_activity(&json!({"groups": [], "handoffsRev": 1}));
        s.crew_works_watched(&json!({"works": [between()]}), false);
        s
    };
    for s in [in_crew(), in_code()] {
        let mut rt = drawn(s, DESKTOP);
        assert!(present(&rt, "crew-member-bima-busy"));
        assert_eq!(label(&rt, "crew-member-bima"), format!("Bima, working on “{GOAL}”, 2 of 5"));
        update(&mut rt, |s| s.crew_works_watched(&json!({"works": []}), false));
        assert!(!present(&rt, "crew-member-bima-busy"));
    }
    let mut s = in_code();
    s.crew.code_rail_collapsed = true;
    assert!(present(&drawn(s, DESKTOP), "code-crew-working"), "also with the section folded");
}

#[test]
fn a_job_that_goes_on_later_comes_up_and_nobody_works_on_it_until_then() {
    let next = crate::ids::now_ms() as i64 + 3 * 3_600_000;
    let later = at_work(&json!({"state": "waiting", "phase": null, "workingSince": null, "nextAt": next, "said": "Two have not answered yet."}));
    let mut rt = drawn(day(&[later], &json!({})), DESKTOP);
    assert!(present(&rt, "crew-today-later-beans") && times(&rt, GOAL) == 1);
    assert!(!present(&rt, WORKING) && !present(&rt, "crew-member-bima-busy") && date(&rt).contains("nobody needs you"));
    update(&mut rt, |s| s.crew.members.iter_mut().find(|m| m.id == "bima").expect("Bima").paused = true);
    assert_eq!(times(&rt, GOAL), 0, "it does not go on then");
}

#[test]
fn a_job_is_one_row_of_activity_and_opens_where_its_card_is() {
    let mut s = day(&[], &json!({}));
    s.crew_ui.routines.fill(RunsOf::Week, &json!({"runs": []}));
    let mia = cafes(&mut s, &json!({}));
    s.crew_works_watched(&json!({"works": [mia]}), false);
    s.crew.enter(CrewPage::Activity);
    let mut rt = drawn(s, DESKTOP);
    assert!(says(&rt, &format!("Mia is working on “{CAFES}”")) && times(&rt, CAFES) == 1);
    assert_eq!(times(&rt, "handed 1 job"), 0, "what a round handed on is in it");
    tap(&mut rt, "crew-activity-open-cafes");
    assert_eq!(rt.state.crew.crew_page, CrewPage::Group { id: "shop-team".into() });
}
