#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What of the transcripts a member finds, and where a turn says it looked.

use super::*;
use crate::crew::rooms::model::{Cause, End, NewTurn, Target, Waiting};
use crate::crew::rooms::store::{TakeBack, DB_FILE_NAME};

#[path = "of_ai_tests.rs"]
mod of_ai_tests;

const GROUP: &str = "launch";

fn store() -> (RoomStore, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let store = RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap();
    (store, dir)
}

fn target(member: &str) -> Target {
    Target {
        member_id: member.to_string(),
        name: member.to_uppercase(),
        hire: 1,
    }
}

/// The user asks `member` for `text` at `at`, and it works on that in `chat`.
fn runs(store: &RoomStore, text: &str, member: &str, chat: &str, at: i64) -> Turn {
    let entries = store.post(GROUP, text, &[], vec![target(member)], None, at);
    let id = entries.unwrap()[1].id().to_string();
    store.claim(&id, at).unwrap().unwrap();
    store.accepted(&id, chat).unwrap().unwrap()
}

/// The same with an answer at `at`, which comes after the message.
fn answered(store: &RoomStore, text: &str, member: &str, at: i64) -> Turn {
    let turn = runs(store, text, member, "a-chat", at - 1);
    let end = End::Done(Some(format!("{text} Yes.")));
    let done = store.finish(&turn.id, TurnState::Running, end, at);
    done.unwrap().unwrap()
}

/// Ana, from `chat`, which is for `group`.
fn ana<'a>(chat: &'a str, group: Option<&'a str>) -> Look<'a> {
    Look {
        member: "ana",
        hire: 1,
        chat,
        group,
    }
}

fn found(store: &RoomStore, look: Look<'_>) -> Vec<Piece> {
    let mut found = Vec::new();
    let reached = store.look_back(
        look,
        i64::MAX,
        |_| true,
        |piece| {
            found.push(piece);
            ControlFlow::Continue(())
        },
    );
    assert_eq!(reached.unwrap(), None);
    found
}

#[test]
fn a_member_finds_its_own_turns_and_in_a_group_what_was_posted() {
    let (store, _dir) = store();
    answered(&store, "One?", "ana", 10);
    answered(&store, "Two?", "ben", 20);
    let now = runs(&store, "Three?", "ana", "ana-launch", 30);

    let own = found(&store, ana("ana-home", None));
    let texts: Vec<_> = own.iter().map(|piece| piece.text.as_deref()).collect();
    assert_eq!(texts, [None, Some("One? Yes.")]);
    assert_eq!(own[0].state, TurnState::Running);
    assert_eq!(own[1].asked, AskedBy::User("One?".to_string()));
    assert_eq!(own[1].at, 10);
    assert!(own.iter().all(|piece| piece.by == By::Itself));

    // The turn that looks is not what it looks for.
    let here = found(&store, ana("ana-launch", Some(GROUP)));
    assert!(here.iter().all(|piece| piece.id != PieceId::Entry(now.seq)));
    let by = |by: &By| here.iter().filter(|piece| piece.by == *by).count();
    assert_eq!(by(&By::User), 3);
    assert_eq!(by(&By::Itself), 1);
    assert_eq!(by(&By::Teammate("BEN".to_string())), 1);
}

/// Whoever finds a message has read it, so it could not be taken back unread.
#[test]
fn a_message_this_chat_was_not_told_of_is_not_found() {
    let (store, _dir) = store();
    runs(&store, "One?", "ana", "ana-launch", 10);
    let post = |text: &str, member: &str, at: i64| {
        let entries = store.post(GROUP, text, &[], vec![target(member)], None, at);
        entries.unwrap()
    };
    let to_ben = post("Ben, only you.", "ben", 20);
    let to_ana = post("Two?", "ana", 30);
    let here = ana("ana-launch", Some(GROUP));
    let messages = || {
        let mut pieces = found(&store, here);
        pieces.retain(|piece| piece.by == By::User);
        let texts = pieces.into_iter().filter_map(|piece| piece.text);
        texts.collect::<Vec<_>>()
    };
    assert_eq!(messages(), ["One?"]);
    for message in [&to_ben[0], &to_ana[0]] {
        let asked_for = store.piece(here, message.seq(), |_| true);
        assert_eq!(asked_for.unwrap(), None);
    }
    let gone = store.take_back(GROUP, to_ben[0].id(), 40).unwrap();
    assert!(matches!(gone, TakeBack::Gone(_)), "{gone:?}");

    // Her next turn is told what is new.
    let next = to_ana[1].id();
    store.claim(next, 50).unwrap().unwrap();
    store.accepted(next, "ana-launch").unwrap().unwrap();
    assert_eq!(messages(), ["Two?", "One?"]);
    let kept = store.take_back(GROUP, to_ana[0].id(), 60).unwrap();
    assert!(matches!(kept, TakeBack::Read(_)), "{kept:?}");
}

/// The chat for the group is opened, which may take a while, and then turns out
/// to be busy. A look from another chat must not have read the message out.
#[test]
fn a_turn_no_chat_has_taken_yet_is_not_found() {
    let (store, _dir) = store();
    let entries = store.post(GROUP, "Oops", &[], vec![target("ana")], None, 10);
    let entries = entries.unwrap();
    let turn = entries[1].id();
    store.claim(turn, 11).unwrap().unwrap();
    let home = ana("ana-home", None);
    assert!(found(&store, home).is_empty());
    let asked_for = store.piece(home, entries[1].seq(), |_| true);
    assert_eq!(asked_for.unwrap(), None);
    store.requeue(turn, Waiting::Busy, 12).unwrap().unwrap();
    let gone = store.take_back(GROUP, entries[0].id(), 13).unwrap();
    assert!(matches!(gone, TakeBack::Gone(_)), "{gone:?}");
}

