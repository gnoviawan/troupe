use client::ws::Output;
use rune::{Key, KeyEvent, Mods, Runtime, TextEdit};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType, WsWatchName};
use ui::composer::skills::TOPIC;

use super::*;
use crate::composer_accounts_tests::{calls, settle};
use crate::crew::new_topic_scenes as scenes;
use crate::crew_groups_tests::{says, tells};
use crate::crew_rooms_tests::{at_work, open_at_work, rect, room_delta, update};
use crate::crew_routines_tests;
use crate::sync::CLOSED;
use crate::tests::{present, runtime_with, tap, tap_settled};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const SMALL: (f32, f32) = (320.0, 640.0);
const GROUP: &str = "shop-team";
const FROM: &str = "crew-raka";
const TO: &str = "crew-raka-2";
const BOX: &str = "composer-chat-crew-raka";
const STRIP: &str = "crew-topic-strip";
const LEAVE: &str = "crew-topic-leave";
const REPLY: &str = "crew-reply-strip";
const NEXT: &str = "What do we say about the new Toraja beans?";
const BUSY: &str = "Raka is still at work here. Press Stop or wait.";
const OPEN: WsRequestType = WsRequestType::CrewMemberOpenChat;
const SEND: &str = "crew_group_send";

type Scene = fn(&mut State);

/// A new topic that is not sent yet, in both places of a talk and in both workspaces.
const NEXT_ONES: [Scene; 4] = [scenes::chat_scene, scenes::code_chat_scene, scenes::group_scene, scenes::code_group_scene];

fn live(id: &str) -> Value {
    json!({"id": id, "agentId": "other", "status": "active", "title": null, "activeTurn": false, "openTurnId": null})
}

fn scene(scene: Scene) -> State {
    let mut s = crate::crew_rooms_tests::scene(scene);
    s.session.host = Some(crate::host::Host::quiet());
    let sessions = &mut s.session.chat.acp.sessions;
    if !sessions.contains_key(FROM) {
        sessions.insert(FROM.into(), serde_json::from_value(live(FROM)).expect("a session"));
    }
    if s.crew_ui.rooms.group(GROUP).is_some() {
        // The store was asked for a saved draft and has none.
        let saved = &mut s.crew_ui.rooms.group_mut(GROUP).saved;
        (saved.key, saved.stored) = (Some("crew/group-draft/shop-team".into()), Some(String::new()));
    }
    s
}

fn drawn(of: Scene, size: (f32, f32)) -> Runtime<State> {
    let mut rt = runtime_with(scene(of), size);
    rt.settle_all();
    rt.frame(0.1);
    rt
}

/// [`drawn`], with a row for each who is at work.
fn waits(of: Scene, size: (f32, f32)) -> Runtime<State> {
    let mut rt = drawn(of, size);
    if present(&rt, "crew-group-at-work-toggle") {
        open_at_work(&mut rt);
    }
    rt
}

fn raka() -> Host {
    Host::Chat(FROM.into())
}

fn shop() -> Host {
    Host::Group(GROUP.into())
}

fn host_of(rt: &Runtime<State>) -> Host {
    if rt.state.crew_ui.rooms.group(GROUP).is_some_and(|room| !room.room.is_empty()) { shop() } else { raka() }
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    rt.settle_all();
    rt.frame(0.1);
}

fn typed(s: &State, host: &Host) -> String {
    match host {
        Host::Group(id) => s.crew_ui.rooms.group(id).expect("the room").draft.text.clone(),
        _ => s.draft(host).map(|draft| draft.edit.text.clone()).unwrap_or_default(),
    }
}

fn type_in(rt: &mut Runtime<State>, words: &str) {
    update(rt, |s| s.draft_mut(&raka()).edit = TextEdit::new(words));
}

/// How often the line stands in the talk.
fn lines(rt: &Runtime<State>) -> usize {
    rt.elements().iter().filter(|e| !e.exiting && e.text.as_deref() == Some("New topic")).count()
}

/// What went out as a message, with the chat it went to.
fn sent(rt: &Runtime<State>) -> Vec<(String, String)> {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let sends = calls(&rt.state, WsRequestType::SendPrompt);
    sends.iter().map(|(_, sent)| (text(&sent["sessionId"]), text(&sent["content"][0]["text"]))).collect()
}

fn answer(rt: &mut Runtime<State>, result: Result<Value, &str>) {
    let call = calls(&rt.state, OPEN).last().expect("a request on the wire").0;
    let result = result.map(Some).map_err(|code| WsError { code: code.into(), message: "raw words".into(), details: None });
    update(rt, |s| s.apply(Output::Reply { call, result }));
    settle(rt);
}

fn went(to: &str, changed: bool) -> Result<Value, &'static str> {
    Ok(json!({"memberId": "raka", "chatId": to, "changed": changed}))
}

