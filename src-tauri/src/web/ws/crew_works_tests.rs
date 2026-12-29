//! The card of a job, as a client watches and presses it.

use super::*;
use crate::crew::rooms::works::tests::told;
use crate::crew::rooms::works::TurnBy;
use crate::crew::turns::role_envelope;

const ANSWER: &str = "crew_work_answer";

/// [`host`] whose member is paused, so no round changes the card of a job.
fn host_at_rest(name: &str) -> Host {
    let host = host(name);
    let mut member = host.crew.state().member(name).cloned().unwrap();
    member.paused = true;
    host.crew.upsert_member(member, None).unwrap();
    host
}

/// The member `name` offers a job in `turn` of its own chat, which began after
/// everything that was pressed before.
fn offer(name: &str, turn: &str) -> Value {
    let rooms = crate::crew::rooms::installed().unwrap();
    let by = TurnBy::Person { words: None };
    let mut told = told(&format!("{name}-chat"), turn, by);
    told.began_at = crate::web::store::unix_ms() + 1;
    json!(rooms.tell_work(told).unwrap().work.card())
}

fn press(work: &Value, answer: &str) -> Value {
    json!({ "workId": work["id"], "rev": work["rev"], "answer": answer })
}

/// The code of a refusal and the job it shows.
async fn refused(env: &HandlerEnv, command: &str, payload: Value) -> (String, Value) {
    let reply = send_request(env, ANSWER, Some(command), payload).await;
    let error = reply.err.expect("a refusal");
    (error.code, error.details.unwrap()["work"].clone())
}

#[tokio::test]
async fn of_two_presses_one_starts_it_and_the_same_one_again_starts_nothing() {
    let host = host_at_rest("rm-press");
    let env = &host.env;
    let offered = offer("rm-press", "answer");
    let go = press(&offered, "go_on");
    let started = ok(env, ANSWER, Some("go-1"), go.clone()).await;
    assert_eq!(started["work"]["state"], "working");
    assert_eq!(started["work"]["answers"], json!(["stop"]));

    let changed = "CREW_WORK_CHANGED".to_string();
    let now = (changed.clone(), started["work"].clone());
    assert_eq!(refused(env, "go-2", go.clone()).await, now);

    // The answer was lost on the way, and then the host was started again.
    assert_eq!(ok(env, ANSWER, Some("go-1"), go.clone()).await, started);
    let later = without_ledger(env);
    assert_eq!(ok(&later, ANSWER, Some("go-1"), go.clone()).await, started);

    // A stop counts on an older card too, and twice is once.
    let stop = press(&offered, "stop");
    let stopped = ok(env, ANSWER, Some("stop-1"), stop.clone()).await;
    assert_eq!(stopped["work"]["why"], "stopped");
    assert_eq!(ok(env, ANSWER, Some("stop-2"), stop).await, stopped);
    let late = refused(&without_ledger(env), "go-1", go).await;
    assert_eq!(late, (changed, stopped["work"].clone()));

    // Another device lets it go on. The first stop comes again and is not for
    // that.
    let more = press(&stopped["work"], "go_on");
    let more = ok(env, ANSWER, Some("go-3"), more).await;
    let stop = press(&offered, "stop");
    let again = ok(&without_ledger(env), ANSWER, Some("stop-1"), stop.clone()).await;
    assert_eq!(again, more);
    let stopped = ok(env, ANSWER, Some("stop-3"), stop).await;
    assert_eq!(stopped["work"]["why"], "stopped");
}

#[tokio::test]
async fn a_chat_goes_on_with_one_job_and_a_wrong_press_does_nothing() {
    let host = host_at_rest("rm-one");
    let env = &host.env;
    let first = offer("rm-one", "answer");
    let no = ok(env, ANSWER, Some("no-1"), press(&first, "no")).await;
    let first = &no["work"];
    assert_eq!(
        (&first["state"], &first["why"]),
        (&json!("ended"), &json!("declined"))
    );
    let mut go = press(&offer("rm-one", "later"), "go_on");
    go["rounds"] = json!(7);
    let seven = code(env, ANSWER, Some("go-1"), go.clone()).await;
    assert_eq!(seven, "VALIDATION_ERROR");
    go["rounds"] = json!(25);
    let second = ok(env, ANSWER, Some("go-2"), go).await;
    assert_eq!(second["work"]["roundsMax"], 25);

    let other = refused(env, "go-3", press(first, "go_on")).await;
    let runs = "CREW_WORK_OTHER_RUNS".to_string();
    assert_eq!(other, (runs, second["work"].clone()));
    let sing = code(env, ANSWER, Some("sing-1"), press(first, "sing")).await;
    assert_eq!(sing, "VALIDATION_ERROR");
    let gone = json!({ "workId": "gone", "rev": 1, "answer": "stop" });
    assert_eq!(code(env, ANSWER, Some("gone-1"), gone).await, "not_found");
}

#[tokio::test]
async fn a_screen_that_may_not_press_is_none_to_offer_a_job_to() {
    let host = host("rm-looks");
    let rooms = crate::crew::rooms::installed().unwrap();
    let name = "remote-read-only".to_string();
    host.env.browser_principal.set(name).unwrap();
    let watch = json!({ "watch": "crew", "scope": "works" });
    ok(&host.env, "watch", None, watch).await;
    assert!(!rooms.store().were_works_shown().unwrap());
}

#[tokio::test]
async fn a_watching_screen_gets_every_card_and_the_host_knows_that_there_is_one() {
    let mut host = host("rm-cards");
    let member = MemberId::parse("rm-cards").unwrap();
    let is_told = || role_envelope(&member, "Be kind.", None).contains("call crew_until_done");
    let first = offer("rm-cards", "answer");
    assert!(!is_told());
    let watch = json!({ "watch": "crew", "scope": "works" });
    ok(&host.env, "watch", None, watch).await;
    assert!(is_told(), "a button can be pressed now");
    let mut next = || match host.out.try_recv() {
        Ok(Outbound::Watch(frame)) => serde_json::to_value(frame).unwrap(),
        other => panic!("no frame: {:?}", other.is_ok()),
    };
    assert_eq!(next()["state"], json!({ "works": [first] }));

    let second = offer("rm-cards", "later");
    let delta = next()["delta"].clone();
    assert_eq!(delta["removed"], json!([]));
    let cards = delta["works"].as_array().unwrap();
    assert_eq!(cards.len(), 2);
    assert_eq!(cards[0]["why"], "replaced");
    assert_eq!(cards[0]["answers"], json!(["go_on"]), "nobody pressed");
    assert_eq!(cards[1], second);
}
