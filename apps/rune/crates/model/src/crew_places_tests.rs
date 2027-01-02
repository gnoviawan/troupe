use serde_json::{json, Value};

use crate::crew::State;
use crate::crew_places::Place;

fn crew(view: Value) -> State {
    let mut crew = State::default();
    crew.apply_watch(view).expect("a crew");
    crew
}

/// Raka with a chat for every place, and Cleo, who left.
fn placed() -> State {
    crew(json!({
        "members": [
            {"id": "mia", "name": "Mia", "chatId": "mia-own"},
            {"id": "raka", "name": "Raka", "chatId": "raka-own", "chats": [
                {"chatId": "raka-own", "place": {"kind": "personal"}, "ended": false},
                {"chatId": "raka-shop", "place": {"kind": "group", "id": "shop"}, "ended": false},
                {"chatId": "raka-ads", "place": {"kind": "group", "id": "ads"}, "ended": true},
                {"chatId": "raka-helps", "place": {"kind": "teammates"}, "ended": false},
                {"chatId": "raka-looks", "place": {"kind": "initiative"}, "ended": false},
                {"chatId": "raka-moon", "place": {"kind": "moon", "phase": 3}, "ended": false},
                {"chatId": 7}
            ]}
        ],
        "retainedChats": [
            {"chatId": "cleo-own", "memberId": "cleo", "home": null, "place": {"kind": "personal"}, "name": "Cleo"},
            {"chatId": "cleo-shop", "memberId": "cleo", "home": null, "place": {"kind": "group", "id": "shop"}, "name": "Cleo",
             "avatar": "face2:1.3.0.0.4", "picture": "a1"},
            {"chatId": "dina-own", "memberId": "dina", "home": null}
        ]
    }))
}

#[test]
fn every_chat_has_its_person_and_its_place() {
    let crew = placed();
    let place = |chat: &str| crew.seat(chat).map(|seat| seat.place);
    assert_eq!(
        place("mia-own"),
        Some(Place::Personal),
        "an older host names only this one"
    );
    assert_eq!(place("raka-own"), Some(Place::Personal));
    assert_eq!(place("raka-shop"), Some(Place::Group("shop")));
    assert_eq!(place("raka-helps"), Some(Place::Teammates));
    assert_eq!(place("raka-looks"), Some(Place::Initiative));
    assert_eq!(place("a-project-chat"), None);
    let shop = crew.seat("raka-shop").expect("Raka's");
    assert_eq!(
        (shop.member.map(|m| m.id.as_str()), shop.name, shop.ended),
        (Some("raka"), Some("Raka"), false)
    );
    assert!(
        crew.seat("raka-ads").expect("Raka's").ended,
        "a chat that takes no new turn is still his"
    );
}

#[test]
fn the_chat_from_before_another_ai_is_only_to_be_read() {
    let crew = crew(json!({
        "members": [{"id": "mia", "name": "Mia", "chatId": "mia-now", "chats": [
            {"chatId": "mia-now", "place": {"kind": "personal"}, "ended": false},
            {"chatId": "mia-before", "place": {"kind": "personal"}, "ended": true}
        ]}],
        "takesAnotherAi": true
    }));
    assert!(crew.takes.another_ai && !placed().takes.another_ai);
    let place = |chat: &str| crew.seat(chat).map(|seat| (seat.place, seat.ended));
    assert_eq!(place("mia-now"), Some((Place::Personal, false)));
    assert_eq!(place("mia-before"), Some((Place::Earlier, true)));
    assert!(crew.only_to_read("mia-before") && !crew.only_to_read("mia-now"));
    assert!(crew.is_own_talk("mia-now") && !crew.is_own_talk("mia-before"));
}

#[test]
fn a_place_this_client_does_not_know_is_left_out() {
    let crew = placed();
    assert!(crew.seat("raka-moon").is_none());
    let his: Vec<&str> = crew.chats_of("raka").map(|seat| seat.chat).collect();
    assert_eq!(
        his,
        [
            "raka-own",
            "raka-shop",
            "raka-ads",
            "raka-helps",
            "raka-looks"
        ],
        "each once, his own first"
    );
}

#[test]
fn somebody_who_left_keeps_their_name_and_their_place() {
    let crew = placed();
    let shop = crew.seat("cleo-shop").expect("Cleo's");
    assert_eq!(
        (shop.member, shop.name, shop.place),
        (None, Some("Cleo"), Place::Group("shop"))
    );
    assert!(shop.on_crew());
    let own = crew.seat("cleo-own").expect("Cleo's");
    assert!(!own.on_crew(), "their own chat is a quick chat now");
    let old = crew.seat("dina-own").expect("Dina's");
    assert_eq!(
        (old.name, old.place),
        (None, Place::Personal),
        "an older host says neither"
    );
    let shop: Vec<&str> = crew.chats_in("shop").map(|seat| seat.chat).collect();
    assert_eq!(shop, ["raka-shop", "cleo-shop"]);
    let name = |chat: &str| crew.past_member(chat).map(|who| who.name.as_str());
    assert_eq!(name("cleo-shop"), Some("Cleo"));
    let cleo = crew.past_member("cleo-shop").expect("Cleo");
    assert_eq!((cleo.rest["avatar"].as_str(), cleo.rest["picture"].as_str()), (Some("face2:1.3.0.0.4"), Some("a1")), "and the face she had");
    assert_eq!(name("cleo-own"), None, "a quick chat is nobody's work");
    assert_eq!(name("raka-shop"), None, "Raka is on the crew");
}

#[test]
fn only_a_teammates_own_chat_takes_words() {
    let crew = placed();
    for chat in [
        "raka-shop",
        "raka-ads",
        "raka-helps",
        "raka-looks",
        "cleo-shop",
    ] {
        assert!(crew.only_to_read(chat), "{chat}");
    }
    for chat in ["raka-own", "mia-own", "cleo-own", "a-project-chat"] {
        assert!(!crew.only_to_read(chat), "{chat}");
    }
}

#[test]
fn a_new_view_replaces_the_places_of_the_old_one() {
    let mut crew = placed();
    crew.apply_watch(json!({"members": [{"id": "raka", "name": "Raka", "chatId": "raka-own"}]}))
        .expect("a crew");
    assert!(crew.seat("raka-shop").is_none() && crew.seat("cleo-shop").is_none());
    assert_eq!(crew.seats().count(), 1);
}

#[test]
fn a_chat_tells_of_a_new_topic_and_of_a_long_talk() {
    let crew = crew(json!({
        "members": [{"id": "mia", "name": "Mia", "chatId": "mia-now", "chats": [
            {"chatId": "mia-now", "place": {"kind": "personal"}, "ended": false, "isLong": true},
            {"chatId": "mia-before", "place": {"kind": "personal"}, "ended": true, "newTopic": true, "isLong": true},
            {"chatId": "mia-first", "place": {"kind": "personal"}, "ended": true}
        ]}],
        "takesNewTopic": true
    }));
    assert!(crew.takes.new_topic && !placed().takes.new_topic, "an older host offers no new topic");
    let begins = |chat: &str| crew.seat(chat).map(|seat| seat.new_topic);
    assert_eq!(begins("mia-before"), Some(true));
    assert_eq!((begins("mia-now"), begins("mia-first")), (Some(false), Some(false)));
    assert!(crew.is_long_talk("mia-now"));
    assert!(!crew.is_long_talk("mia-before"), "only the talk of now can be too long");
    assert!(!crew.is_long_talk("mia-first"));
}
