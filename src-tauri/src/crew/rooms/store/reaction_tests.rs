//! What the store keeps of an emoji on a message, and in what order turns ended.

use super::*;
use crate::crew::rooms::model::Cause;
use crate::crew::rooms::store::Late;

const MINUTE: i64 = 60_000;

fn reacts(room: &Room, turn: &Turn) -> Option<Turn> {
    room.store.reacted(&turn.id, "👍").unwrap()
}

#[test]
fn a_reaction_stays_as_it_is_on_a_quiet_turn_and_on_a_page() {
    let room = Room::new();
    let turns = room.heard("Thanks, all!", &["ana", "ben"], 1);
    assert_eq!(reacts(&room, &turns[0]), None, "it does not run yet");
    room.runs(&turns[0]);
    let before = room.store.turn(&turns[0].id).unwrap().unwrap();
    let reacted = reacts(&room, &turns[0]).unwrap();
    assert!(reacted.rev > before.rev, "clients hear of it");
    assert_eq!(room.store.reacted(&turns[0].id, "🎉").unwrap(), None);
    assert!(room.over(&turns[0], End::Passed).quiet);
    room.ends(&turns[1], End::Passed);

    let room = room.reopened();
    let page = room.store.page(GROUP, None, 10).unwrap();
    let on_page = |id: &str| {
        let entry = page.entries.iter().find(|entry| entry.id() == id).unwrap();
        serde_json::to_value(entry).unwrap()
    };
    assert_eq!(on_page(&turns[0].id)["reaction"], "👍");
    // As every turn of an older host.
    assert!(on_page(&turns[1].id).get("reaction").is_none());
}

#[test]
fn a_reaction_goes_with_a_turn_that_ended_before_a_word() {
    let room = Room::new();
    let ends = [
        (End::Passed, true),
        (End::Done(None), true),
        (says("I order them."), true),
        (End::Failed(STILL_WORKING), true),
        (End::Failed("turn_failed"), false),
        (End::InCircles(3), false),
        (End::Stopped, false),
        (End::LetGo, false),
    ];
    for (end, stays) in ends {
        for has_spoken in [false, true] {
            let turn = room.heard("Two are left", &["ana"], 1).remove(0);
            room.runs(&turn);
            reacts(&room, &turn).unwrap();
            if has_spoken {
                room.store.spoke(&turn.id).unwrap();
            }
            let over = room.over(&turn, end.clone());
            assert_eq!(over.reaction.is_some(), stays || has_spoken, "{end:?}");
        }
    }
}

/// A client without the member's chat knows only from here whether the emoji was all.
#[test]
fn a_turn_that_did_more_than_react_says_so_also_after_a_restart() {
    let room = Room::new();
    let did: [fn(&Room, &str); 3] = [
        |_, _| {},
        |room, id| room.store.used_a_tool(id).unwrap(),
        |room, id| room.store.did_more(id).unwrap(),
    ];
    let turns = did.map(|does| {
        let turn = room.heard("Two are left", &["ana"], 1).remove(0);
        room.runs(&turn);
        reacts(&room, &turn).unwrap();
        does(&room, &turn.id);
        room.over(&turn, End::Done(None)).id
    });
    let room = room.reopened();
    let page = room.store.page(GROUP, None, 10).unwrap();
    let worked = turns.map(|id| {
        let entry = page.entries.iter().find(|entry| entry.id() == id).unwrap();
        let sent = serde_json::to_value(entry).unwrap();
        sent.get("worked").and_then(serde_json::Value::as_bool)
    });
    assert_eq!(worked, [None, Some(true), Some(true)]);
}

#[test]
fn only_a_persons_message_gets_a_reaction() {
    let room = Room::new();
    let handed = NewTurn {
        cause: Cause::Handoff,
        ask: Some("Check it".to_string()),
        ..NewTurn::on_message(GROUP, "a-request", target("ana"))
    };
    let handed = room.store.queue(&handed, 1).unwrap();
    room.runs(&handed);
    assert_eq!(reacts(&room, &handed), None);
    let late = Late {
        group: GROUP,
        member: target("ben"),
        follows: Some(&handed),
        chat: "ben-chat",
        chat_turn: "wake-1",
    };
    let late = room.store.open_late(late, 1).unwrap();
    assert_eq!(reacts(&room, &late), None);
}

/// Clients put the answers in this order.
#[test]
fn what_ends_later_has_a_later_time_also_within_one_millisecond() {
    let room = Room::new();
    let turns = room.heard("Go", &["ana", "ben", "cleo", "dan"], 1);
    for turn in &turns {
        room.runs(turn);
    }
    let ends = |turn: &Turn, now: i64| {
        let over = room
            .store
            .finish(&turn.id, TurnState::Running, says("Yes."), now);
        over.unwrap().unwrap().finished_at.unwrap()
    };
    assert_eq!(ends(&turns[2], 10 * MINUTE), 10 * MINUTE);
    assert_eq!(ends(&turns[0], 10 * MINUTE), 10 * MINUTE + 1);
    // Its end was known before, and is saved only now.
    assert_eq!(ends(&turns[1], 10 * MINUTE - 5), 10 * MINUTE + 2);
    // Somebody set the clock back.
    assert_eq!(ends(&turns[3], MINUTE), MINUTE);
}

/// The one it was for may be who did not get to it.
#[test]
fn a_reaction_ends_it_when_all_others_ended_by_themselves() {
    for (end, ends_it) in [
        (End::Passed, true),
        (says("Yes."), true),
        (End::Failed("turn_failed"), false),
        (End::InCircles(3), false),
        (End::LetGo, false),
    ] {
        for was_told in [true, false] {
            let room = Room::new();
            let turns = room.heard("Thanks, all!", &["ana", "ben"], 1);
            let ended = || {
                let text = room.store.ended_by_reaction(&turns[0].request_id);
                text.unwrap()
            };
            room.runs(&turns[0]);
            room.store.set_ends_it(&turns[0].id, was_told).unwrap();
            reacts(&room, &turns[0]).unwrap();
            room.over(&turns[0], End::Passed);
            assert_eq!(ended(), None, "one still reads it");
            room.ends(&turns[1], end.clone());
            let ends_it = (ends_it && was_told).then(|| "Thanks, all!".to_string());
            assert_eq!(ended(), ends_it, "{end:?}, told: {was_told}");
        }
    }
}
