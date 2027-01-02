use client::ws::{Command, Output};
use model::crew_via::Reply;
use serde_json::{json, Value};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::composer_drafts::{DEBOUNCE, READ_RETRY};
use crate::crew::reply::ToOne;
use crate::crew::take_back::LastMessage;
use crate::crew_routines_tests::answer;
use crate::{crew, State};

const GROUP: &str = "shop-team";
/// The words of [`asking`]'s last message.
const ORDER: &str = "@Bima order 20 kg of green beans for Tuesday.";

/// A group's page on a live link, with nothing written in it.
fn open() -> State {
    let mut s = State::default();
    crew::group_empty_scene(&mut s);
    s.session.status = client::link::Status::Live;
    s.session.sync.sent.clear();
    s
}

/// The same with a last message that nobody has read.
fn asking() -> State {
    let mut s = State::default();
    crew::group_take_back_scene(&mut s);
    s.session.status = client::link::Status::Live;
    s.session.sync.sent.clear();
    s
}

/// The store requests about the group's draft: the call's number and its payload.
fn sent(s: &State, want: WsRequestType) -> Vec<(u64, Value)> {
    let calls = s.session.sync.sent.iter().filter_map(|c| match c {
        Command::Call {
            call,
            kind,
            payload,
            ..
        } if *kind == want => Some((*call, payload.clone())),
        _ => None,
    });
    calls
        .filter(|(_, payload)| {
            payload["key"]
                .as_str()
                .is_some_and(|key| key.contains("crew/group-draft/shop-team"))
        })
        .collect()
}

/// Answer the last request of `kind`.
fn reply(s: &mut State, kind: WsRequestType, result: Result<Option<Value>, WsError>) {
    let (call, _) = sent(s, kind).pop().expect("a request on the wire");
    s.apply(Output::Reply { call, result });
}

fn failed() -> WsError {
    WsError {
        code: "internal".into(),
        message: "store down".into(),
        details: None,
    }
}

fn write(s: &mut State, words: &str) {
    s.crew_ui.rooms.group_mut(GROUP).draft.insert(words);
    s.group_draft_changed(GROUP);
}

fn draft(s: &State) -> &str {
    &s.crew_ui.rooms.group(GROUP).expect("the room").draft.text
}

/// Long enough for what was written to be saved.
fn pause(s: &mut State) {
    s.group_drafts_tick();
    s.now += DEBOUNCE + 0.1;
    s.group_drafts_tick();
}

/// What the store keeps of "Ask Mia about the grinder".
fn kept() -> Value {
    let mut s = open();
    s.group_drafts_tick();
    reply(&mut s, WsRequestType::StoreRead, Ok(None));
    write(&mut s, "Ask @");
    s.pick_group_mention(GROUP, "mia");
    write(&mut s, "about the grinder");
    pause(&mut s);
    let writes = sent(&s, WsRequestType::StoreWrite);
    assert_eq!(writes.len(), 1, "one write after the pause");
    assert!(
        s.crew_ui.rooms.unsaved(),
        "not saved before the store says so"
    );
    reply(&mut s, WsRequestType::StoreWrite, Ok(None));
    assert!(!s.crew_ui.rooms.unsaved());
    writes[0].1["value"].clone()
}

fn restarted(value: &Value) -> State {
    let mut s = open();
    s.group_drafts_tick();
    s.group_drafts_tick();
    assert_eq!(sent(&s, WsRequestType::StoreRead).len(), 1, "read once");
    reply(
        &mut s,
        WsRequestType::StoreRead,
        Ok(Some(json!({"revision": 3, "value": value}))),
    );
    s
}

#[test]
fn words_added_before_the_draft_is_read_go_under_it() {
    let value = kept();
    let mut s = open();
    s.group_words_add(GROUP, "My version");
    assert_eq!(draft(&s), "");
    s.group_drafts_tick();
    reply(
        &mut s,
        WsRequestType::StoreRead,
        Ok(Some(json!({"revision": 3, "value": value}))),
    );
    assert_eq!(draft(&s), "Ask Mia about the grinder\n\nMy version");
}

#[test]
fn a_draft_is_there_after_a_restart_with_the_names_in_it() {
    let s = restarted(&kept());
    assert_eq!(draft(&s), "Ask Mia about the grinder");
    let group = s.shown_group(GROUP).expect("the group");
    assert_eq!(
        s.group_message(&group),
        (
            "Ask @Mia about the grinder".to_owned(),
            vec!["mia".to_owned()]
        )
    );
}

