#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The record of the chats a member has for its groups: what is saved, what a
//! client is told, and what a change of a group or of the crew does to them.

use std::time::Duration;

use serde_json::{json, Value};

use super::*;
use crate::crew::home::LET_GO_DIR;
use crate::crew::store::FILE_NAME;
use crate::crew::{test_member, view_value, CrewGroup};

const SHOP: &str = "shop-team";

fn id(raw: &str) -> MemberId {
    MemberId::parse(raw).unwrap()
}

fn shop() -> Place {
    Place::Group { id: SHOP.into() }
}

fn hire(store: &CrewStore, member: &str) -> u64 {
    let view = store.upsert_member(test_member(member), None).unwrap();
    let hire = view.state.member(member).unwrap().created_at;
    let chat = format!("chat-{member}");
    store
        .set_member_chat(&id(member), hire, Some(&chat))
        .unwrap();
    hire
}

fn save_shop(store: &CrewStore, members: &[&str]) {
    let group = json!({ "id": SHOP, "name": "Shop team", "members": members });
    let group: CrewGroup = serde_json::from_value(group).unwrap();
    store.upsert_group(group).unwrap();
}

/// Ana, with her own chat and one for the shop team.
fn ana_in_the_shop() -> (tempfile::TempDir, CrewStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = CrewStore::open(dir.path());
    hire(&store, "ana");
    save_shop(&store, &["ana"]);
    store.chat_in_group("ana", SHOP, "chat-shop");
    (dir, store)
}

fn chat_in_shop(store: &CrewStore) -> Option<String> {
    let state = store.state();
    let ana = state.member("ana").unwrap();
    state.chat_in(ana, &shop()).map(str::to_string)
}

fn chats_on_the_wire(store: &CrewStore) -> Value {
    view_value(&store.view())["members"][0]["chats"].clone()
}

#[test]
fn a_member_has_its_personal_chat_and_one_for_its_group() {
    let (dir, store) = ana_in_the_shop();
    let both = json!([
        { "chatId": "chat-ana", "place": { "kind": "personal" }, "ended": false },
        { "chatId": "chat-shop", "place": { "kind": "group", "id": SHOP }, "ended": false },
    ]);
    for store in [&store, &CrewStore::open(dir.path())] {
        assert_eq!(chat_in_shop(store).as_deref(), Some("chat-shop"));
        let view = view_value(&store.view());
        assert_eq!(view["members"][0]["chats"], both);
        assert_eq!(view["members"][0]["chatId"], "chat-ana");
        assert_eq!(view.get("placeChats"), None);
        assert_eq!(view.get("retainedChats"), None);
    }
}

#[test]
fn leaving_the_group_ends_the_chat_and_coming_back_goes_on_in_it() {
    let (_dir, store) = ana_in_the_shop();
    save_shop(&store, &[]);
    assert_eq!(chat_in_shop(&store), None);
    let chats = chats_on_the_wire(&store);
    assert_eq!(chats[1]["chatId"], "chat-shop");
    assert_eq!(chats[1]["ended"], true);

    save_shop(&store, &["ana"]);
    assert_eq!(chat_in_shop(&store).as_deref(), Some("chat-shop"));
    assert_eq!(chats_on_the_wire(&store)[1]["ended"], false);
}

#[test]
fn a_deleted_group_leaves_nothing_for_a_later_one_with_its_id() {
    let (dir, store) = ana_in_the_shop();
    store.delete_group(SHOP).unwrap();
    assert_eq!(chats_on_the_wire(&store).as_array().map(Vec::len), Some(1));
    assert_eq!(store.gone_chats(), ["chat-shop"]);

    save_shop(&store, &["ana"]);
    assert_eq!(chat_in_shop(&store), None, "it starts with a new chat");
    // A host that stopped before it deleted the chat finds it again.
    let restarted = CrewStore::open(dir.path());
    assert_eq!(restarted.gone_chats(), ["chat-shop"]);
    assert_eq!(chat_in_shop(&restarted), None);
    restarted.forget_gone_chat("chat-shop").unwrap();
    assert!(restarted.gone_chats().is_empty());
    assert_eq!(restarted.member_of_chat("chat-shop"), None);
}

#[test]
fn only_a_chat_that_is_gone_is_forgotten() {
    let (_dir, store) = ana_in_the_shop();
    store.forget_gone_chat("chat-shop").unwrap();
    assert_eq!(chat_in_shop(&store).as_deref(), Some("chat-shop"));
}

#[test]
fn a_member_who_leaves_keeps_all_its_chats_with_its_name_and_face() {
    let (dir, store) = ana_in_the_shop();
    let mut ana = test_member("ana");
    ana.name = "Ana".into();
    ana.avatar = Some("fox".into());
    store.upsert_member(ana, None).unwrap();
    let before = now_ms();
    store.let_go("ana").unwrap();

    for store in [&store, &CrewStore::open(dir.path())] {
        let view = view_value(&store.view());
        let kept = view["retainedChats"].as_array().unwrap();
        let chats: Vec<_> = kept.iter().map(|kept| &kept["chatId"]).collect();
        assert_eq!(chats, ["chat-ana", "chat-shop"]);
        assert_eq!(kept[0]["place"], json!({ "kind": "personal" }));
        assert_eq!(kept[1]["place"], json!({ "kind": "group", "id": SHOP }));
        for kept in kept {
            assert_eq!(kept["name"], "Ana");
            assert_eq!(kept["avatar"], "fox");
            assert!(kept["leftAt"].as_u64().unwrap() >= before);
            assert_eq!(kept.get("gone"), None);
        }
    }

    // The group goes after her: so does the chat she had for it.
    store.delete_group(SHOP).unwrap();
    let view = view_value(&store.view());
    assert_eq!(view["retainedChats"].as_array().map(Vec::len), Some(1));
    assert_eq!(store.gone_chats(), ["chat-shop"]);
}

