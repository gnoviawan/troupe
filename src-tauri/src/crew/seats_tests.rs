#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Whose chat a chat is, at every moment of its life, and what follows from
//! that for its turns and its permission requests.

use serde_json::json;

use super::*;
use crate::crew::place::PlaceChat;
use crate::crew::store::FILE_NAME;
use crate::crew::turns::{EndedChat, NotAdmitted};
use crate::crew::{test_member, CrewGroup, RetainedChat};
use crate::web::prompt_turn::TurnOrigin;

const SHOP: &str = "shop-team";

fn id(raw: &str) -> MemberId {
    MemberId::parse(raw).unwrap()
}

fn shop() -> Place {
    Place::Group { id: SHOP.into() }
}

fn save_shop(store: &CrewStore, members: &[&str], approvals: SubagentApprovals) {
    let group = json!({ "id": SHOP, "name": "Shop team", "members": members });
    let mut group: CrewGroup = serde_json::from_value(group).unwrap();
    group.approvals = approvals;
    store.upsert_group(group).unwrap();
}

/// Raka on "Just do it", with its own chat and one for the shop team, which
/// asks.
fn raka(dir: &tempfile::TempDir) -> (CrewStore, u64) {
    let store = CrewStore::open(dir.path());
    let mut raka = test_member("raka");
    raka.name = "Raka".into();
    raka.approvals = SubagentApprovals::AllowAll;
    let view = store.upsert_member(raka, None).unwrap();
    let hire = view.state.member("raka").unwrap().created_at;
    store
        .set_member_chat(&id("raka"), hire, Some("own"))
        .unwrap();
    save_shop(&store, &["raka"], SubagentApprovals::Ask);
    store.chat_in_group("raka", SHOP, "for-shop");
    (store, hire)
}

fn admits(store: &CrewStore, chat: &str) -> [Result<bool, NotAdmitted>; 2] {
    [TurnOrigin::User, TurnOrigin::Host].map(|origin| {
        let turn = store.admit_turn_at(chat, origin, 1);
        turn.map(|admitted| admitted.is_some())
    })
}

fn ended() -> [Result<bool, NotAdmitted>; 2] {
    let refused = NotAdmitted::Ended(EndedChat {
        member: "raka".into(),
    });
    [Err(refused.clone()), Err(refused)]
}

/// Whose policy decides about a request of the chat, and whether it asks
/// whatever that policy says.
fn policy(store: &CrewStore, chat: &str) -> (Option<String>, bool) {
    let chats = [chat.to_string()];
    let member = store.member_for_chats(&chats).map(|id| id.to_string());
    let asks = store.member_left(&chats) || store.asks_for_its_place(chat);
    (member, asks)
}

#[test]
fn an_ended_chat_takes_no_turn_and_a_let_go_members_own_chat_is_a_quick_chat() {
    let dir = tempfile::tempdir().unwrap();
    let (store, _) = raka(&dir);
    let has_role = [Ok(true), Ok(true)];
    assert_eq!(admits(&store, "own"), has_role);
    assert_eq!(admits(&store, "for-shop"), has_role);

    save_shop(&store, &[], SubagentApprovals::Ask);
    assert_eq!(admits(&store, "for-shop"), ended(), "raka left the group");
    save_shop(&store, &["raka"], SubagentApprovals::Ask);
    assert_eq!(admits(&store, "for-shop"), has_role);
    store.delete_group(SHOP).unwrap();
    assert_eq!(admits(&store, "for-shop"), ended(), "the group is gone");
    assert_eq!(admits(&store, "own"), has_role);
    store.let_go("raka").unwrap();
    assert_eq!(admits(&store, "for-shop"), ended());
    assert_eq!(admits(&store, "own"), [Ok(false), Ok(false)]);
}

