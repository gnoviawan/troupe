//! One notice for a job, in whatever order this device hears of the job and of its turns.

use model::crew::CrewPage;
use model::notify::Target;
use serde_json::{Value, json};

use super::{WORD, turn_end_seq};
use crate::State;
use crate::crew::works_group_scenes::{group_until_hand_offs_scene, of_group};
use crate::crew::works_scenes::{CHAT, at_work, job, talk, works};

const FINISHED: &str = "Bima — finished";
const QUESTION: &str = "Bima — has a question";

/// Bima's chat as this device has it, with or without an open turn.
fn turn(s: &mut State, open: bool) {
    let session = json!({
        "id": CHAT, "agentId": "assistant", "status": "active", "title": "Bima", "activeTurn": open, "openTurnId": null, "projectId": "__unassigned__",
    });
    s.session.chat.acp.sessions.insert(CHAT.into(), serde_json::from_value(session).expect("a session"));
}

/// This device hears that his turn ended.
fn ends(s: &mut State) {
    let seq = turn_end_seq(&s.session.chat.acp, CHAT) + 1;
    s.session.chat.acp.turn_end_notices.insert(CHAT.into(), json!({ "seq": seq, "stopReason": "end_turn" }));
    turn(s, false);
}

/// The person writes to him and he answers. Ends at the second `at`.
fn answers(s: &mut State, at: f64) -> Option<f64> {
    turn(s, true);
    s.notify_tick(at - 0.5, true);
    ends(s);
    s.notify_tick(at, true).1
}

/// This device hears of the job.
fn hears(s: &mut State, work: Value) {
    s.crew_works_watched(&json!({ "works": [work] }), true);
}

/// Bima works on his job, with his chat on screen.
fn beside_him() -> State {
    let mut s = State::default();
    talk(&mut s, true);
    turn(&mut s, true);
    works(&mut s, &[at_work(&json!({}))]);
    s.push.hide_content = false;
    s.notify_tick(0.0, true);
    s
}

/// The same, and the person is on another page.
fn away() -> State {
    let mut s = beside_him();
    s.open_crew_page(CrewPage::Schedule);
    s
}

fn done() -> Value {
    job(&json!({ "rev": 40, "state": "ended", "why": "done" }))
}

fn asks() -> Value {
    job(&json!({ "rev": 40, "state": "halted", "why": "asks", "said": "Which size?" }))
}

fn bodies(s: &State) -> Vec<&str> {
    s.notify.sent.iter().map(|notice| notice.body.as_str()).collect()
}

#[test]
fn ten_rounds_and_their_end_are_one_notice() {
    let mut s = away();
    for round in 1..=10 {
        ends(&mut s);
        s.notify_tick(f64::from(round), true);
        hears(&mut s, at_work(&json!({ "rev": 6 + round, "rounds": round })));
        turn(&mut s, true);
        s.notify_tick(f64::from(round) + 0.5, true);
    }
    assert!(bodies(&s).is_empty(), "another round follows each of them");
    ends(&mut s);
    s.notify_tick(11.0, true);
    hears(&mut s, done());
    s.notify_tick(30.0, true);
    assert_eq!(bodies(&s), [FINISHED]);
    assert_eq!(s.notify.sent[0].target, Some(Target::Chat(CHAT.into())));
}

#[test]
fn the_end_is_told_once_in_whatever_order_it_is_heard() {
    // The job first, while the chat still says that he works.
    let mut s = away();
    hears(&mut s, done());
    s.notify_tick(1.0, true);
    ends(&mut s);
    s.notify_tick(2.0, true);
    assert_eq!(bodies(&s), [FINISHED]);

    // Both before the app looks.
    let mut s = away();
    ends(&mut s);
    hears(&mut s, done());
    s.notify_tick(1.0, true);
    assert_eq!(bodies(&s), [FINISHED]);

    // What he answers after that is told as ever.
    answers(&mut s, 3.0);
    assert_eq!(bodies(&s), [FINISHED; 2]);
}