/// The chat of the new topic is read here, with what was said before it.
fn chat_comes(rt: &mut Runtime<State>) {
    update(rt, |s| {
        let acp = &mut s.session.chat.acp;
        let mut before = acp.messages.get(FROM).cloned().unwrap_or_default();
        for message in &mut before {
            message.id = format!("switch-splice:{FROM}:{}", message.id);
        }
        acp.messages.insert(TO.into(), before);
        let line = json!({"id": format!("switch-splice:{FROM}:switch:seq-9"), "seq": 90, "newSessionId": TO, "fromConfigId": "assistant", "toConfigId": "assistant"});
        acp.agent_switches.insert(TO.into(), vec![line]);
        acp.sessions.insert(TO.into(), serde_json::from_value(live(TO)).expect("a session"));
        s.session.chat.loaded.insert(TO.into());
    });
}

/// The crew says that Raka's chat is another one now, because a new topic began.
fn watch(rt: &mut Runtime<State>) {
    watch_after(rt, true);
}

/// The same, after a new topic or after a change of AI.
fn watch_after(rt: &mut Runtime<State>, new_topic: bool) {
    let mut crew = json!({"members": rt.state.crew.members, "takesNewTopic": true});
    let raka = crew["members"].as_array_mut().expect("members").iter_mut().find(|m| m["id"] == "raka").expect("Raka");
    let place = json!({"kind": "personal"});
    raka["chatId"] = json!(TO);
    raka["chats"] = json!([
        {"chatId": TO, "place": place, "ended": false},
        {"chatId": FROM, "place": place, "ended": true, "newTopic": new_topic},
    ]);
    update(rt, |s| s.apply(Output::WatchDelta { watch: WsWatchName::Crew, scope: String::new(), delta: crew }));
    settle(rt);
}

fn send(rt: &mut Runtime<State>) {
    tap(rt, &format!("{BOX}-send"));
    settle(rt);
}

#[test]
fn the_plus_has_it_where_something_was_said_and_the_computer_knows_topics() {
    for (of, host) in [(scenes::add_scene as Scene, raka()), (scenes::code_add_scene, raka()), (scenes::group_add_scene, shop())] {
        let mut s = scene(of);
        assert!(s.box_skills(&host).topic, "{host:?}");
        match &host {
            Host::Group(id) => s.crew_ui.rooms.group_mut(id).room.takes_new_topic = false,
            _ => s.crew.takes.new_topic = false,
        }
        assert!(!s.box_skills(&host).topic, "{host:?}: an older computer would lose what is meant");
    }
    let mut s = scene(scenes::add_scene);
    s.session.chat.acp.messages.insert(FROM.into(), Vec::new());
    assert!(!s.box_skills(&raka()).topic, "a talk that is empty is one already");
    let mut rt = drawn(scenes::add_scene, DESKTOP);
    chat_comes(&mut rt);
    watch(&mut rt);
    assert!(!rt.state.box_skills(&Host::Chat(TO.into())).topic, "and so is one that just began");
}

#[test]
fn the_row_in_the_plus_puts_a_strip_over_the_words_and_sends_nothing() {
    for size in [DESKTOP, PHONE] {
        for of in [scenes::add_scene as Scene, scenes::code_add_scene, scenes::group_add_scene] {
            let mut rt = drawn(of, size);
            let host = host_of(&rt);
            assert!(says(&rt, "New topic") && !present(&rt, STRIP), "{size:?}");
            if size == PHONE {
                tap_settled(&mut rt, "add-topic");
            } else {
                rt.update(|s, tx| assert!(s.composer_skill(&host, TOPIC, tx)));
                rt.settle_all();
                rt.frame(0.1);
            }
            assert!(present(&rt, STRIP) && says(&rt, BEGINS), "{size:?} {host:?}");
            let with = if host == shop() { "New topic in Shop team" } else { "New topic with Raka" };
            assert!(says(&rt, with), "{size:?}");
            assert!(calls(&rt.state, OPEN).is_empty() && sent(&rt).is_empty());
            assert!(!rt.state.box_skills(&host).topic, "it is not offered twice");
        }
    }
}

#[test]
fn the_cross_takes_it_back_and_the_words_stay() {
    for of in NEXT_ONES {
        for size in [DESKTOP, PHONE, SMALL] {
            let mut rt = drawn(of, size);
            let host = host_of(&rt);
            let words = typed(&rt.state, &host);
            let ([x, y, w, h], close, says) = (rect(&rt, STRIP), rect(&rt, LEAVE), rect(&rt, "crew-topic-says"));
            assert!(x >= 0.0 && x + w <= size.0 && says[0] + says[2] <= x + w, "{size:?}: {x} {w} {says:?}");
            assert!(y + h <= rect(&rt, &rt.state.field_of(&host))[1] + 0.5, "{size:?}: over the words");
            if size != DESKTOP {
                assert!(close[2] >= 44.0 && close[3] >= 44.0, "{size:?}: {close:?}");
            }
            tap(&mut rt, LEAVE);
            rt.settle_all();
            assert!(!present(&rt, STRIP) && !rt.state.topic_next(&host), "{size:?}");
            assert_eq!(typed(&rt.state, &host), words);
            assert!(!words.is_empty() && calls(&rt.state, OPEN).is_empty());
        }
    }
}

