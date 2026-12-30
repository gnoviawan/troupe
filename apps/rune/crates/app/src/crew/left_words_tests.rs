//! The app ends while words are on their way into a new topic, and the next window finds them.

use client::ws::{Command, Output};
use model::crew::WORDS_KEY;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsRequestType, WsWatchName};

use crate::State;
use crate::composer::Host;
use crate::composer_accounts_tests::{calls, settle};
use crate::composer_drafts::{DEBOUNCE, Saved};
use crate::crew::new_topic_scenes as scenes;
use crate::crew_rooms_tests::update;
use crate::tests::{present, runtime_with, tap};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const FROM: &str = "crew-raka";
const TO: &str = "crew-raka-2";
const OLD_KEY: &str = "chat-draft/shop/crew-raka";
const NEW_KEY: &str = "chat-draft/shop/crew-raka-2";
const STRIP: &str = "crew-topic-strip";
const NEXT: &str = "What do we say about the new Toraja beans?";
const READ: WsRequestType = WsRequestType::StoreRead;
const WRITE: WsRequestType = WsRequestType::StoreWrite;
const DELETE: WsRequestType = WsRequestType::StoreDelete;

fn chat(id: &str) -> Host {
    Host::Chat(id.into())
}

fn window(of: fn(&mut State)) -> Runtime<State> {
    let mut s = crate::crew_rooms_tests::scene(of);
    s.session.host = Some(crate::host::Host::quiet());
    s.crew_ui.place_loaded = true;
    s.crew_words_watched(&json!({"exists": false, "value": null}));
    let live = json!({"id": FROM, "agentId": "other", "status": "active", "title": null, "activeTurn": false, "openTurnId": null});
    s.session.chat.acp.sessions.insert(FROM.into(), serde_json::from_value(live).expect("a session"));
    runtime_with(s, DESKTOP)
}

fn is_about(payload: &Value, key: &str) -> bool {
    payload["key"].as_str().is_some_and(|at| at.ends_with(key))
}

/// The store says what it has under `key`.
fn stored(rt: &mut Runtime<State>, key: &str, value: Option<Value>) {
    let state = json!({"exists": value.is_some(), "value": value.map(model::persistence::stored)});
    let scope = rt.state.device_key(key);
    update(rt, |s| s.apply(Output::WatchState { watch: WsWatchName::Store, scope, state }));
}

/// The last request of `kind` about `key`.
fn asked(rt: &Runtime<State>, kind: WsRequestType, key: &str) -> Option<(u64, Value)> {
    calls(&rt.state, kind).into_iter().rfind(|(_, payload)| is_about(payload, key))
}

fn answer(rt: &mut Runtime<State>, call: u64, value: Option<&str>) {
    let value = value.map(|value| json!({"revision": 3, "value": model::persistence::stored(json!(value))}));
    update(rt, |s| s.apply(Output::Reply { call, result: Ok(value) }));
}

fn poll(rt: &mut Runtime<State>) {
    update(rt, |s| {
        s.crew_left_words_tick();
        s.composer_drafts_tick();
        s.crew_left_words_tick();
    });
}

fn typed(rt: &Runtime<State>, id: &str) -> String {
    rt.state.draft(&chat(id)).map(|draft| draft.edit.text.clone()).unwrap_or_default()
}

/// Send is pressed and the app ends: the draft that is in the store by then, and where it is.
fn sent_and_ended() -> (String, Value) {
    let mut rt = window(scenes::chat_scene);
    update(&mut rt, |s| {
        s.session.sync.sent.clear();
        let saved = Saved { key: Some(OLD_KEY.into()), stored: Some(String::new()), ..Saved::default() };
        s.session.composer.saved.by_host.insert(chat(FROM), saved);
    });
    tap(&mut rt, "composer-chat-crew-raka-send");
    settle(&mut rt);
    let at = |is: &dyn Fn(&WsRequestType, &Value) -> bool| {
        rt.state.session.sync.sent.iter().position(|c| matches!(c, Command::Call { kind, payload, .. } if is(kind, payload)))
    };
    let draft = at(&|kind, payload| *kind == WRITE && is_about(payload, OLD_KEY)).expect("the words are saved");
    let place = at(&|kind, payload| *kind == WRITE && is_about(payload, WORDS_KEY)).expect("and where they are");
    let topic = at(&|kind, _| *kind == WsRequestType::CrewMemberOpenChat).expect("the computer is asked");
    assert!(draft < place && place < topic, "{draft} {place} {topic}");
    let value = |key: &str| model::persistence::unwrap_stored(asked(&rt, WRITE, key).expect("a write").1["value"].clone());
    (value(OLD_KEY).as_str().expect("a draft").to_owned(), value(WORDS_KEY))
}

/// `said`, as a message of the person in the new chat.
fn message(said: &str) -> model::acp::types::ChatMessage {
    let own = json!({"id": "turn:u1", "role": "user", "blocks": [{"type": "text", "text": said}], "streaming": false, "timestamp": 1});
    serde_json::from_value(own).expect("a message")
}