#[test]
fn a_person_reads_plain_words_when_they_write_in_an_ended_chat() {
    let dir = tempfile::tempdir().unwrap();
    let (store, _) = raka(&dir);
    save_shop(&store, &[], SubagentApprovals::Ask);
    let refused = store.admit_turn_at("for-shop", TurnOrigin::User, 1);
    let Err(NotAdmitted::Ended(ended)) = refused else {
        panic!("the chat takes a turn");
    };
    let words = "This chat is over and can only be read. Nothing was sent.";
    assert_eq!(ended.to_string(), words);
}

/// The agent of the chat may still work at each of these moments.
#[test]
fn a_chat_that_can_still_act_asks_whatever_happens_to_its_member_and_group() {
    let dir = tempfile::tempdir().unwrap();
    let (store, _) = raka(&dir);
    let of_raka = || Some("raka".to_string());
    assert_eq!(policy(&store, "own"), (of_raka(), false));
    assert_eq!(policy(&store, "for-shop"), (of_raka(), true));
    save_shop(&store, &["raka"], SubagentApprovals::AllowAll);
    assert_eq!(policy(&store, "for-shop"), (of_raka(), false));

    save_shop(&store, &[], SubagentApprovals::Ask);
    assert_eq!(policy(&store, "for-shop"), (of_raka(), true), "left");
    save_shop(&store, &["raka"], SubagentApprovals::AllowAll);
    store.delete_group(SHOP).unwrap();
    assert_eq!(policy(&store, "for-shop"), (of_raka(), true), "deleted");
    // Another group has the id meanwhile, and lets its members act.
    save_shop(&store, &["raka"], SubagentApprovals::AllowAll);
    assert_eq!(policy(&store, "for-shop"), (of_raka(), true), "made again");
    store.let_go("raka").unwrap();
    for chat in ["own", "for-shop"] {
        assert_eq!(policy(&store, chat), (None, true), "{chat}");
        assert_eq!(store.member_of_chat(chat), Some(id("raka")));
    }
    assert_eq!(policy(&store, "a stranger's"), (None, false));
}

#[test]
fn a_chat_is_known_from_when_it_is_opened_until_the_record_has_it() {
    let dir = tempfile::tempdir().unwrap();
    let (store, hire) = raka(&dir);
    assert_eq!(policy(&store, "new"), (None, false));
    let seat = store.seat_opening("new", &id("raka"), hire, &shop());
    // Any other change of the crew stores the record meanwhile.
    store.upsert_member(test_member("ben"), None).unwrap();
    assert_eq!(policy(&store, "new"), (Some("raka".into()), true));
    assert_eq!(store.place_of("new"), Some(shop()));
    store.delete_group(SHOP).unwrap();
    assert_eq!(policy(&store, "new"), (Some("raka".into()), true));
    save_shop(&store, &["raka"], SubagentApprovals::AllowAll);
    store.chat_in_group("raka", SHOP, "new");
    drop(seat);
    assert_eq!(policy(&store, "new"), (Some("raka".into()), false));

    let refused = store.seat_opening("refused", &id("raka"), hire, &shop());
    drop(refused);
    assert_eq!(store.member_of_chat("refused"), None);
}

/// Nobody reads along in either, so each asks before the host knows what for.
#[test]
fn a_chat_for_teammates_or_for_ideas_is_strict_from_when_it_is_opened() {
    let dir = tempfile::tempdir().unwrap();
    let (store, hire) = raka(&dir);
    let strict = |chat: &str| {
        let asks = store.asks_for_its_place(chat);
        (
            asks,
            store.is_for_own_ideas(chat),
            store.asks_without_a_turn(chat),
        )
    };
    for (place, wanted) in [
        (Place::Teammates, (false, false, true)),
        (Place::Initiative, (true, true, false)),
    ] {
        let seat = store.seat_opening("new", &id("raka"), hire, &place);
        assert_eq!(strict("new"), wanted, "{place:?}");
        drop(seat);
    }
    assert_eq!(strict("own"), (false, false, false));
    store.chat_in_place("raka", &Place::Teammates, "for-others");
    store.chat_in_place("raka", &Place::Initiative, "for-ideas");
    for _ in ["on the crew", "let go"] {
        assert_eq!(strict("for-others"), (false, false, true));
        assert_eq!(strict("for-ideas"), (true, true, false));
        let _ = store.let_go("raka");
    }
}

