use serde_json::json;

use super::*;

/// A hand-off of Nina's to `who`, asked in her turn `from`. `at` is its order too.
fn hand_off(id: &str, who: &str, from: &str, at: i64) -> Turn {
    serde_json::from_value(json!({
        "kind": "turn", "id": id, "seq": at, "rev": at, "groupId": "shop", "requestId": "r1",
        "memberId": who.to_lowercase(), "memberName": who, "fromTurnId": from, "fromMemberId": "nina",
        "fromMemberName": "Nina", "fromChatTurnId": format!("crew-{from}"), "cause": "handoff", "hop": 1, "hopCap": 3,
        "title": format!("Job {id}"), "state": "done", "chatTurnId": format!("crew-{id}"), "createdAt": at,
        "startedAt": at, "finishedAt": at + 10,
    }))
    .expect("a turn")
}

fn cap(id: &str, request: &str, at: i64) -> Turn {
    let nothing = |turn: Turn| Turn { from_turn_id: None, from_member_id: None, from_member_name: None, ..turn };
    Turn { cause: Cause::Cap, request_id: request.into(), ..nothing(hand_off(id, "Nina", "", at)) }
}

fn shop<'a>(id: &str) -> Option<&'a str> {
    (id == "shop").then_some("Shop team")
}

#[test]
fn the_hand_offs_of_one_turn_are_one_row() {
    // As the host lists them: newest first.
    let turns = [hand_off("d", "Leo", "t2", 40), hand_off("c", "Mia", "t1", 3), hand_off("b", "Raka", "t1", 2), hand_off("a", "Bima", "t1", 1)];
    let rows = HandOffs::of(&turns, shop);
    let words: Vec<_> = rows.handed.iter().map(|row| (row.title(), row.about())).collect();
    assert_eq!(words, [
        ("Nina handed 3 jobs to Bima, Raka and Mia".to_owned(), "Shop team · Job a".to_owned()),
        ("Nina handed 1 job to Leo".to_owned(), "Shop team · Job d".to_owned()),
    ]);
    assert!(rows.capped.is_empty() && rows.failed.is_empty());
    let twice = [hand_off("b", "Bima", "t1", 2), hand_off("a", "Bima", "t1", 1)];
    assert_eq!(HandOffs::of(&twice, |_| None).handed[0].title(), "Nina handed 2 jobs to Bima");
    assert_eq!(HandOffs::of(&twice, |_| None).handed[0].about(), "Job a", "the group is gone");
}

#[test]
fn what_never_went_out_and_what_was_tried_again_are_not_counted() {
    let refused = Turn { state: TurnState::Refused, ..hand_off("no", "Mia", "t1", 3) };
    let failed = Turn { state: TurnState::Failed, ..hand_off("a", "Bima", "t1", 1) };
    let again = Turn { retry_of: Some("a".into()), ..hand_off("a2", "Bima", "t1", 4) };
    let turns = [again, refused, failed];
    let rows = HandOffs::of(&turns, shop);
    assert_eq!(rows.handed[0].title(), "Nina handed 1 job to Bima");
    assert!(rows.failed.is_empty(), "the newer one speaks for it");
    let alone = HandOffs::of(&turns[1..], shop);
    assert_eq!(alone.failed.iter().map(|turn| failed_words(turn)).collect::<Vec<_>>(), ["“Job a” didn't finish"]);
    let never = Turn { started_at: None, ..turns[2].clone() };
    assert_eq!(failed_words(&never), "“Job a” didn't start");
    assert!(HandOffs::of(&turns[1..2], shop).handed.is_empty(), "a hand-off the host turned down is no job");
}

#[test]
fn a_limit_says_after_how_many() {
    let other = Turn { request_id: "r2".into(), ..hand_off("x", "Leo", "t9", 3) };
    let turns = [cap("cap", "r1", 9), other, hand_off("b", "Raka", "a", 2), hand_off("a", "Bima", "t1", 1)];
    assert_eq!(HandOffs::of(&turns, shop).capped[0].title(), "Nina stopped the back and forth in Shop team after 2 jobs");
    assert_eq!(HandOffs::of(&turns, |_| None).capped[0].title(), "Nina stopped the back and forth after 2 jobs");
    assert_eq!(HandOffs::of(&turns[..1], shop).capped[0].title(), "Nina stopped the back and forth in Shop team");
}