/// Words of a card that the host refused wait in the box, or over it.
#[test]
fn what_an_ai_wrote_of_a_draft_is_still_known_after_a_restart() {
    for typed in ["", "Ask Raka"] {
        let mut s = open();
        s.group_drafts_tick();
        reply(&mut s, WsRequestType::StoreRead, Ok(None));
        write(&mut s, typed);
        s.give_press_back(GROUP, "@Raka Do the first one".into(), "Do the first one".into());
        pause(&mut s);
        let value = sent(&s, WsRequestType::StoreWrite).pop().expect("a write").1["value"].clone();
        let mut s = restarted(&value);
        s.add_words_back(GROUP);
        let room = s.crew_ui.rooms.group(GROUP).expect("the room");
        assert!(room.is_of_ai(&room.draft.text), "{typed:?}");
    }
}

#[test]
fn what_was_typed_before_the_saved_draft_came_stays() {
    let value = kept();
    let mut s = open();
    s.group_drafts_tick();
    write(&mut s, "New words");
    reply(
        &mut s,
        WsRequestType::StoreRead,
        Ok(Some(json!({"revision": 3, "value": value}))),
    );
    assert_eq!(draft(&s), "New words");
    pause(&mut s);
    assert_eq!(
        sent(&s, WsRequestType::StoreWrite).len(),
        1,
        "and is what is saved"
    );
}

#[test]
fn a_store_that_did_not_answer_is_asked_again_before_anything_is_written() {
    let mut s = open();
    s.group_drafts_tick();
    reply(&mut s, WsRequestType::StoreRead, Err(failed()));
    write(&mut s, "Words");
    pause(&mut s);
    assert!(
        sent(&s, WsRequestType::StoreWrite).is_empty(),
        "there may be a draft in there"
    );
    s.now += READ_RETRY;
    s.group_drafts_tick();
    assert_eq!(sent(&s, WsRequestType::StoreRead).len(), 2);
}

#[test]
fn a_write_that_failed_is_tried_again() {
    let mut s = open();
    s.group_drafts_tick();
    reply(&mut s, WsRequestType::StoreRead, Ok(None));
    write(&mut s, "Words");
    pause(&mut s);
    reply(&mut s, WsRequestType::StoreWrite, Err(failed()));
    pause(&mut s);
    assert_eq!(sent(&s, WsRequestType::StoreWrite).len(), 2);
}

#[test]
fn a_sent_message_and_a_deleted_group_leave_no_draft_behind() {
    let mut s = restarted(&kept());
    assert!(s.send_group_message(GROUP));
    answer(&mut s, "crew_group_send", Ok(json!({"entries": []})));
    pause(&mut s);
    assert_eq!(sent(&s, WsRequestType::StoreDelete).len(), 1);

    let mut s = restarted(&kept());
    s.forget_group_draft(GROUP);
    assert_eq!(sent(&s, WsRequestType::StoreDelete).len(), 1);
}

#[test]
fn somebody_who_left_is_a_name_in_the_words_and_is_not_asked() {
    let value = kept();
    let mut s = open();
    s.crew.groups[0].members.retain(|id| id != "mia");
    s.group_drafts_tick();
    reply(
        &mut s,
        WsRequestType::StoreRead,
        Ok(Some(json!({"revision": 3, "value": value}))),
    );
    assert_eq!(draft(&s), "Ask Mia about the grinder");
    let group = s.shown_group(GROUP).expect("the group");
    assert_eq!(s.group_message(&group).1, Vec::<String>::new());
}

#[test]
fn a_name_that_does_not_fit_the_words_is_dropped() {
    let value = model::persistence::stored(json!(
        r#"{"text":"Hé Mia","names":[[0,2,"nina"],[4,7,"mia"],[5,99,"raka"],[9,1,"bima"]]}"#
    ));
    let s = restarted(&value);
    assert_eq!(draft(&s), "Hé Mia");
    let pills: Vec<_> = s
        .crew_ui
        .rooms
        .group(GROUP)
        .expect("the room")
        .draft
        .pills()
        .map(|(at, id)| (at, id.to_owned()))
        .collect();
    assert_eq!(pills, [(4..7, "mia".to_owned())]);
}