#[test]
fn the_answer_to_his_question_waits_for_what_it_did_to_the_job() {
    let asked = || {
        let mut s = away();
        ends(&mut s);
        hears(&mut s, asks());
        s.notify_tick(1.0, true);
        assert_eq!(bodies(&s), [QUESTION], "and not that he finished");
        s
    };
    let mut s = asked();
    assert_eq!(answers(&mut s, 5.0), Some(5.0 + WORD), "the app looks again by itself");
    hears(&mut s, at_work(&json!({ "rev": 41 })));
    s.notify_tick(30.0, true);
    assert_eq!(bodies(&s), [QUESTION], "another round follows");

    let mut s = asked();
    answers(&mut s, 5.0);
    hears(&mut s, job(&json!({ "rev": 41, "state": "ended", "why": "done" })));
    s.notify_tick(30.0, true);
    assert_eq!(bodies(&s), [QUESTION, FINISHED], "that was all he needed");

    let mut s = asked();
    answers(&mut s, 5.0);
    assert_eq!(bodies(&s).len(), 1);
    s.notify_tick(5.0 + WORD, true);
    s.notify_tick(30.0, true);
    assert_eq!(bodies(&s), [QUESTION, FINISHED], "he said nothing of the job");
}

#[test]
fn a_wait_and_a_stop_are_quiet() {
    let stopped = json!({ "rev": 40, "state": "ended", "why": "stopped" });
    let waits = json!({ "rev": 40, "state": "waiting", "nextAt": crate::ids::now_ms() as i64 + 3_600_000 });
    for is in [stopped, waits] {
        let mut s = away();
        ends(&mut s);
        hears(&mut s, job(&is));
        s.notify_tick(1.0, true);
        s.notify_tick(30.0, true);
        assert!(bodies(&s).is_empty(), "{is}");
    }
}

#[test]
fn a_job_in_a_group_is_told_with_its_group() {
    let told = |show: fn(&mut State)| {
        let mut s = State::default();
        group_until_hand_offs_scene(&mut s);
        s.push.hide_content = false;
        show(&mut s);
        hears(&mut s, of_group(&json!({ "rev": 40, "state": "ended", "why": "done" })));
        s.notify.sent.iter().map(|notice| notice.body.clone()).collect::<Vec<_>>()
    };
    assert_eq!(told(|s| s.open_crew_page(CrewPage::Schedule)), ["Bima in Shop team — finished"]);
    assert!(told(|_| {}).is_empty(), "the group is on screen");
    assert_eq!(told(|s| s.notify.focused = false).len(), 1, "in a window nobody looks at");
}

#[test]
fn nobody_is_told_what_they_look_at_or_turned_off() {
    let told = |mut s: State, work: Value| {
        hears(&mut s, work);
        s.notify.sent.len()
    };
    assert_eq!((told(beside_him(), done()), told(beside_him(), asks())), (0, 0), "his chat is on screen");
    let today = || {
        let mut s = away();
        s.open_crew_page(CrewPage::Today);
        s
    };
    assert_eq!(told(today(), asks()), 0, "Today lists what needs the person");
    assert_eq!(told(today(), done()), 1);
    let without = |setting: &str| {
        let mut s = away();
        s.settings.settings.insert(setting.into(), Value::Bool(false));
        s
    };
    let (finished, needs_you) = ("notifyOnAgentChatTurnFinished", "notifyOnAgentChatNeedsYou");
    assert_eq!((told(without(finished), done()), told(without(finished), asks())), (0, 1));
    assert_eq!((told(without(needs_you), done()), told(without(needs_you), asks())), (1, 0));
}

#[test]
fn what_was_so_at_the_start_is_not_told_and_what_a_lost_link_missed_is() {
    let mut s = State::default();
    talk(&mut s, false);
    s.open_crew_page(CrewPage::Schedule);
    works(&mut s, &[asks()]);
    assert!(bodies(&s).is_empty());

    let mut s = away();
    s.crew_ui.works.relink();
    works(&mut s, &[done()]);
    works(&mut s, &[done()]);
    assert_eq!(bodies(&s), [FINISHED]);
}