#[test]
fn a_full_list_does_not_say_a_number_it_cannot_know() {
    let mut turns = vec![cap("cap", "r1", 900)];
    let later = |n: i64| Turn { hop: 2, ..hand_off(&format!("h{n}"), "Raka", "a", 500 - n) };
    turns.extend((0..99).map(later));
    assert_eq!(HandOffs::of(&turns, shop).capped[0].title(), "Nina stopped the back and forth in Shop team", "the first ones may be missing");
    turns.pop();
    assert_eq!(HandOffs::of(&turns, shop).capped[0].title(), "Nina stopped the back and forth in Shop team after 98 jobs");
}

#[test]
fn a_full_list_is_cut_unless_it_reaches_further_back() {
    let mut turns: Vec<Turn> = (0..100).map(|n| hand_off("a", "Bima", "t1", 1_000 + n)).collect();
    assert!(cut(&turns, 1_000));
    assert!(!cut(&turns, 1_001), "the oldest one is from before");
    turns.pop();
    assert!(!cut(&turns, 1_000));
}

#[test]
fn a_whole_request_is_done_once() {
    let own = |id: &str, turn: Turn| Turn { request_id: id.into(), ..turn };
    let turns = [
        own("r3", hand_off("e", "Leo", "t5", 60)),
        own("r3", Turn { state: TurnState::Running, finished_at: None, ..hand_off("d", "Mia", "t5", 50) }),
        own("r2", hand_off("c", "Raka", "t4", 40)),
        // Bima handed on what Nina gave him, in the same request.
        Turn { from_member_id: Some("bima".into()), from_member_name: Some("Bima".into()), ..hand_off("b2", "Leo", "a", 30) },
        hand_off("b", "Raka", "t1", 2),
        hand_off("a", "Bima", "t1", 1),
    ];
    let done = finished(&turns, 0, |_| false);
    let rows: Vec<_> = done.iter().map(|row| (row.title(), row.member(), row.at)).collect();
    assert_eq!(rows, [
        ("Job c".to_owned(), "raka", 50),
        ("Nina handed 2 jobs to Bima and Raka".to_owned(), "nina", 40),
    ]);
    assert_eq!(done[1].group_id(), Some("shop"));
    assert_eq!(finished(&turns, 41, |_| false).len(), 1, "the other ended before");
    assert_eq!(finished(&turns, 0, |turn| turn == "crew-t4").len(), 1, "its turn has a row of its own");
}

#[test]
fn one_that_failed_is_not_done() {
    let turns = [Turn { state: TurnState::Failed, ..hand_off("b", "Raka", "t1", 2) }, hand_off("a", "Bima", "t1", 1)];
    assert!(finished(&turns, 0, |_| false).is_empty());
}

#[test]
fn a_members_chat_knows_what_its_turns_handed_off() {
    let other = Turn { from_member_id: Some("bima".into()), ..hand_off("z", "Leo", "t1", 5) };
    let refused = Turn { state: TurnState::Refused, ..hand_off("c", "Mia", "t1", 3) };
    let turns = [other, refused, cap("cap", "r1", 4), hand_off("b", "Raka", "t2", 2), hand_off("a", "Bima", "t1", 1)];
    let by = by_chat_turn(turns.iter(), "nina");
    let ids = |turn: &str| by.get(turn).map(|turns| turns.iter().map(|t| t.id.as_str()).collect::<Vec<_>>());
    assert_eq!(ids("crew-t1"), Some(vec!["a", "c"]));
    assert_eq!(ids("crew-t2"), Some(vec!["b"]));
    assert_eq!(by.len(), 2);
}

#[test]
fn the_number_that_tells_of_a_change_can_be_missing() {
    assert_eq!(rev(&json!({"groups": [], "handoffsRev": 0})), Some(0));
    assert_eq!(rev(&json!({"groups": []})), None, "a host without hand-offs");
    assert!(parse(&json!({"turns": [{"kind": "turn"}, 3]})).is_empty());
}
