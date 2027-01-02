use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::*;

fn message(id: &str, seq: i64) -> Value {
    json!({"kind": "message", "id": id, "seq": seq, "rev": seq, "groupId": "shop-team", "at": 1000 + seq, "text": "Hi", "mentions": []})
}

/// Something `member` said, which one has read at `said`.
fn said(id: &str, seq: i64, member: &str, said: i64) -> Value {
    json!({
        "kind": "turn", "id": id, "seq": seq, "rev": said, "saidRev": said, "groupId": "shop-team", "requestId": "m1",
        "memberId": member, "memberName": member, "cause": "message", "state": "done", "text": "Done",
        "createdAt": 1000 + seq, "startedAt": 1000 + seq, "finishedAt": 1000 + said,
    })
}

fn working(id: &str, seq: i64) -> Value {
    json!({"kind": "turn", "id": id, "seq": seq, "rev": seq, "requestId": "m1", "memberId": "nina", "state": "running", "createdAt": 1000 + seq})
}

fn room(entries: &[Value]) -> Room {
    let mut room = Room::default();
    room.newest(&json!({"entries": entries, "hasMore": false}));
    room
}

/// The id of the item the line stands above.
fn line(room: &Room, part: NewPart) -> Option<String> {
    let reading = room.read(false, &BTreeSet::new(), |_| crate::crew_rooms::Known::default());
    part.begins(&reading).map(|at| match &reading.items[at] {
        Item::Message(message) => message.id.clone(),
        Item::Turn(turn) => turn.id.clone(),
        Item::Chain { cap, .. } => format!("chain of {}", cap.id),
        Item::AtWork(_) | Item::Stopped(_) => unreachable!("nothing in it is new"),
    })
}

const fn mark(read: i64, said: i64) -> GroupRead {
    GroupRead { read, said }
}

#[test]
fn the_host_says_how_far_each_group_was_read_and_an_older_one_does_not() {
    let marks = read_marks(&json!({"groups": [
        {"groupId": "shop-team", "running": 0, "unread": true, "readRev": 3, "saidRev": 9},
        {"groupId": "suppliers", "running": 0, "unread": false, "readRev": 4, "saidRev": 0},
        {"groupId": "older", "running": 1},
    ]}));
    assert_eq!(marks["shop-team"], Some(mark(3, 9)));
    assert!(marks["shop-team"].is_some_and(GroupRead::is_unread));
    assert!(!marks["suppliers"].is_some_and(GroupRead::is_unread));
    assert_eq!(marks["older"], None);
    assert!(read_marks(&json!({})).is_empty());
}

#[test]
fn the_new_begins_at_the_first_answer_nobody_has_read() {
    let room = room(&[message("m1", 1), said("t1", 2, "nina", 4), said("t2", 3, "raka", 6), said("t3", 5, "mia", 8)]);
    let part = NewPart::of(&room, mark(4, 8)).expect("two answers are new");
    assert_eq!(line(&room, part).as_deref(), Some("t2"));
    assert_eq!(NewPart::of(&room, mark(8, 8)), None, "all of it was read");
}

#[test]
fn what_comes_later_does_not_move_the_line() {
    let mut room = room(&[message("m1", 1), said("t1", 2, "nina", 4), working("t2", 3)]);
    let part = NewPart::of(&room, mark(2, 4)).expect("an answer is new");
    room.changed(&json!({"entries": [said("t3", 5, "mia", 7), said("t2", 3, "raka", 9)]}));
    assert_eq!(line(&room, part).as_deref(), Some("t1"));
    // With only the later ones it has no place: nothing that was new then is here.
    assert_eq!(line(&self::room(&[said("t3", 5, "mia", 7)]), part), None);
}

#[test]
fn an_older_page_moves_the_line_up_to_where_the_new_begins() {
    let mut room = Room::default();
    room.newest(&json!({"entries": [said("t3", 30, "mia", 33)], "hasMore": true}));
    let part = NewPart::of(&room, mark(11, 33)).expect("new");
    assert_eq!(line(&room, part).as_deref(), Some("t3"));
    room.older(&json!({"entries": [said("t1", 10, "nina", 11), said("t2", 20, "raka", 22)], "hasMore": false}));
    assert_eq!(line(&room, part).as_deref(), Some("t2"));
}

/// The entry can come a moment before the list of groups says that the mark moved.
#[test]
fn whoever_wrote_has_read_what_was_there() {
    let mut room = room(&[said("t1", 2, "nina", 4)]);
    let part = NewPart::of(&room, mark(1, 4)).expect("new");
    assert!(part.is_unanswered(&room));
    room.changed(&json!({"entries": [message("m2", 5)]}));
    assert!(!part.is_unanswered(&room));
    assert_eq!(NewPart::of(&room, mark(1, 4)), None);
    room.changed(&json!({"entries": [said("t2", 6, "raka", 7)]}));
    let part = NewPart::of(&room, mark(1, 7)).expect("an answer to it");
    assert_eq!(line(&room, part).as_deref(), Some("t2"));
}

/// A hand-off that failed is only a row under who asked.
#[test]
fn a_row_in_a_plan_holds_the_line_when_nothing_else_is_new() {
    let mut failed = said("t2", 3, "raka", 6);
    for (key, value) in [("cause", json!("handoff")), ("state", json!("failed")), ("text", Value::Null), ("fromTurnId", json!("t1"))] {
        failed[key] = value;
    }
    let mut room = room(&[said("t1", 2, "nina", 4), message("m2", 5), failed]);
    let part = NewPart::of(&room, mark(5, 6)).expect("new");
    assert_eq!(line(&room, part).as_deref(), Some("t1"));
    room.changed(&json!({"entries": [said("t3", 7, "nina", 8)]}));
    let part = NewPart::of(&room, mark(5, 8)).expect("new");
    assert_eq!(line(&room, part).as_deref(), Some("t3"), "her answer stands by itself");
}

/// The person was away when a routine posted its sentence, so what was new before it stays new, and the
/// line stands above the routine.
#[test]
fn what_a_routine_posts_is_not_read_by_the_person() {
    let mut posted = message("m2", 6);
    posted["routine"] = json!({"id": "plan", "name": "Plan for the week", "runId": "r1"});
    let mut answered = said("t2", 7, "nina", 8);
    answered["requestId"] = json!("m2");
    let entries = [message("m1", 1), said("t1", 2, "nina", 3), posted, answered];
    let whole = room(&entries);
    assert_eq!(wrote_upto(&whole), 1);
    let new = NewPart::of(&whole, mark(3, 8)).expect("an answer nobody has read");
    assert_eq!(line(&whole, new).as_deref(), Some("m2"));
    let more = NewPart::of(&whole, mark(1, 8)).expect("two answers nobody has read");
    assert_eq!(line(&whole, more).as_deref(), Some("t1"));
}

#[test]
fn who_had_nothing_to_say_leaves_nothing_unread() {
    let mut passed = working("t2", 3);
    (passed["quiet"], passed["state"], passed["mayPass"]) = (json!(true), json!("done"), json!(true));
    let room = room(&[message("m1", 1), said("t1", 2, "nina", 4), passed, working("t3", 4)]);
    assert_eq!(said_upto(&room, mark(0, 0)), 4);
    assert_eq!(line(&room, NewPart::of(&room, mark(1, 4)).expect("new")).as_deref(), Some("t1"));
}