/// Raka has the chat of a new topic now or, with `is_topic` off, of another AI. `said` was said in it.
fn goes_on(rt: &mut Runtime<State>, is_topic: bool, said: Option<&str>) {
    let mut crew = json!({"members": rt.state.crew.members, "takesNewTopic": true});
    let raka = crew["members"].as_array_mut().expect("members").iter_mut().find(|m| m["id"] == "raka").expect("Raka");
    let personal = json!({"kind": "personal"});
    raka["chatId"] = json!(TO);
    raka["chats"] = json!([
        {"chatId": TO, "place": personal, "ended": false},
        {"chatId": FROM, "place": personal, "ended": true, "newTopic": is_topic},
    ]);
    update(rt, |s| {
        let acp = &mut s.session.chat.acp;
        acp.messages.insert(TO.into(), said.map(message).into_iter().collect());
        let line = json!({"id": format!("switch-splice:{FROM}:switch:seq-9"), "seq": 90, "newSessionId": TO, "fromConfigId": "assistant", "toConfigId": "assistant"});
        acp.agent_switches.insert(TO.into(), vec![line]);
        let live = json!({"id": TO, "agentId": "other", "status": "active", "title": null, "activeTurn": false, "openTurnId": null});
        acp.sessions.insert(TO.into(), serde_json::from_value(live).expect("a session"));
        s.session.chat.loaded.insert(TO.into());
        s.apply(Output::WatchDelta { watch: WsWatchName::Crew, scope: String::new(), delta: crew });
    });
    settle(rt);
}

/// The next window after the app ended, with what it kept of the words.
fn opened_after(left: &Value, is_topic: bool, said: Option<&str>) -> Runtime<State> {
    let mut rt = window(scenes::add_scene);
    goes_on(&mut rt, is_topic, said);
    stored(&mut rt, WORDS_KEY, Some(left.clone()));
    update(&mut rt, |s| s.session.sync.sent.clear());
    rt
}

/// The store gives the draft of the old chat back.
fn read_back(rt: &mut Runtime<State>, draft: &str) {
    poll(rt);
    let (call, _) = asked(rt, READ, OLD_KEY).expect("the old draft is read");
    answer(rt, call, Some(draft));
    poll(rt);
    settle(rt);
}

#[test]
fn words_on_their_way_are_in_the_box_of_the_new_topic_after_a_restart() {
    let (draft, place) = sent_and_ended();
    let mut rt = opened_after(&place, true, None);
    read_back(&mut rt, &draft);
    assert_eq!((typed(&rt, TO).as_str(), typed(&rt, FROM).as_str()), (NEXT, ""));
    assert!(!rt.state.topic_next(&chat(TO)) && !present(&rt, STRIP), "the topic began already");
    assert!(calls(&rt.state, WsRequestType::SendPrompt).is_empty(), "the person sends them");

    // The old copy stays until the new one is there.
    assert!(asked(&rt, DELETE, OLD_KEY).is_none());
    let on_screen = Saved { key: Some(NEW_KEY.into()), unread: true, touched: true, ..Saved::default() };
    update(&mut rt, |s| _ = s.session.composer.saved.by_host.insert(chat(TO), on_screen));
    poll(&mut rt);
    let (call, _) = asked(&rt, READ, NEW_KEY).expect("what was saved there is read first");
    answer(&mut rt, call, None);
    poll(&mut rt);
    update(&mut rt, |s| s.now += DEBOUNCE + 0.1);
    poll(&mut rt);
    let (call, _) = asked(&rt, WRITE, NEW_KEY).expect("the words are saved in the new chat");
    assert!(asked(&rt, DELETE, OLD_KEY).is_none(), "the store has not answered");
    answer(&mut rt, call, None);
    poll(&mut rt);
    assert!(asked(&rt, DELETE, OLD_KEY).is_some());
    assert_eq!(rt.state.crew.words_left.get("raka").map(String::as_str), Some(NEW_KEY));
}

#[test]
fn the_strip_is_there_again_when_no_topic_began() {
    let (draft, place) = sent_and_ended();
    let mut rt = window(scenes::add_scene);
    update(&mut rt, |s| {
        s.restore_saved_text(&chat(FROM), &draft);
    });
    assert!(typed(&rt, FROM) == NEXT && present(&rt, STRIP), "the same chat");

    let mut rt = opened_after(&place, false, None);
    read_back(&mut rt, &draft);
    assert!(typed(&rt, TO) == NEXT && rt.state.topic_next(&chat(TO)), "another AI took over");
}

#[test]
fn words_that_were_sent_before_the_app_ended_do_not_come_back() {
    let (draft, place) = sent_and_ended();
    for (said, left) in [(NEXT, ""), ("Something else", NEXT)] {
        let mut rt = opened_after(&place, true, Some(said));
        read_back(&mut rt, &draft);
        assert_eq!((typed(&rt, TO).as_str(), typed(&rt, FROM).as_str()), (left, ""), "{said}");
    }
}

