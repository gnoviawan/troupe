//! One notice for a job, in whatever order this device hears of the job and of its turns.

use model::crew::CrewPage;
use model::notify::Target;
use serde_json::{Value, json};

use super::WORD;
use crate::State;
use crate::crew::works_group_scenes::{group_until_hand_offs_scene, of_group};
use crate::crew::works_scenes::{CHAT, at_work, job, talk, works};

const FINISHED: &str = "Finished “Five suppliers for Gayo beans”";
const QUESTION: &str = "Has a question about “Five suppliers for Gayo beans”: Which size?";
/// An answer that is no part of the job. He says nothing in these tests.
const ANSWERED: &str = "Bima is done.";

/// What the computer says of Bima's chat.
fn says(s: &mut State, event: Value) {
    s.acp_step(serde_json::from_value(event).expect("an event"));
    s.flush_chat();
}

fn begins(s: &mut State, turn: &str) {
    let content = json!([{ "type": "text", "text": "Go on." }]);
    says(s, json!({ "_onUserPrompt": [{ "sessionId": CHAT, "turnId": turn, "content": content }, null] }));
}

fn ends(s: &mut State, turn: &str) {
    says(s, json!({ "_onPromptComplete": [{ "agentId": "assistant", "sessionId": CHAT, "turnId": turn, "stopReason": "end_turn" }, null] }));
}

/// The person writes to him, and he is through with the answer at the second `at`. Answers when the
/// app looks again by itself.
fn answers(s: &mut State, turn: &str, at: f64) -> Option<f64> {
    begins(s, turn);
    s.notify_tick(at - 0.5, true);
    ends(s, turn);
    s.notify_tick(at, true).1
}

/// This device hears of the job.
fn hears(s: &mut State, work: Value) {
    s.crew_works_watched(&json!({ "works": [work] }), true);
}

/// The job after `rounds` rounds, each of them the turn `r<n>`.
fn after(rounds: u32, fields: Value) -> Value {
    let turns: Vec<String> = (1..=rounds).map(|n| format!("r{n}")).collect();
    let mut out = json!({ "rev": 2 * rounds + 1, "rounds": rounds, "roundTurns": turns });
    out.as_object_mut().expect("a job").extend(fields.as_object().expect("fields").clone());
    out
}

/// The job in its round `n`.
fn round(n: u32) -> Value {
    at_work(&after(n, json!({ "rev": 2 * n })))
}

/// The job between two rounds.
fn between(rounds: u32) -> Value {
    at_work(&after(rounds, json!({ "phase": null })))
}

fn done() -> Value {
    job(&after(3, json!({ "rev": 40, "state": "ended", "why": "done" })))
}

fn asks() -> Value {
    job(&after(3, json!({ "rev": 40, "state": "halted", "why": "asks", "said": "Which size?" })))
}

/// The job waits until `until`.
fn waits(rev: u32, until: i64) -> Value {
    job(&after(3, json!({ "rev": rev, "state": "waiting", "nextAt": until })))
}