#[test]
fn escape_in_an_empty_box_takes_the_reply_away_first_and_then_the_topic() {
    for of in [scenes::reply_scene as Scene, scenes::code_reply_scene] {
        let mut rt = drawn(of, DESKTOP);
        let field = format!("{BOX}-field");
        tap(&mut rt, &field);
        press(&mut rt, Key::Escape);
        assert!(present(&rt, STRIP) && present(&rt, REPLY), "something is written");
        type_in(&mut rt, "");
        tap(&mut rt, &field);
        press(&mut rt, Key::Escape);
        assert!(present(&rt, STRIP) && !present(&rt, REPLY));
        tap(&mut rt, &field);
        press(&mut rt, Key::Escape);
        assert!(!present(&rt, STRIP));
    }
}

#[test]
fn code_does_not_offer_to_stop_with_escape_while_that_takes_the_strip() {
    let mut rt = drawn(scenes::code_chat_scene, DESKTOP);
    type_in(&mut rt, "");
    update(&mut rt, |s| s.session.chat.acp.sessions.get_mut(FROM).expect("a chat").active_turn = true);
    assert!(present(&rt, STRIP) && !says(&rt, "esc to stop"));
    update(&mut rt, |s| s.set_topic_next(&raka(), false));
    assert!(!present(&rt, STRIP) && says(&rt, "esc to stop"));
}

#[test]
fn send_begins_the_topic_and_the_words_go_out_once_in_its_chat() {
    for (of, in_code) in [(scenes::chat_scene as Scene, false), (scenes::code_chat_scene, true)] {
        // On another device somebody was faster, or this one asked twice.
        for changed in [true, false] {
            let mut rt = drawn(of, DESKTOP);
            send(&mut rt);
            let asked = calls(&rt.state, OPEN);
            let go_on = json!({"agentId": "assistant", "insteadOf": FROM, "newTopic": true});
            assert_eq!(asked.last().expect("a request").1, json!({"memberId": "raka", "goOn": go_on}));
            assert!(sent(&rt).is_empty() && typed(&rt.state, &raka()) == NEXT, "the words wait in the box");
            assert!(says(&rt, COMING));
            let count = asked.len();
            send(&mut rt);
            assert_eq!(calls(&rt.state, OPEN).len(), count, "a second press asks nothing more");

            chat_comes(&mut rt);
            answer(&mut rt, went(TO, changed));
            watch(&mut rt);
            assert_eq!(sent(&rt), [(TO.to_owned(), NEXT.to_owned())]);
            assert_eq!(typed(&rt.state, &Host::Chat(TO.into())), "");
            assert!(!present(&rt, STRIP), "the next message begins nothing");
            assert_eq!(lines(&rt), 1, "in Code: {in_code}");
            assert!(tells(&rt, "Which photo goes with the Saturday post?"), "nothing is lost");
            assert!(!tells(&rt, "goes on with") && !tells(&rt, "thinks with"), "no AI changed");
        }
    }
}

/// The words go over to another chat, so a skill that was typed is known before they do.
#[test]
fn a_skill_typed_with_a_dollar_goes_along_into_the_topic() {
    let mut rt = drawn(scenes::chat_scene, DESKTOP);
    update(&mut rt, |s| {
        s.set_setting(crate::composer_skills::SETTING, json!(true));
        for chat in [FROM, TO] {
            let root = s.skills_root(&Host::Chat(chat.into()));
            let review = json!([{"name": "review", "description": "", "scope": "project", "path": "/s/review/SKILL.md"}]);
            s.skills_listed(root, Ok(review));
        }
    });
    type_in(&mut rt, "$review the beans");
    send(&mut rt);
    let waits = rt.state.draft(&raka()).expect("the words").edit.pills().count();
    assert!(sent(&rt).is_empty() && waits == 1, "the skill is a pill while the topic comes");

    chat_comes(&mut rt);
    answer(&mut rt, went(TO, true));
    watch(&mut rt);
    let sent = sent(&rt);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(sent[0].0 == TO && sent[0].1.contains("/s/review/SKILL.md"), "{sent:?}");
}

/// Raka's chat crashed with a message waiting in it.
fn crashed_with(rt: &mut Runtime<State>, words: &str) {
    update(rt, |s| {
        let acp = &mut s.session.chat.acp;
        acp.sessions.get_mut(FROM).expect("a chat").status = model::acp::types::SessionStatus::Error;
        acp.prompt_queues.insert(FROM.into(), vec![json!({"id": "q1", "blocks": [{"type": "text", "text": words}]})]);
    });
    settle(rt);
}