/// Raka's chat is in a window of its own as well, with the words that both read from the store.
#[test]
fn words_that_another_window_sent_do_not_come_back_here() {
    for on_screen in [false, true] {
        let mut rt = window(scenes::add_scene);
        update(&mut rt, |s| {
            s.draft_mut(&chat(FROM)).edit = rune::TextEdit::new(NEXT);
            let saved = Saved { key: Some(OLD_KEY.into()), stored: Some(NEXT.into()), ..Saved::default() };
            s.session.composer.saved.by_host.insert(chat(FROM), saved);
            // With this the new chat has a place in the store.
            s.session.chat.acp.session_index.push(json!({"id": TO, "kind": "quick"}).as_object().cloned().expect("a row"));
            if !on_screen {
                s.crew.member_chat = model::crew::MemberChat::Idle;
                s.crew.crew_page = model::crew::CrewPage::Today;
            }
        });
        settle(&mut rt);
        goes_on(&mut rt, true, None);
        poll(&mut rt);
        update(&mut rt, |s| s.now += DEBOUNCE + 0.1);
        poll(&mut rt);
        assert_eq!(typed(&rt, TO), NEXT, "on screen: {on_screen}");
        if !on_screen {
            assert!(asked(&rt, READ, TO).is_none() && asked(&rt, WRITE, TO).is_none(), "a page that shows the chat saves it");
            assert!(asked(&rt, DELETE, OLD_KEY).is_none());
        }

        // The other window sent them a moment later.
        update(&mut rt, |s| {
            s.session.chat.acp.messages.insert(TO.into(), vec![message(NEXT)]);
            s.crew_other_ai_tick();
        });
        assert_eq!(typed(&rt, TO), "", "on screen: {on_screen}");
        update(&mut rt, |s| {
            s.draft_mut(&chat(TO)).edit = rune::TextEdit::new(NEXT);
            s.crew_other_ai_tick();
        });
        assert_eq!(typed(&rt, TO), NEXT, "the person can say it again");
    }
}

/// A window that shows only one chat never learns what another one put away or which page it is on.
#[test]
fn typing_does_not_write_the_place_that_another_window_is_at() {
    let mut rt = window(scenes::add_scene);
    update(&mut rt, |s| {
        s.session.sync.sent.clear();
        let saved = Saved { key: Some(OLD_KEY.into()), stored: Some(String::new()), touched: true, ..Saved::default() };
        s.session.composer.saved.by_host.insert(chat(FROM), saved);
        s.draft_mut(&chat(FROM)).edit = rune::TextEdit::new("Half a sentence");
    });
    poll(&mut rt);
    update(&mut rt, |s| s.now += DEBOUNCE + 0.1);
    poll(&mut rt);
    let (call, _) = asked(&rt, WRITE, OLD_KEY).expect("the words are saved");
    answer(&mut rt, call, None);
    poll(&mut rt);
    let (_, payload) = asked(&rt, WRITE, WORDS_KEY).expect("and where they are");
    assert_eq!(model::persistence::unwrap_stored(payload["value"].clone()), json!({"raka": OLD_KEY}));
    assert!(asked(&rt, WRITE, model::crew::KEY).is_none(), "the place is not this window's to write");
}

/// The app that wrote this place kept the words in it.
#[test]
fn words_that_an_older_app_kept_with_the_place_are_not_lost() {
    let place = json!({"mode": "crew", "crewPage": "today", "wordsLeft": {"raka": OLD_KEY}});
    for place_first in [true, false] {
        let mut rt = window(scenes::add_scene);
        update(&mut rt, |s| {
            s.crew_ui.place_loaded = false;
            s.crew_ui.words = super::Stored::Asked;
        });
        goes_on(&mut rt, true, None);
        update(&mut rt, |s| s.session.sync.sent.clear());
        if place_first {
            stored(&mut rt, model::crew::KEY, Some(place.clone()));
            poll(&mut rt);
            assert!(asked(&rt, READ, OLD_KEY).is_none() && asked(&rt, WRITE, WORDS_KEY).is_none(), "the new key may know better");
            stored(&mut rt, WORDS_KEY, None);
        } else {
            stored(&mut rt, WORDS_KEY, None);
            stored(&mut rt, model::crew::KEY, Some(place.clone()));
        }
        read_back(&mut rt, NEXT);
        assert_eq!(typed(&rt, TO), NEXT, "place first: {place_first}");
        let (_, payload) = asked(&rt, WRITE, WORDS_KEY).expect("they have their own key from now on");
        assert_eq!(model::persistence::unwrap_stored(payload["value"].clone()), json!({"raka": OLD_KEY}));
    }

    // Afterwards the old place counts no more.
    for place_first in [true, false] {
        let mut rt = window(scenes::add_scene);
        update(&mut rt, |s| {
            s.crew_ui.place_loaded = false;
            s.crew_ui.words = super::Stored::Asked;
        });
        let mut both = [(model::crew::KEY, place.clone()), (WORDS_KEY, json!({}))];
        if !place_first {
            both.reverse();
        }
        for (key, value) in both {
            stored(&mut rt, key, Some(value));
        }
        assert!(rt.state.crew.words_left.is_empty(), "place first: {place_first}");
    }
}