/// Bima is in the third round of his job, with his chat on screen.
fn beside_him() -> State {
    let mut s = State::default();
    talk(&mut s, false);
    let session = json!({
        "id": CHAT, "agentId": "assistant", "status": "active", "title": "Bima", "activeTurn": false, "openTurnId": null, "projectId": "__unassigned__",
    });
    s.session.chat.acp.sessions.insert(CHAT.into(), serde_json::from_value(session).expect("a session"));
    works(&mut s, &[round(3)]);
    begins(&mut s, "r3");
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

/// The round is over, and the job stands as `work`.
fn stands(work: Value) -> State {
    let mut s = away();
    ends(&mut s, "r3");
    hears(&mut s, work);
    s.notify_tick(1.0, true);
    s
}

fn bodies(s: &State) -> Vec<&str> {
    s.notify.sent.iter().map(|notice| notice.body.as_str()).collect()
}

#[test]
fn ten_rounds_and_their_end_are_one_notice() {
    let mut s = away();
    for n in 3..10 {
        ends(&mut s, &format!("r{n}"));
        s.notify_tick(f64::from(n), true);
        hears(&mut s, between(n));
        hears(&mut s, round(n + 1));
        begins(&mut s, &format!("r{}", n + 1));
        s.notify_tick(f64::from(n) + 0.5, true);
    }
    assert!(bodies(&s).is_empty(), "another round follows each of them");
    ends(&mut s, "r10");
    s.notify_tick(10.0, true);
    hears(&mut s, job(&after(10, json!({ "state": "ended", "why": "done" }))));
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
    ends(&mut s, "r3");
    s.notify_tick(2.0, true);
    assert_eq!(bodies(&s), [FINISHED]);

    // Both before the app looks.
    let mut s = stands(done());
    assert_eq!(bodies(&s), [FINISHED]);

    // What he answers after that is told as ever.
    answers(&mut s, "u2", 3.0);
    assert_eq!(bodies(&s), [FINISHED, ANSWERED]);

    // The link was away for two rounds, and the word of the job is the first that comes.
    let mut s = away();
    ends(&mut s, "r3");
    hears(&mut s, job(&after(5, json!({ "state": "ended", "why": "done" }))));
    s.notify_tick(1.0, true);
    answers(&mut s, "r4", 2.0);
    answers(&mut s, "r5", 3.0);
    assert_eq!(bodies(&s), [FINISHED], "each round has its id");
}

#[test]
fn the_answer_to_his_question_waits_for_what_it_did_to_the_job() {
    let mut s = stands(asks());
    assert_eq!(bodies(&s), [QUESTION], "and not that he finished");
    assert_eq!(answers(&mut s, "u2", 5.0), Some(5.0 + WORD), "the app looks again by itself");
    hears(&mut s, at_work(&after(3, json!({ "rev": 41, "phase": null }))));
    s.notify_tick(30.0, true);
    assert_eq!(bodies(&s), [QUESTION], "another round follows");

    let all = || job(&after(3, json!({ "rev": 41, "state": "ended", "why": "done" })));
    let mut s = stands(asks());
    answers(&mut s, "u2", 5.0);
    hears(&mut s, all());
    s.notify_tick(30.0, true);
    assert_eq!(bodies(&s), [QUESTION, FINISHED], "that was all he needed");

    // The same, and the word of the job is here before the end of the answer.
    let mut s = stands(asks());
    begins(&mut s, "u2");
    s.notify_tick(5.0, true);
    hears(&mut s, all());
    ends(&mut s, "u2");
    s.notify_tick(6.0, true);
    s.notify_tick(30.0, true);
    assert_eq!(bodies(&s), [QUESTION, FINISHED]);

    let mut s = stands(asks());
    answers(&mut s, "u2", 5.0);
    assert_eq!(bodies(&s).len(), 1);
    s.notify_tick(5.0 + WORD, true);
    s.notify_tick(30.0, true);
    assert_eq!(bodies(&s), [QUESTION, ANSWERED], "nobody said anything of the job");

    // In the answer he says that he goes on, so the question is gone before the answer is over.
    let mut s = stands(asks());
    begins(&mut s, "u2");
    s.notify_tick(5.0, true);
    hears(&mut s, job(&after(3, json!({ "rev": 41, "state": "halted", "why": "asks" }))));
    s.notify_tick(6.0, true);
    ends(&mut s, "u2");
    hears(&mut s, at_work(&after(3, json!({ "rev": 42, "phase": null }))));
    s.notify_tick(30.0, true);
    assert_eq!(bodies(&s), [QUESTION], "the person has answered it");

    let mut s = stands(asks());
    answers(&mut s, "u2", 5.0);
    begins(&mut s, "r4");
    s.notify_tick(30.0, true);
    assert_eq!(bodies(&s), [QUESTION], "he is at work again, and the word of the job is late");
}

#[test]
fn an_answer_that_leaves_the_job_as_it_was_is_told() {
    let two_o_clock = crate::ids::now_ms() as i64 + 3_600_000;
    let mut s = stands(waits(40, two_o_clock));
    answers(&mut s, "u2", 5.0);
    assert!(bodies(&s).is_empty(), "the job may tell more");
    hears(&mut s, waits(41, two_o_clock));
    s.notify_tick(5.1, true);
    assert_eq!(bodies(&s), [ANSWERED]);

    // The word of the job is here before the end of the answer.
    begins(&mut s, "u3");
    hears(&mut s, waits(42, two_o_clock));
    ends(&mut s, "u3");
    s.notify_tick(10.0, true);
    s.notify_tick(10.0 + WORD, true);
    assert_eq!(bodies(&s), [ANSWERED; 2]);

    answers(&mut s, "u4", 20.0);
    hears(&mut s, waits(43, two_o_clock + 60_000));
    s.notify_tick(30.0, true);
    assert_eq!(bodies(&s), [ANSWERED; 2], "the job waits longer for it, and tells later");
}

#[test]
fn what_a_paused_teammate_answers_is_told_once() {
    let pause = |s: &mut State, paused: bool| s.crew.members.iter_mut().find(|m| m.id == "bima").expect("Bima").paused = paused;
    let paused = || {
        let mut s = stands(between(3));
        pause(&mut s, true);
        answers(&mut s, "u2", 5.0);
        assert!(bodies(&s).is_empty(), "the answer may have ended the job");
        s
    };
    let mut s = paused();
    hears(&mut s, at_work(&after(3, json!({ "rev": 8, "phase": null }))));
    s.notify_tick(5.1, true);
    s.notify_tick(30.0, true);
    assert_eq!(bodies(&s), [ANSWERED], "no round follows that could tell more");
    pause(&mut s, false);
    answers(&mut s, "u3", 40.0);
    s.notify_tick(60.0, true);
    assert_eq!(bodies(&s), [ANSWERED], "the next round follows, and the job tells at its end");

    let mut s = paused();
    hears(&mut s, done());
    s.notify_tick(30.0, true);
    assert_eq!(bodies(&s), [FINISHED], "it did end the job");
}

/// His AI reached its limit, or a sub-agent reported: the computer goes on with the round in a turn
/// of its own.
#[test]
fn the_rest_of_a_round_is_told_like_the_round() {
    for rest in ["claude-limit-1", "subagent-wake-1"] {
        let mut s = away();
        ends(&mut s, "r3");
        begins(&mut s, rest);
        s.notify_tick(1.0, true);
        ends(&mut s, rest);
        hears(&mut s, done());
        s.notify_tick(2.0, true);
        s.notify_tick(30.0, true);
        assert_eq!(bodies(&s), [FINISHED], "{rest}");

        let mut s = away();
        ends(&mut s, "r3");
        begins(&mut s, rest);
        s.notify_tick(1.0, true);
        ends(&mut s, rest);
        hears(&mut s, waits(40, crate::ids::now_ms() as i64 + 3_600_000));
        s.notify_tick(2.0, true);
        s.notify_tick(30.0, true);
        assert!(bodies(&s).is_empty(), "{rest}: he waits for something");
    }
}

/// The person wrote it while he worked, so the app sends it in the moment the round is over.
#[test]
fn the_answer_to_a_message_that_waited_in_the_app_is_told_beside_the_job() {
    let mut s = away();
    ends(&mut s, "r3");
    begins(&mut s, "u2");
    hears(&mut s, done());
    s.notify_tick(1.0, true);
    assert_eq!(bodies(&s), [FINISHED], "the job");
    ends(&mut s, "u2");
    s.notify_tick(5.0, true);
    assert_eq!(bodies(&s), [FINISHED, ANSWERED], "and the answer");
}

#[test]
fn a_wait_and_a_stop_are_quiet() {
    let stopped = job(&after(3, json!({ "state": "ended", "why": "stopped" })));
    for work in [stopped, waits(40, crate::ids::now_ms() as i64 + 3_600_000)] {
        let mut s = stands(work.clone());
        s.notify_tick(30.0, true);
        assert!(bodies(&s).is_empty(), "{work}");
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
        s.notify.sent.iter().map(|notice| notice.title.clone()).collect::<Vec<_>>()
    };
    assert_eq!(told(|s| s.open_crew_page(CrewPage::Schedule)), ["Bima in Shop team"]);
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
    let gone = job(&after(3, json!({ "state": "ended", "why": "chat_gone" })));
    assert_eq!(told(today(), gone), 1, "a job that lost its chat is on no list there");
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