/// A row of an older host says neither the name nor the time. The parked
/// folder's name still tells when she left.
#[test]
fn a_let_go_row_of_an_older_host_says_when_from_its_folder() {
    let dir = tempfile::tempdir().unwrap();
    let row = json!({
        "memberId": "ana", "chatId": "chat-ana", "home": "ana-1766380000000"
    });
    let file = json!({ "version": 1, "retainedChats": [row] });
    std::fs::write(dir.path().join(FILE_NAME), file.to_string()).unwrap();
    let view = view_value(&CrewStore::open(dir.path()).view());
    let mut told = row;
    told["place"] = json!({ "kind": "personal" });
    told["leftAt"] = json!(1_766_380_000_000_u64);
    assert_eq!(view["retainedChats"], json!([told]));
}

#[test]
fn only_personal_chats_count_against_the_limit_of_kept_ones() {
    let row = |n: usize, place: Place| RetainedChat {
        chat_id: format!("chat-{n}"),
        member_id: "ana".into(),
        place,
        ..RetainedChat::default()
    };
    let mut kept = vec![row(0, shop()), row(1, Place::Personal)];
    kept.extend((2..MAX_RETAINED_CHATS + 2).map(|n| row(n, Place::Personal)));
    assert_eq!(cut_retained(&mut kept), 1);
    assert_eq!(kept.len(), MAX_RETAINED_CHATS + 1);
    assert_eq!(kept[0].chat_id, "chat-0");
    assert_eq!(kept[1].chat_id, "chat-2", "the oldest personal one went");
}

#[test]
fn a_new_chat_for_a_place_ends_the_one_before_or_has_it_deleted() {
    let (_dir, store) = ana_in_the_shop();
    let hire = store.state().member("ana").unwrap().created_at;
    let record = |chat: &str, replaced: Replaced| {
        store
            .record_place_chat(&id("ana"), hire, &shop(), chat, replaced)
            .unwrap();
    };
    record("chat-second", Replaced::Keep);
    assert_eq!(chat_in_shop(&store).as_deref(), Some("chat-second"));
    assert_eq!(chats_on_the_wire(&store)[1]["ended"], true);
    assert!(store.gone_chats().is_empty());

    record("chat-third", Replaced::Delete);
    assert_eq!(chat_in_shop(&store).as_deref(), Some("chat-third"));
    assert_eq!(store.gone_chats(), ["chat-second"]);
}

#[test]
fn a_chat_is_recorded_only_for_a_hire_and_a_group_that_are_there() {
    let (_dir, store) = ana_in_the_shop();
    let ana = store.state().member("ana").unwrap().created_at;
    let ben = hire(&store, "ben");
    let record = |member: &str, hire: u64, group: &str, chat: &str| {
        let place = Place::Group { id: group.into() };
        let answer = store.record_place_chat(&id(member), hire, &place, chat, Replaced::Keep);
        answer.map_err(|error| error.code()).map(|_| ())
    };
    assert_eq!(record("ana", ana - 1, SHOP, "new"), Err("not_found"));
    assert_eq!(record("ana", ana, "nowhere", "new"), Err("not_found"));
    assert_eq!(record("ben", ben, SHOP, "new"), Err("VALIDATION_ERROR"));
    for taken in ["chat-ana", "chat-ben", "chat-shop"] {
        assert_eq!(record("ana", ana, SHOP, taken), Err("VALIDATION_ERROR"));
    }
    let personal = store.set_member_chat(&id("ben"), ben, Some("chat-shop"));
    assert!(personal.is_err(), "a group's chat becomes nobody's own");
}

/// A member's parked folder is where every one of its chats reopens.
#[tokio::test]
async fn all_chats_of_a_member_reopen_in_its_folder_and_a_deleted_one_does_not() {
    let (dir, store) = ana_in_the_shop();
    let store = Arc::new(store);
    let folder = |store: &Arc<CrewStore>| {
        let store = Arc::clone(store);
        async move {
            let answer = store.reopen_home("chat-shop", "/recorded").await;
            answer.map(|reopen| reopen.unwrap().cwd)
        }
    };
    assert!(folder(&store).await.unwrap().ends_with("ana"));
    store.let_go("ana").unwrap();
    assert!(folder(&store).await.unwrap().contains(LET_GO_DIR));
    store.delete_group(SHOP).unwrap();
    assert!(folder(&store).await.is_err());
    let restarted = Arc::new(CrewStore::open(dir.path()));
    assert!(folder(&restarted).await.is_err());
}

#[tokio::test]
async fn an_open_waits_for_another_of_the_same_place_only() {
    let (_dir, store) = ana_in_the_shop();
    let moment = Duration::from_millis(50);
    let (ana, shop) = (id("ana"), shop());
    let held = store.open_alone(&ana, &shop).await;
    let same = tokio::time::timeout(moment, store.open_alone(&ana, &shop));
    assert!(same.await.is_err(), "the same place waits");
    let personal = store.open_alone(&ana, &Place::Personal);
    let of_ben = id("ben");
    let ben = store.open_alone(&of_ben, &shop);
    let others = async { tokio::join!(personal, ben) };
    let others = tokio::time::timeout(moment, others).await;
    assert!(others.is_ok(), "nobody else does");
    drop(held);
    let again = tokio::time::timeout(moment, store.open_alone(&ana, &shop)).await;
    assert!(again.is_ok());
}