#[test]
fn words_that_are_offered_are_there_after_a_restart() {
    let mut s = open();
    s.group_drafts_tick();
    reply(&mut s, WsRequestType::StoreRead, Ok(None));
    write(&mut s, "Something else");
    let offered = "@Mia ask about the grinder".to_owned();
    s.crew_ui.rooms.group_mut(GROUP).back = Some(offered.clone());
    pause(&mut s);
    let value = sent(&s, WsRequestType::StoreWrite)[0].1["value"].clone();

    let s = restarted(&value);
    assert_eq!(draft(&s), "Something else");
    let room = s.crew_ui.rooms.group(GROUP).expect("the room");
    assert_eq!(room.back.as_ref(), Some(&offered));
}

/// Take back the last message of the group while the store does not answer, and hear that it is
/// gone.
#[test]
fn words_that_come_back_before_the_draft_is_read_leave_the_draft_alone() {
    let value = kept();
    for with_offer in [false, true] {
        let mut s = asking();
        s.group_drafts_tick();
        reply(&mut s, WsRequestType::StoreRead, Err(failed()));
        s.press_last_message(GROUP, &LastMessage::TakeBack);
        let gone = json!({"takenBack": true, "readBy": []});
        answer(&mut s, "crew_message_take_back", Ok(gone));
        assert_eq!(draft(&s), "", "there may be a draft in the store");
        let mut value = value.clone();
        let mut offered = ORDER.to_owned();
        if with_offer {
            let was = json!({"text": "Ask", "names": [], "back": "Count the bags"});
            value = model::persistence::stored(json!(was.to_string()));
            offered = format!("Count the bags\n{ORDER}");
        }
        s.now += READ_RETRY;
        s.group_drafts_tick();
        reply(
            &mut s,
            WsRequestType::StoreRead,
            Ok(Some(json!({"revision": 3, "value": value}))),
        );
        let saved = if with_offer {
            "Ask"
        } else {
            "Ask Mia about the grinder"
        };
        assert_eq!(draft(&s), saved);
        let room = s.crew_ui.rooms.group(GROUP).expect("the room");
        assert_eq!(room.back.as_ref(), Some(&offered));
    }
}

/// Where the draft was saved and where the message was asked back, among what went out.
fn saved_and_asked(s: &State) -> (Option<usize>, Option<usize>) {
    let is_command = |c: &Command| matches!(c, Command::RawCall { kind, .. } if kind == "crew_message_take_back");
    let is_save = |c: &Command| {
        matches!(
            c,
            Command::Call {
                kind: WsRequestType::StoreWrite,
                ..
            }
        )
    };
    let all = &s.session.sync.sent;
    (
        all.iter().position(is_save),
        all.iter().position(is_command),
    )
}

#[test]
fn a_message_is_asked_back_once_its_words_can_be_saved() {
    let mut s = asking();
    s.group_drafts_tick();
    s.press_last_message(GROUP, &LastMessage::TakeBack);
    s.press_last_message(GROUP, &LastMessage::TakeBack);
    assert_eq!(saved_and_asked(&s), (None, None), "the draft is not read");
    reply(
        &mut s,
        WsRequestType::StoreRead,
        Ok(Some(json!({"revision": 3, "value": kept()}))),
    );
    let (saved, asked) = saved_and_asked(&s);
    assert!(saved.expect("a save") < asked.expect("the command"));
    let value = sent(&s, WsRequestType::StoreWrite)[0].1["value"].to_string();
    assert!(value.contains("green beans") && value.contains("grinder"));
}

#[test]
fn a_press_that_waited_for_the_draft_does_not_outlive_its_link() {
    let mut s = asking();
    s.group_drafts_tick();
    s.press_last_message(GROUP, &LastMessage::TakeBack);
    let mut closed = failed();
    closed.code = crate::sync::CLOSED.into();
    reply(&mut s, WsRequestType::StoreRead, Err(closed));
    page(&mut s, true);
    s.now += READ_RETRY;
    s.group_drafts_tick();
    reply(&mut s, WsRequestType::StoreRead, Ok(None));
    assert_eq!(saved_and_asked(&s).1, None);
    assert_eq!(s.toasts.visible().len(), 1, "it says that it did not happen");
}