/// Ana answers a message, and what she asked ben for it comes back meanwhile.
#[test]
fn a_message_that_was_read_is_found_while_another_turn_waits_on_it() {
    let (store, _dir) = store();
    let turn = runs(&store, "One?", "ana", "ana-launch", 10);
    let here = ana("ana-launch", Some(GROUP));
    let replies = NewTurn {
        cause: Cause::Replies,
        ..NewTurn::on_message(GROUP, &turn.request_id, target("ana"))
    };
    let again = NewTurn::again(&turn, target("ana"), None);
    for waits in [replies, again] {
        store.queue(&waits, 20).unwrap();
        let said = found(&store, here);
        assert!(said.iter().any(|piece| piece.by == By::User));
    }
}

/// The host had no place for its agent, so the member never heard of it.
#[test]
fn a_turn_that_never_began_is_not_found() {
    let (store, _dir) = store();
    let entries = store.post(GROUP, "One?", &[], vec![target("ana")], None, 10);
    let id = entries.unwrap()[1].id().to_string();
    store.take(&id, 10).unwrap().unwrap();
    let failed = End::Failed("agent_did_not_start");
    let ended = store.finish(&id, TurnState::Running, failed, 11);
    assert_eq!(ended.unwrap().unwrap().started_at, None);
    assert!(found(&store, ana("ana-home", None)).is_empty());
}

#[test]
fn a_look_can_break_off_and_go_on_from_there() {
    let (store, _dir) = store();
    for nth in 1..=5 {
        answered(&store, "Go", "ana", 2 * nth);
    }
    let look = ana("ana-home", None);
    let mut seen = Vec::new();
    let mut take_two = |before: i64| {
        let mut left = 2;
        let mut add = |piece: Piece| {
            seen.push(piece.at);
            left -= 1;
            if left == 0 {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        };
        store.look_back(look, before, |_| true, &mut add).unwrap()
    };
    assert_eq!(take_two(i64::MAX), Some(8));
    assert_eq!(take_two(8), Some(4));
    assert_eq!(take_two(4), None);
    assert_eq!(seen, [10, 8, 6, 4, 2]);
}

/// The queue and every open group wait for the store. Whoever looks reads long
/// texts for secrets meanwhile.
#[test]
fn a_look_through_many_entries_leaves_the_store_to_others_in_between() {
    let (store, _dir) = store();
    let many = i64::try_from(2 * BATCH).unwrap() + 1;
    for nth in 1..=many {
        answered(&store, "Go", "ana", 2 * nth);
    }
    let mut seen = Vec::new();
    let look = |piece: Piece| {
        assert!(!store.db.is_locked());
        // Others go on meanwhile.
        answered(&store, "New", "ana", 2 * many + 1);
        seen.push(piece.at);
        ControlFlow::Continue(())
    };
    let reached = store.look_back(ana("ana-home", None), 2 * many + 1, |_| true, look);
    assert_eq!(reached.unwrap(), None);
    let all = (1..=many).rev().map(|nth| 2 * nth);
    assert_eq!(seen, all.collect::<Vec<_>>());
}

#[test]
fn a_piece_is_asked_for_by_its_number() {
    for (text, id) in [
        ("812", PieceId::Entry(812)),
        (" [turn 812] ", PieceId::Entry(812)),
        ("c34", PieceId::Talk('c', 34)),
        ("turn t5", PieceId::Talk('t', 5)),
        ("[turn c2-34]", PieceId::Earlier(2, 34)),
    ] {
        assert_eq!(PieceId::parse(text), Some(id), "{text}");
        assert_eq!(PieceId::parse(&id.to_string()), Some(id));
    }
    for nothing in ["", "turn", "c", "x9", "é", "c-1", "c1-", "t1-2"] {
        assert_eq!(PieceId::parse(nothing), None, "{nothing}");
    }
}

#[test]
fn a_turn_keeps_each_place_it_looked_in_once() {
    let (store, dir) = store();
    let turn = runs(&store, "One?", "ana", "ana-launch", 1);
    let ads = Place::Group {
        id: "ads".to_string(),
    };
    let first = store.looked(&turn.id, std::slice::from_ref(&ads));
    let first = first.unwrap().unwrap();
    assert_eq!(first.looked_in, std::slice::from_ref(&ads));
    assert!(first.rev > turn.rev, "clients hear of it");
    let both = [ads.clone(), Place::Personal];
    let second = store.looked(&turn.id, &both).unwrap().unwrap();
    assert_eq!(second.looked_in, both);
    assert_eq!(store.looked(&turn.id, &both).unwrap(), None);
    assert!(store.looked("nobody", &both).is_err());

    // A place that only a newer host knows hides neither the turn nor the rest.
    let db = Connection::open(dir.path().join(DB_FILE_NAME)).unwrap();
    db.execute(
        "UPDATE entry SET looked_json = '[{\"kind\":\"moon\"},{\"kind\":\"personal\"}]'
         WHERE id = ?1",
        [&turn.id],
    )
    .unwrap();
    let read = store.turn(&turn.id).unwrap().unwrap();
    assert_eq!(read.looked_in, [Place::Personal]);
}