fn turn_ends(rt: &mut Runtime<State>, chat: &str) {
    let over = json!({"_onPromptComplete": [{"agentId": "other", "sessionId": chat, "stopReason": "end_turn"}, null]});
    update(rt, |s| s.acp_step(serde_json::from_value(over).expect("an event")));
    settle(rt);
}

#[test]
fn what_waited_for_the_old_topic_goes_out_only_when_the_person_says_so() {
    const OLD: &str = "And use the photo with Rina for Sunday.";
    let one = |words: &str| (TO.to_owned(), words.to_owned());
    for (of, waits) in [(scenes::chat_scene as Scene, "waiting"), (scenes::code_chat_scene, "queued")] {
        let mut rt = drawn(of, DESKTOP);
        crashed_with(&mut rt, OLD);
        send(&mut rt);
        chat_comes(&mut rt);
        answer(&mut rt, went(TO, true));
        watch(&mut rt);
        assert_eq!(sent(&rt), [one(NEXT)], "the first message of the topic");
        assert!(says(&rt, "1 from the topic before") && says(&rt, OLD), "the person sees it");
        turn_ends(&mut rt, TO);
        assert_eq!(sent(&rt), [one(NEXT)], "it still waits after the answer");

        // What is sent now does not wait behind it, and says so while the teammate works.
        update(&mut rt, |s| s.acp_step(model::acp::Event::SendPrompt(TO.into(), "How much are they?".into())));
        update(&mut rt, |s| s.acp_step(model::acp::Event::SendPrompt(TO.into(), "Per bag.".into())));
        settle(&mut rt);
        assert!(says(&rt, &format!("2 {waits}, 1 from before")));
        turn_ends(&mut rt, TO);
        turn_ends(&mut rt, TO);
        let own = [NEXT, "How much are they?", "Per bag."].map(one);
        assert_eq!(sent(&rt), own);

        tap(&mut rt, &format!("composer-chat-{TO}-queue-steer-0"));
        settle(&mut rt);
        assert_eq!(sent(&rt).last(), Some(&one(OLD)));
        assert!(!says(&rt, "from the topic before"));
    }
}

/// Then this window only sees what became of it.
#[test]
fn what_waited_stays_too_when_the_topic_began_on_another_device() {
    let mut rt = drawn(scenes::add_scene, DESKTOP);
    crashed_with(&mut rt, "And use the photo with Rina for Sunday.");
    chat_comes(&mut rt);
    watch(&mut rt);
    assert!(sent(&rt).is_empty() && says(&rt, "1 from the topic before"));

    // The new chat can take messages before this window has read it.
    let mut rt = drawn(scenes::add_scene, DESKTOP);
    crashed_with(&mut rt, "And use the photo with Rina for Sunday.");
    watch(&mut rt);
    update(&mut rt, |s| _ = s.session.chat.acp.sessions.insert(TO.into(), serde_json::from_value(live(TO)).expect("a session")));
    turn_ends(&mut rt, TO);
    assert!(sent(&rt).is_empty());

    // With another AI the talk goes on, and so does what waited for it.
    let mut rt = drawn(scenes::add_scene, DESKTOP);
    crashed_with(&mut rt, "And use the photo with Rina for Sunday.");
    chat_comes(&mut rt);
    watch_after(&mut rt, false);
    assert_eq!(sent(&rt).len(), 1);
}

#[test]
fn a_chat_in_which_nothing_was_said_takes_the_words_itself() {
    for waits in [false, true] {
        let mut rt = drawn(scenes::chat_scene, DESKTOP);
        if waits {
            crashed_with(&mut rt, "And use the photo with Rina for Sunday.");
            update(&mut rt, |s| _ = s.session.chat.acp.sessions.insert(FROM.into(), serde_json::from_value(live(FROM)).expect("a session")));
        }
        send(&mut rt);
        answer(&mut rt, went(FROM, false));
        assert_eq!(sent(&rt), [(FROM.to_owned(), NEXT.to_owned())]);
        assert!(!present(&rt, STRIP) && !tells(&rt, "older Troupe"));
        assert_eq!(says(&rt, "1 from the topic before"), waits);
    }
}

#[test]
fn while_the_teammate_works_nothing_goes_out_and_the_strip_says_what_helps() {
    for size in [DESKTOP, PHONE, SMALL] {
        let mut rt = drawn(scenes::waits_scene, size);
        let is_said = |rt: &Runtime<State>| says(rt, BUSY) || size != DESKTOP && says(rt, "Press Stop, or wait for Raka.");
        assert!(is_said(&rt), "{size:?}: before anything is pressed");
        let height = rect(&rt, STRIP)[3];
        update(&mut rt, |s| s.composer_send(&raka()));
        settle(&mut rt);
        assert!(rt.state.new_topic_refused(FROM) == Some(BUSY) && is_said(&rt), "{size:?}: in red");
        assert_eq!(rect(&rt, STRIP)[3], height, "{size:?}: the box does not grow");
        assert!(calls(&rt.state, OPEN).is_empty() && sent(&rt).is_empty());
        assert_eq!(typed(&rt.state, &raka()), NEXT);
    }
}

