//! Where the card of somebody who asks the person stands, when they ask more than once.

use serde_json::{Value, json};

use crate::State;
use crate::crew::deciding_scenes::order;
use crate::crew::room_scenes::turn;
use crate::crew_approvals_tests::ledger;
use crate::crew_rooms_tests::scene;

const GROUP: &str = "shop-team";
/// When the message of [`order::asks`] was written. Raka asks a minute after it, and Bima is done one
/// more minute later.
const START: i64 = 1_797_674_520_000;

fn at(minutes: i64) -> i64 {
    START + minutes * 60_000
}

/// The rows of the talk, without what all their keys begin with.
fn rows(s: &State) -> Vec<String> {
    let room = s.crew_ui.rooms.group(GROUP).expect("the group");
    let reading = super::reading(s, room);
    reading.items.iter().map(|item| super::super::key(item).replace("crew-group-", "")).collect()
}

/// A request of Raka's turn, made `minute` minutes after the message.
fn request(s: &State, id: &str, minute: i64) -> Value {
    let mut request = ledger(s)[0].clone();
    (request["requestId"], request["turnId"], request["createdAt"]) = (json!(id), json!("crew-t-raka"), json!(at(minute)));
    request
}

fn yes(request: &Value) -> Value {
    let mut request = request.clone();
    request["state"] = json!("answered");
    request["answer"] = json!({"optionId": "allow", "at": 1, "edited": false});
    request
}

/// The host's list of requests, and the frame after it.
fn hears_requests(s: &mut State, list: &[Value]) {
    s.crew_requests_watched(&json!({"requests": list}));
    s.note_asks(GROUP);
}

fn hears_turn(s: &mut State, turn: &Value) {
    s.crew_room_watched("group:shop-team", &json!({"groupId": GROUP, "entries": [turn]}), true);
    s.note_asks(GROUP);
}

const ABOVE_BIMA: [&str; 4] = ["message-m1", "turn-t-raka", "turn-t-bima", "at-work"];
const UNDER_BIMA: [&str; 4] = ["message-m1", "turn-t-bima", "turn-t-raka", "at-work"];

#[test]
fn what_somebody_asks_after_their_first_answer_stands_under_what_was_sent_meanwhile() {
    let mut s = scene(order::asks);
    let first = request(&s, "perm-raka", 1);
    hears_requests(&mut s, std::slice::from_ref(&first));
    assert_eq!(rows(&s), ABOVE_BIMA);
    hears_requests(&mut s, &[yes(&first)]);
    assert_eq!(rows(&s), ABOVE_BIMA, "the card stays with the answer in it");

    let question = json!({
        "questionId": "q1", "agentId": "assistant", "text": "Which photo?", "multiSelect": false, "allowFreeText": true, "options": [],
    });
    let asks = turn(2, "t-raka", "Raka", &json!({"rev": 20, "state": "running", "startedAt": at(0), "finishedAt": null, "question": question}));
    hears_turn(&mut s, &asks);
    assert_eq!(rows(&s), UNDER_BIMA);
}

/// Two were asked at once and show one after the other. The second takes the place of the first, under
/// the hand of who says yes, and what is asked after both is new.
#[test]
fn a_request_that_waited_behind_another_takes_its_place() {
    let mut s = scene(order::asks);
    let (first, second) = (request(&s, "perm-raka", 1), request(&s, "perm-second", 3));
    hears_requests(&mut s, &[first.clone(), second.clone()]);
    assert_eq!(rows(&s), ABOVE_BIMA);
    hears_requests(&mut s, &[yes(&first), second.clone()]);
    assert_eq!(rows(&s), ABOVE_BIMA, "the next card does not jump away");
    hears_requests(&mut s, &[yes(&first), yes(&second)]);
    assert_eq!(rows(&s), ABOVE_BIMA);
    let third = request(&s, "perm-third", 4);
    hears_requests(&mut s, &[yes(&first), yes(&second), third]);
    assert_eq!(rows(&s), UNDER_BIMA);
}

/// What only the chat of a teammate can show has no name and no time.
#[test]
fn a_chat_that_waits_a_second_time_asks_anew() {
    let waits = |s: &mut State, waits: bool| {
        let sessions = json!({"sessions": {"crew-raka": {"busy": true, "needsYou": waits}}});
        s.rail.live.activity.replace(sessions).expect("the chats");
        s.note_asks(GROUP);
    };
    let mut s = scene(order::asks);
    s.crew_ui.approvals.requests.clear();
    s.note_asks(GROUP);
    waits(&mut s, true);
    assert_eq!(rows(&s), UNDER_BIMA);
    waits(&mut s, false);
    assert_eq!(rows(&s), ["message-m1", "turn-t-bima", "at-work"]);
    hears_turn(&mut s, &turn(4, "t-mia", "Mia", &json!({"rev": 21, "text": "Sent.", "finishedAt": at(3)})));
    waits(&mut s, true);
    assert_eq!(rows(&s), ["message-m1", "turn-t-bima", "turn-t-mia", "turn-t-raka"]);
}