/// A host from before the rule let an id be hired again while the chat of its
/// earlier hire stayed.
#[test]
fn a_new_hire_of_an_id_has_no_say_over_the_chats_of_the_one_before() {
    let dir = tempfile::tempdir().unwrap();
    let (store, hire) = raka(&dir);
    let mut state = store.state();
    state.retained_chats.push(RetainedChat {
        chat_id: "own-of-the-first".into(),
        member_id: "raka".into(),
        ..RetainedChat::default()
    });
    state.place_chats.push(PlaceChat {
        chat_id: "shop-of-the-first".into(),
        member_id: "raka".into(),
        hire: hire - 1,
        place: Place::Initiative,
        opened_at: 1,
        ended_at: None,
        gone: false,
        new_topic: false,
    });
    std::fs::write(
        dir.path().join(FILE_NAME),
        serde_json::to_vec(&state).unwrap(),
    )
    .unwrap();
    let store = CrewStore::open(dir.path());
    for chat in ["own-of-the-first", "shop-of-the-first"] {
        assert_eq!(store.member_of_chat(chat), Some(id("raka")), "{chat}");
        assert_eq!(store.member_working_in(chat), None, "{chat}");
        assert_eq!(policy(&store, chat), (None, true), "{chat}");
        assert!(!store.takes_turns_of(chat, &id("raka")), "{chat}");
    }
    assert_eq!(admits(&store, "shop-of-the-first"), ended());
    assert!(store.takes_turns_of("own", &id("raka")));
}

#[test]
fn a_notice_says_who_works_where() {
    let dir = tempfile::tempdir().unwrap();
    let (store, _) = raka(&dir);
    let title = |chat: &str| store.place_title(chat);
    assert_eq!(title("own"), None);
    assert_eq!(title("a stranger's"), None);
    assert_eq!(title("for-shop").as_deref(), Some("Raka in Shop team"));
    store.chat_in_place("raka", &Place::Teammates, "for-others");
    store.chat_in_place("raka", &Place::Initiative, "for-ideas");
    let apart = ["for-others", "for-ideas"];
    let titles = ["Raka for teammates", "Raka on ideas"].map(|title| Some(title.to_string()));
    assert_eq!(apart.map(title), titles);
    store.let_go("raka").unwrap();
    assert_eq!(apart.map(title), titles);
    assert_eq!(title("for-shop").as_deref(), Some("Raka in Shop team"));
    store.delete_group(SHOP).unwrap();
    assert_eq!(title("for-shop").as_deref(), Some("Raka"));
}

#[test]
fn a_member_reads_no_other_chat_of_the_crew() {
    let dir = tempfile::tempdir().unwrap();
    let (store, _) = raka(&dir);
    store.upsert_member(test_member("bima"), None).unwrap();
    let hire = store.state().member("bima").unwrap().created_at;
    store
        .set_member_chat(&id("bima"), hire, Some("bima-chat"))
        .unwrap();
    let chats: Vec<String> = {
        let state = store.state();
        let raka = state.member("raka").unwrap();
        let chats = state.chats_of(raka).into_iter();
        chats.map(|chat| chat.chat_id).collect()
    };
    assert_eq!(chats.len(), 2);
    for own in &chats {
        assert!(store.may_read(own, own));
        assert!(store.may_read(own, "a-chat-of-the-user"));
        assert!(!store.may_read(own, "bima-chat"));
        assert!(!store.may_read("bima-chat", own));
        assert!(store.may_read("a-chat-of-the-user", own));
    }
    // Its other places have rules of their own, which `crew_look_back` knows.
    assert!(!store.may_read(&chats[0], &chats[1]));
    store.let_go("bima").unwrap();
    assert!(!store.may_read(&chats[0], "bima-chat"));
}