#[test]
fn a_job_that_was_stopped_from_its_card_refuses_nothing_any_more() {
    let job = |rev: i64, state: &str, why: Value| {
        json!({
            "id": "w1", "rev": rev, "memberId": "raka", "chatId": FROM, "turnId": "u2", "goal": "Five photos", "parts": [{"text": "The first", "done": false}],
            "state": state, "why": why, "rounds": 1, "roundsMax": 10, "roundTurns": [], "workedMs": 0, "answers": ["stop"], "createdAt": 1,
        })
    };
    let is_red = |rt: &Runtime<State>| rt.elements().iter().any(|e| e.key.as_deref() == Some("crew-topic-says") && !e.exiting && e.role == "alert");
    let mut rt = drawn(scenes::chat_scene, DESKTOP);
    update(&mut rt, |s| s.crew_works_watched(&json!({"works": [job(1, "working", Value::Null)]}), false));
    // The button waits, and Enter asks.
    update(&mut rt, |s| s.composer_send(&raka()));
    assert!(is_red(&rt) && says(&rt, BUSY));
    update(&mut rt, |s| s.crew_works_watched(&json!({"works": [job(2, "ended", json!("stopped"))]}), false));
    assert!(!is_red(&rt) && says(&rt, BEGINS));
    send(&mut rt);
    assert_eq!(calls(&rt.state, OPEN).len(), 1);
}

/// Both lines keep to one row, so the box stays as high when Raka's turn begins or ends.
#[test]
fn on_a_phone_the_box_is_as_high_while_the_teammate_works() {
    for size in [PHONE, SMALL] {
        let mut rt = drawn(scenes::chat_scene, size);
        let height = |rt: &Runtime<State>| (rect(rt, STRIP)[3], rect(rt, "crew-topic-says")[3], rect(rt, "crew-member-goes-to")[3]);
        let before = height(&rt);
        update(&mut rt, |s| {
            let works = json!({"id": FROM, "agentId": "other", "status": "active", "title": null, "activeTurn": true, "openTurnId": "turn:u9"});
            s.session.chat.acp.sessions.insert(FROM.into(), serde_json::from_value(works).expect("a session"));
        });
        assert!(!says(&rt, BEGINS), "{size:?}: Raka works");
        assert_eq!(height(&rt), before, "{size:?}");
    }
}

/// The link was made anew, and the crew is not read again yet: this could be anybody's chat.
#[test]
fn send_waits_with_its_strip_until_the_crew_is_back() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(scenes::code_chat_scene, size);
        let crew = json!({"members": rt.state.crew.members, "takesNewTopic": true});
        update(&mut rt, |s| {
            s.crew.relink("this computer");
            s.composer_send(&raka());
        });
        settle(&mut rt);
        assert!(sent(&rt).is_empty() && calls(&rt.state, OPEN).is_empty(), "{size:?}");
        assert_eq!(typed(&rt.state, &raka()), NEXT);
        assert!(present(&rt, STRIP) && says(&rt, AWAY), "{size:?}");

        update(&mut rt, |s| s.apply(Output::WatchDelta { watch: WsWatchName::Crew, scope: String::new(), delta: crew }));
        assert!(present(&rt, STRIP) && says(&rt, BEGINS), "{size:?}");
        update(&mut rt, |s| s.composer_send(&raka()));
        settle(&mut rt);
        assert!(sent(&rt).is_empty() && calls(&rt.state, OPEN).len() == 1, "{size:?}: now it begins the topic");
    }
}

#[test]
fn a_topic_that_did_not_begin_says_why_and_the_same_press_tries_again() {
    for (code, why) in [("CREW_MEMBER_BUSY", BUSY), ("CREW_CHAT_FAILED", "did not start. Try again.")] {
        for size in [DESKTOP, PHONE] {
            let mut rt = drawn(scenes::chat_scene, size);
            send(&mut rt);
            answer(&mut rt, Err(code));
            assert!(tells(&rt, why) && !tells(&rt, "raw words"), "{code}");
            assert!(present(&rt, STRIP) && typed(&rt.state, &raka()) == NEXT && sent(&rt).is_empty());
            let count = calls(&rt.state, OPEN).len();
            send(&mut rt);
            assert_eq!(calls(&rt.state, OPEN).len(), count + 1, "{code}");
        }
    }
}

#[test]
fn a_lost_answer_is_read_from_the_crew_and_sends_only_what_was_sent() {
    for (then, goes_out) in [(NEXT, true), ("Something else by now", false)] {
        let mut rt = drawn(scenes::chat_scene, DESKTOP);
        send(&mut rt);
        answer(&mut rt, Err(CLOSED));
        assert!(tells(&rt, "Your computer did not answer."));
        type_in(&mut rt, then);
        chat_comes(&mut rt);
        watch(&mut rt);
        let host = Host::Chat(TO.into());
        if goes_out {
            assert_eq!(sent(&rt), [(TO.to_owned(), NEXT.to_owned())]);
        } else {
            assert!(sent(&rt).is_empty());
            assert_eq!(typed(&rt.state, &host), then, "the words are in the box of the new topic");
        }
        assert!(!rt.state.topic_next(&host), "it began already");
        watch(&mut rt);
        assert_eq!(sent(&rt).len(), usize::from(goes_out));
    }
}