/// What the store has of `asking` with "Ask Raka" in the field, once "Take it back" was pressed.
fn asked_back() -> Value {
    let mut s = asking();
    s.group_drafts_tick();
    reply(&mut s, WsRequestType::StoreRead, Ok(None));
    write(&mut s, "Ask Raka");
    s.session.sync.sent.clear();
    s.press_last_message(GROUP, &LastMessage::TakeBack);
    let (saved, asked) = saved_and_asked(&s);
    assert!(
        saved.expect("a save") < asked.expect("the command"),
        "the host forgets the words with the message"
    );
    assert!(s.crew_ui.rooms.unsaved(), "nobody said that they are saved");
    let value = sent(&s, WsRequestType::StoreWrite)[0].1["value"].clone();
    reply(&mut s, WsRequestType::StoreWrite, Ok(None));
    assert!(!s.crew_ui.rooms.unsaved());
    value
}

/// The app starts again with `value` in the store, on the group as `scene` has it.
fn started(mut s: State, value: &Value, page_first: bool) -> State {
    s.crew_ui.rooms.group_mut(GROUP).fresh = page_first;
    s.group_drafts_tick();
    reply(
        &mut s,
        WsRequestType::StoreRead,
        Ok(Some(json!({"revision": 3, "value": value}))),
    );
    s
}

fn offered(s: &State) -> Option<&str> {
    let room = s.crew_ui.rooms.group(GROUP).expect("the room");
    room.back.as_deref()
}

/// The conversation is read, with or without the message.
fn page(s: &mut State, with_it: bool) {
    let mut entries = Vec::new();
    if with_it {
        entries.push(json!({"kind": "message", "id": "m9", "seq": 40, "rev": 40, "at": 2, "text": ORDER, "mentions": ["bima"]}));
    }
    let page = json!({"groupId": GROUP, "entries": entries, "hasMore": false, "canTakeBack": true});
    s.crew_room_watched("group:shop-team", &page, false);
}

#[test]
fn the_words_of_a_message_that_left_while_the_app_was_closed_are_offered() {
    let value = asked_back();
    let s = started(open(), &value, true);
    assert_eq!(draft(&s), "Ask Raka");
    assert_eq!(offered(&s), Some(ORDER));

    // The draft can also be read before the conversation is.
    let mut s = started(open(), &value, false);
    assert_eq!(offered(&s), None, "nobody knows yet");
    page(&mut s, false);
    assert_eq!(offered(&s), Some(ORDER));
    page(&mut s, false);
    assert_eq!(offered(&s), Some(ORDER), "once");
}

#[test]
fn the_words_of_a_message_that_stayed_are_not_offered() {
    let value = asked_back();
    let mut s = started(asking(), &value, true);
    assert_eq!((draft(&s), offered(&s)), ("Ask Raka", None));
    pause(&mut s);
    let writes = sent(&s, WsRequestType::StoreWrite);
    let saved = writes.last().expect("the draft alone").1["value"].to_string();
    assert!(!saved.contains("green beans"), "not kept either");

    let mut s = started(asking(), &value, false);
    page(&mut s, true);
    assert_eq!((draft(&s), offered(&s)), ("Ask Raka", None));
    assert!(s.toasts.visible().is_empty(), "nothing happened to it");
}

#[test]
fn a_message_that_was_taken_back_when_the_app_ended_asks_for_its_files() {
    for (taking, asks) in [
        (json!(["m1", "Look at these", true]), true),
        (json!(["m1", "Look at this", false]), false),
        // From an app that did not save whether it had any.
        (json!(["m1", "Look at this"]), false),
    ] {
        let was = json!({"text": "", "names": [], "taking": taking});
        let s = restarted(&model::persistence::stored(json!(was.to_string())));
        let room = s.crew_ui.rooms.group(GROUP).expect("the room");
        assert_eq!(room.back.as_deref(), taking[1].as_str());
        assert_eq!(room.note.is_some(), asks);
    }
}

#[test]
fn a_draft_typed_right_before_the_app_quits_is_saved_and_waited_for() {
    let mut s = open();
    s.group_drafts_tick();
    reply(&mut s, WsRequestType::StoreRead, Ok(None));
    write(&mut s, "Ask about the grinder");
    s.flush_saves();
    let writes = sent(&s, WsRequestType::StoreWrite);
    assert_eq!(writes.len(), 1, "without the pause of a draft");
    assert!(writes[0].1["value"].to_string().contains("Ask about the grinder"));
    assert!(s.saves_out() > 0, "the store has not answered");
    reply(&mut s, WsRequestType::StoreWrite, Ok(None));
    assert!(!s.crew_ui.rooms.unsaved());
    s.flush_saves();
    assert_eq!(sent(&s, WsRequestType::StoreWrite).len(), 1, "it is saved once");
}

#[test]
fn a_draft_typed_before_its_saved_copy_was_read_is_saved_once_it_is() {
    let mut s = open();
    s.group_drafts_tick();
    write(&mut s, "early");
    s.flush_saves();
    assert!(sent(&s, WsRequestType::StoreWrite).is_empty(), "the saved copy is unknown");
    assert!(s.saves_out() > 0);
    reply(&mut s, WsRequestType::StoreRead, Ok(None));
    s.continue_saves(s.now);
    assert_eq!(sent(&s, WsRequestType::StoreWrite).len(), 1, "without a pause of its own");
}

#[test]
fn which_message_a_draft_answers_is_there_after_a_restart_also_without_words() {
    for words in ["Nine is better.", ""] {
        let mut s = open();
        s.group_drafts_tick();
        reply(&mut s, WsRequestType::StoreRead, Ok(None));
        write(&mut s, words);
        let quote = Reply::to("Raka", "The post is ready.").expect("a quote");
        let to = ToOne { member: "raka".into(), quote };
        s.crew_ui.rooms.group_mut(GROUP).reply = Some(to.clone());
        pause(&mut s);
        let value = sent(&s, WsRequestType::StoreWrite)[0].1["value"].clone();
        let s = restarted(&value);
        assert_eq!(s.crew_ui.rooms.group(GROUP).expect("the room").reply, Some(to));
        assert_eq!(draft(&s), words);
    }
}

#[test]
fn a_message_that_was_to_begin_a_topic_still_does_after_a_restart() {
    let mut s = open();
    s.group_drafts_tick();
    reply(&mut s, WsRequestType::StoreRead, Ok(None));
    s.crew_ui.rooms.group_mut(GROUP).new_topic = true;
    write(&mut s, "What did the rain cost us?");
    pause(&mut s);
    let value = sent(&s, WsRequestType::StoreWrite)[0].1["value"].clone();
    let s = restarted(&value);
    assert!(s.crew_ui.rooms.group(GROUP).expect("the room").new_topic);
    assert!(!restarted(&kept()).crew_ui.rooms.group(GROUP).expect("the room").new_topic, "and no other one");
}

/// The message that began a topic is back in the box, or offered over other words, and it still begins
/// one: at once, after a restart, and not when it is left out.
#[test]
fn a_message_that_is_taken_back_takes_its_topic_along() {
    let next = |s: &State| s.crew_ui.rooms.group(GROUP).expect("the room").new_topic;
    for typed in ["", "Ask Raka"] {
        let mut s = asking();
        s.group_drafts_tick();
        reply(&mut s, WsRequestType::StoreRead, Ok(None));
        write(&mut s, typed);
        let last = json!({"kind": "message", "id": "m9", "seq": 40, "rev": 41, "at": 2, "text": ORDER, "mentions": ["bima"], "newTopic": true});
        s.crew_room_watched("group:shop-team", &json!({"groupId": GROUP, "entries": [last]}), true);
        let topic = |s: &State| s.crew_ui.rooms.group(GROUP).expect("the room").room.messages().iter().find(|message| message.new_topic).map(|message| message.id.clone());
        assert_eq!(topic(&s).as_deref(), Some("m9"));
        s.press_last_message(GROUP, &LastMessage::TakeBack);
        s.take_back_answered(GROUP, "m9", Ok(Some(json!({"takenBack": true}))));
        assert_eq!(topic(&s), None, "the line went with it");
        assert_eq!(next(&s), typed.is_empty(), "words that are only offered begin nothing yet");
        if typed.is_empty() {
            continue;
        }
        reply(&mut s, WsRequestType::StoreWrite, Ok(None));
        pause(&mut s);
        let value = sent(&s, WsRequestType::StoreWrite).pop().expect("a write").1["value"].clone();
        for mut s in [s, restarted(&value)] {
            s.add_words_back(GROUP);
            assert!(next(&s) && draft(&s).starts_with(typed) && draft(&s).contains("order 20 kg"));
        }
    }
}