/// Raka goes on with another AI while a new topic is half written: by a press here, or elsewhere.
#[test]
fn the_strip_and_its_words_outlive_a_change_of_the_ai() {
    for (of, here) in [(scenes::chat_scene as Scene, false), (scenes::chat_scene, true), (scenes::code_chat_scene, false)] {
        let mut rt = drawn(of, DESKTOP);
        chat_comes(&mut rt);
        if here {
            update(&mut rt, |s| {
                s.crew.takes.another_ai = true;
                s.go_on_with(FROM, "acp-registry:codex-acp", false);
            });
            answer(&mut rt, went(TO, true));
        }
        watch_after(&mut rt, false);
        let host = Host::Chat(TO.into());
        assert_eq!(typed(&rt.state, &host), NEXT, "here: {here}");
        assert!(rt.state.topic_next(&host) && present(&rt, STRIP), "here: {here}");
        assert!(sent(&rt).is_empty() && !rt.state.topic_next(&raka()));

        update(&mut rt, |s| s.composer_send(&host));
        settle(&mut rt);
        let go_on = calls(&rt.state, OPEN).pop().expect("a request").1["goOn"].clone();
        assert_eq!((&go_on["insteadOf"], &go_on["newTopic"]), (&json!(TO), &json!(true)));
        assert!(sent(&rt).is_empty(), "the words do not go into the old topic");
        // Nothing was said there yet, so the computer takes that chat for the topic.
        answer(&mut rt, went(TO, true));
        assert_eq!(sent(&rt), [(TO.to_owned(), NEXT.to_owned())]);
    }
}

#[test]
fn what_still_ran_is_said_to_be_stopped_and_only_then() {
    for ran in [true, false] {
        let mut rt = drawn(scenes::chat_scene, DESKTOP);
        send(&mut rt);
        chat_comes(&mut rt);
        answer(&mut rt, Ok(json!({"memberId": "raka", "chatId": TO, "changed": true, "stopped": ran})));
        assert_eq!(tells(&rt, "What Raka still had running in the background was stopped."), ran);
    }
}

#[test]
fn each_topic_begins_with_its_line_and_everything_stays_above_it() {
    for size in [DESKTOP, PHONE] {
        for (of, count) in [
            (scenes::topics_scene as Scene, 2),
            (scenes::code_topics_scene, 2),
            (scenes::group_topics_scene, 1),
            (scenes::code_group_topics_scene, 1),
        ] {
            let rt = drawn(of, size);
            assert_eq!(lines(&rt), count, "{size:?}");
            assert!(!tells(&rt, "goes on with"), "{size:?}: no AI changed");
        }
        let rt = drawn(scenes::group_topics_scene, size);
        let line = rect(&rt, "crew-topic-m2");
        let [_, y, _, h] = rect(&rt, "crew-group-turn-t-post");
        assert!(y + h <= line[1] + 0.5, "{size:?}: under what was said before");
    }
}

#[test]
fn a_topic_begins_under_the_day_it_belongs_to() {
    for size in [DESKTOP, PHONE] {
        let rt = drawn(scenes::topics_scene, size);
        let tops = |is: &dyn Fn(&rune::ElementInfo) -> bool| -> Vec<f32> { rt.elements().iter().filter(|e| !e.exiting && is(e)).map(|e| e.rect[1]).collect() };
        let days = tops(&|e| e.key.as_deref().is_some_and(|key| key.starts_with("crew-talk-day-")));
        let topics = tops(&|e| e.text.as_deref() == Some(LINE));
        assert_eq!((days.len(), topics.len()), (2, 2), "{size:?}: yesterday and today");
        assert!(days[0] < topics[0] && topics[0] < days[1] && days[1] < topics[1], "{size:?}: {days:?} {topics:?}");
    }
}

#[test]
fn the_strip_is_one_line_wherever_there_is_room() {
    let middle = |rt: &Runtime<State>, key: &str| {
        let [_, y, _, h] = rect(rt, key);
        y + h / 2.0
    };
    for of in NEXT_ONES {
        let rt = drawn(of, DESKTOP);
        assert!((middle(&rt, "crew-topic-says") - middle(&rt, LEAVE)).abs() < 2.0);
        let rt = drawn(of, PHONE);
        assert!(middle(&rt, "crew-topic-says") > middle(&rt, LEAVE) + 8.0, "a line of its own on a phone");
    }
}

#[test]
fn a_group_gets_the_mark_with_the_message_and_only_with_that_one() {
    for of in [scenes::group_scene as Scene, scenes::code_group_scene] {
        let mut rt = drawn(of, DESKTOP);
        let words = typed(&rt.state, &shop());
        update(&mut rt, |s| assert!(s.send_group_message(GROUP)));
        let first = crew_routines_tests::calls(&rt.state, SEND)[0].1.clone();
        assert_eq!((&first["text"], &first["newTopic"]), (&json!(words), &json!(true)));
        update(&mut rt, |s| crew_routines_tests::answer(s, SEND, Err(("internal", "raw words"))));
        assert!(present(&rt, STRIP) && typed(&rt.state, &shop()) == words, "nothing is lost");

        update(&mut rt, |s| assert!(s.send_group_message(GROUP)));
        let message = json!({"kind": "message", "id": "m2", "seq": 9, "rev": 9, "at": 1, "text": words, "mentions": [], "newTopic": true});
        update(&mut rt, |s| crew_routines_tests::answer(s, SEND, Ok(json!({"entries": [message]}))));
        assert!(!present(&rt, STRIP) && lines(&rt) == 1);
        update(&mut rt, |s| {
            s.crew_ui.rooms.group_mut(GROUP).draft.insert("And in October?");
            assert!(s.send_group_message(GROUP));
        });
        let last = crew_routines_tests::calls(&rt.state, SEND).pop().expect("a message").1;
        assert_eq!((&last["text"], last.get("newTopic")), (&json!("And in October?"), None));
    }
}

#[test]
fn a_mark_that_the_computer_did_not_take_is_not_drawn() {
    let mut rt = drawn(scenes::group_scene, DESKTOP);
    let words = typed(&rt.state, &shop());
    update(&mut rt, |s| assert!(s.send_group_message(GROUP)));
    let message = json!({"kind": "message", "id": "m2", "seq": 9, "rev": 9, "at": 1, "text": words, "mentions": []});
    update(&mut rt, |s| crew_routines_tests::answer(s, SEND, Ok(json!({"entries": [message]}))));
    assert_eq!((lines(&rt), present(&rt, STRIP)), (0, false));
    assert!(says(&rt, &words), "the message is there");
}

#[test]
fn a_command_that_the_topic_ended_is_said_over_the_answer() {
    const ENDED: &str = "What Bima still had running in the background was stopped.";
    for of in [scenes::group_stopped_scene as Scene, scenes::code_group_stopped_scene] {
        for size in [DESKTOP, PHONE] {
            let mut rt = drawn(of, size);
            assert!(says(&rt, ENDED), "{size:?}");
            let running = |text: Option<&str>, rev: i64| {
                let live = text.map(|text| json!([{"turnId": "t-rain", "from": 0, "text": text}])).unwrap_or(json!([]));
                let bima = json!({
                    "kind": "turn", "id": "t-rain", "seq": 8, "rev": rev, "groupId": GROUP, "requestId": "m2", "memberId": "bima", "memberName": "Bima",
                    "cause": "message", "state": "running", "createdAt": 1, "startedAt": 1, "commandsStopped": true,
                });
                json!({"groupId": GROUP, "entries": [bima], "live": live})
            };
            update(&mut rt, |s| s.crew_room_watched("group:shop-team", &running(None, 20), true));
            assert!(present(&rt, "crew-group-works-t-rain") && !says(&rt, ENDED), "{size:?}: a line says who works");
            update(&mut rt, |s| s.crew_room_watched("group:shop-team", &running(Some("About"), 21), true));
            assert!(rect(&rt, "commands-stopped")[1] > rect(&rt, "crew-group-turn-t-rain")[1], "{size:?}: it is over the answer");
        }
        assert!(!tells(&drawn(scenes::group_topics_scene, DESKTOP), "in the background"));
    }
}

#[test]
fn a_topic_that_waits_says_for_what_under_its_line() {
    for (of, words) in [
        (scenes::group_waits_scene as Scene, "Waiting, Raka is still on something here."),
        (scenes::code_group_waits_scene, "Waiting, Raka is still on something here."),
        (scenes::group_asks_scene, "Waiting, Raka needs your answer here first."),
    ] {
        for size in [DESKTOP, PHONE, SMALL] {
            let rt = waits(of, size);
            assert!(at_work(&rt, words) && present(&rt, "crew-group-skip-t-rain"), "{size:?}: {words}");
            let (old, line) = (rect(&rt, "crew-group-message-m1"), rect(&rt, "crew-topic-m2"));
            assert!(old[1] + old[3] <= line[1] + 0.5 && line[1] < rect(&rt, "crew-group-waits-t-rain")[1], "{size:?}");
        }
    }
}

/// The computer tries again and again whether the turn can begin, and sends it each time.
#[test]
fn the_row_of_a_topic_that_waits_stands_still_until_its_turn_begins() {
    const WAITS: &str = "Waiting, Raka is still on something here.";
    for of in [scenes::group_waits_scene as Scene, scenes::code_group_waits_scene] {
        for size in [DESKTOP, PHONE] {
            let mut rt = waits(of, size);
            let row = |rt: &Runtime<State>| (rect(rt, "crew-group-waits-t-rain"), rect(rt, "crew-group-skip-t-rain"));
            let before = row(&rt);
            let send = |rt: &mut Runtime<State>, rev: i64, state: &str, started: Option<i64>| {
                let waits = started.is_none().then(|| json!({"place": {"kind": "group", "id": GROUP}}));
                let turn = json!({
                    "kind": "turn", "id": "t-rain", "seq": 4, "rev": rev, "groupId": GROUP, "requestId": "m2", "memberId": "raka", "memberName": "Raka",
                    "cause": "message", "state": state, "waiting": waits.is_some().then_some("busy"), "waitsFor": waits, "createdAt": 1, "startedAt": started,
                });
                update(rt, |s| s.crew_room_watched("group:shop-team", &json!({"groupId": GROUP, "entries": [turn]}), true));
            };
            for rev in 30..33 {
                send(&mut rt, rev, "queued", None);
                assert!(at_work(&rt, WAITS) && row(&rt) == before, "{size:?}: {rev}");
            }
            send(&mut rt, 33, "running", Some(2));
            assert!(!at_work(&rt, WAITS), "{size:?}: it began");
        }
    }
}

/// While the computer looks whether the turn can begin it says for a moment only that Raka is next.
#[test]
fn a_look_of_the_computer_moves_nothing_in_the_row_that_waits() {
    for of in [scenes::group_waits_scene as Scene, scenes::code_group_waits_scene] {
        for size in [PHONE, SMALL] {
            let mut rt = waits(of, size);
            let places = |rt: &Runtime<State>| ["crew-group-works-t-photo", "crew-topic-m2", "crew-group-waits-t-rain", "crew-group-skip-t-rain"].map(|key| rect(rt, key));
            let before = places(&rt);
            for (rev, waits, words) in [(30, false, "Raka is next."), (31, true, "Waiting, Raka is still on something here.")] {
                let place = waits.then(|| json!({"place": {"kind": "group", "id": GROUP}}));
                let turn = json!({
                    "kind": "turn", "id": "t-rain", "seq": 4, "rev": rev, "groupId": GROUP, "requestId": "m2", "memberId": "raka", "memberName": "Raka",
                    "cause": "message", "state": "queued", "waiting": waits.then_some("busy"), "waitsFor": place, "createdAt": 1,
                });
                update(&mut rt, |s| s.crew_room_watched("group:shop-team", &json!({"groupId": GROUP, "entries": [turn]}), true));
                assert!(at_work(&rt, words), "{size:?}: {words}");
                assert_eq!(places(&rt), before, "{size:?}: {words}");
            }
        }
    }
}

/// The computer ends the work before the topic with each of these.
#[test]
fn what_a_topic_waits_for_can_be_ended_with_skip_stop_and_try_again() {
    const STOP: &str = "crew_turn_stop";
    for of in [scenes::group_waits_scene as Scene, scenes::code_group_waits_scene, scenes::group_asks_scene] {
        for size in [DESKTOP, PHONE] {
            let mut rt = waits(of, size);
            tap_settled(&mut rt, "crew-group-skip-t-rain");
            assert_eq!(crew_routines_tests::calls(&rt.state, STOP)[0].1, json!({"turnId": "t-rain"}), "{size:?}");
            let turn = json!({
                "kind": "turn", "id": "t-rain", "seq": 4, "rev": 30, "groupId": GROUP, "requestId": "m2", "memberId": "raka", "memberName": "Raka",
                "cause": "message", "state": "stopped", "createdAt": 1, "finishedAt": 2,
            });
            update(&mut rt, |s| {
                crew_routines_tests::answer(s, STOP, Ok(json!({"stopped": 1})));
                s.crew_room_watched("group:shop-team", &json!({"groupId": GROUP, "entries": [turn]}), true);
            });
            tap_settled(&mut rt, "crew-group-stop-all");
            assert_eq!(crew_routines_tests::calls(&rt.state, STOP)[1].1, json!({"requestId": "m1"}), "{size:?}: the work before it");
            tap_settled(&mut rt, "crew-group-retry-t-rain");
            assert_eq!(crew_routines_tests::calls(&rt.state, "crew_turn_retry")[0].1, json!({"turnId": "t-rain"}), "{size:?}");
        }
    }
}

#[test]
fn the_line_leaves_the_group_with_its_message() {
    let mut rt = drawn(scenes::group_topics_scene, DESKTOP);
    assert_eq!(lines(&rt), 1);
    let Output::WatchDelta { watch, scope, mut delta } = room_delta(&json!([])) else { unreachable!() };
    delta["removed"] = json!(["m2", "t-rain"]);
    update(&mut rt, |s| s.apply(Output::WatchDelta { watch, scope, delta }));
    assert_eq!(lines(&rt), 0);
}
