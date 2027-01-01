use rune::{Runtime, TextEdit};
use serde_json::json;

use crate::composer::Host;
use crate::crew_rooms_tests::update;
use crate::crew_routines_tests::{answer, calls};
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{crew, State};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const GROUP: &str = "shop-team";
const CHAT: &str = "crew-mia";
const STOP: &str = "crew_turn_stop";
const TAKE_BACK: &str = "crew_message_take_back";
const SEND: &str = "crew_group_send";
const ORDER: &str = "Bima order 20 kg of green beans for Tuesday.";
const BUTTON: &str = "crew-group-stop-all";

fn scene(scene: fn(&mut State)) -> State {
    let mut s = State::default();
    scene(&mut s);
    s.session.sync.sent.clear();
    if s.crew_ui.rooms.group(GROUP).is_some() {
        // The store was asked for a saved draft and has none.
        let saved = &mut s.crew_ui.rooms.group_mut(GROUP).saved;
        saved.key = Some("crew/group-draft/shop-team".into());
        saved.stored = Some(String::new());
    }
    // The field takes words once there is a host.
    s.session.host = Some(crate::host::Host::quiet());
    s
}

fn drawn(of: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    runtime_with(scene(of), size)
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(words)))
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements()
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element keyed {key}"))
        .rect
}

fn write(s: &mut State, words: &str) {
    let host = Host::Chat(CHAT.into());
    s.draft_mut(&host).edit = TextEdit::new(words).rich();
    s.composer_send(&host);
}

fn waiting(s: &State) -> usize {
    s.session
        .chat
        .acp
        .prompt_queues
        .get(CHAT)
        .map_or(0, Vec::len)
}

#[test]
fn a_teammates_box_says_what_their_chat_does_with_the_words() {
    let cases: [(fn(&mut State), &str); 3] = [
        (crew::simple_scene, "Goes to Mia"),
        (crew::working_scene, "Mia is working. What you send waits."),
        (
            crew::stopped_scene,
            "Mia's chat was closed. Write to go on.",
        ),
    ];
    for (of, words) in cases {
        assert!(says(&drawn(of, DESKTOP), words), "{words}");
        assert!(says(&drawn(of, PHONE), words), "{words} on a phone");
    }
}

#[test]
fn a_closed_chat_is_one_quiet_line_and_a_failed_one_offers_to_try_again() {
    let rt = drawn(crew::stopped_scene, DESKTOP);
    assert!(!present(&rt, "chat-stopped-crew-mia") && !present(&rt, "chat-error-crew-mia"));
    let rt = drawn(crew::stopped_failed_scene, DESKTOP);
    assert!(says(&rt, "Mia's chat didn't open.") && says(&rt, "Try again"));
    assert!(!says(&rt, "AcpTransportError") && !says(&rt, "Resume"));
    // The panel says what happened, and the line under the box only who gets the words.
    for of in [crew::stopped_failed_scene, crew::stopped_signed_out_scene, crew::stopped_model_gone_scene, crew::stopped_details_scene] {
        for size in [DESKTOP, PHONE] {
            let rt = drawn(of, size);
            assert!(says(&rt, "Goes to Mia") && !says(&rt, "was closed"), "{size:?}");
        }
    }
}

#[test]
fn a_message_opens_a_chat_that_failed_and_waits_for_it() {
    let mut s = scene(crew::stopped_failed_scene);
    write(&mut s, "Are you there?");
    assert!(s.chat_reopening(CHAT));
    assert_eq!(waiting(&s), 1, "the words are kept until the chat is open");
    assert!(
        !present(&runtime_with(s, DESKTOP), "chat-error-crew-mia"),
        "the old failure is over"
    );
}

#[test]
fn nothing_opens_a_chat_when_nothing_is_written() {
    let mut s = scene(crew::stopped_failed_scene);
    write(&mut s, "  ");
    assert!(!s.chat_reopening(CHAT));
    assert_eq!(waiting(&s), 0);
}

#[test]
fn what_waits_for_a_busy_teammate_can_be_taken_back() {
    let rt = drawn(crew::member_queued_scene, DESKTOP);
    assert!(says(&rt, "2 waiting") && says(&rt, "the grinder arrived in one piece"));
    assert!(rt
        .elements()
        .iter()
        .any(|e| e.label.as_deref() == Some("Take back")));
}

#[test]
fn on_a_phone_send_now_is_an_icon_and_leaves_room_for_what_waits() {
    const NOW: &str = "composer-chat-crew-mia-queue-steer-0";
    let named = |rt: &Runtime<State>| {
        let found = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(NOW) && !e.exiting);
        found.expect("Send now").label.unwrap_or_default()
    };
    let mut rt = drawn(crew::member_queued_scene, (360.0, 740.0));
    // A phone shows only how many wait until it is pressed.
    tap(&mut rt, "composer-chat-crew-mia-queue-toggle");
    assert!(!says(&rt, "Send now"));
    assert_eq!(named(&rt), "Send now: And ask Pak Budi whether the grinder arrived in one piece.");
    let [x, _, w, h] = rect(&rt, NOW);
    assert!(w <= 44.5 && h >= 44.0 && x + w <= 360.0, "{x} + {w}, {h} high");
    let waits = rt.elements().into_iter().find(|e| e.text.as_deref().is_some_and(|text| text.contains("grinder")));
    let waits = waits.expect("the message").rect;
    assert!(waits[2] > 110.0 && waits[0] + waits[2] <= x, "{waits:?}");
    assert!(says(&drawn(crew::member_queued_scene, DESKTOP), "Send now"));
}

#[test]
fn a_teammates_box_has_no_ai_and_no_connectors() {
    for size in [DESKTOP, PHONE] {
        let rt = drawn(crew::simple_scene, size);
        for part in ["agent", "mode", "connectors"] {
            assert!(
                !present(&rt, &format!("composer-chat-crew-mia-{part}")),
                "{part}"
            );
        }
    }
}

#[test]
fn a_group_and_a_teammate_have_the_same_box_in_the_same_place() {
    for size in [PHONE, DESKTOP] {
        let mia = rect(
            &drawn(crew::simple_scene, size),
            "composer-chat-crew-mia-tray",
        );
        let shop = rect(&drawn(crew::group_empty_scene, size), "crew-group-composer");
        let (mia_ends, shop_ends) = (mia[1] + mia[3], shop[1] + shop[3]);
        assert!(
            (mia_ends - shop_ends).abs() < 1.0,
            "{size:?}: they end at {mia_ends} and {shop_ends}"
        );
        assert!(
            (mia[3] - shop[3]).abs() < 1.5,
            "{size:?}: as tall as each other: {mia:?} {shop:?}"
        );
    }
    let wide = rect(
        &drawn(crew::simple_scene, DESKTOP),
        "composer-chat-crew-mia-tray",
    );
    assert!(
        (wide[2] - 680.0).abs() < 1.5,
        "as wide as her words: {wide:?}"
    );
}

#[test]
fn a_groups_line_follows_the_draft() {
    let mut rt = drawn(crew::group_empty_scene, DESKTOP);
    assert!(says(&rt, "Everyone reads it, and whoever it fits answers"));
    for (who, words) in [("raka", "Goes to Raka"), ("mia", "Goes to Raka and Mia")] {
        rt.update_if(|s, _| {
            s.crew_ui.rooms.group_mut(GROUP).draft.insert("@");
            s.pick_group_mention(GROUP, who);
            true
        });
        rt.frame(0.1);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.text.as_deref() == Some(words)),
            "{words}"
        );
    }
    assert!(!says(&rt, "Everyone reads it, and whoever it fits answers"));
}

/// The host lets go who only hears a message while they are paused.
#[test]
fn a_groups_line_says_who_answers_while_the_crew_or_one_of_it_is_paused() {
    for size in [DESKTOP, PHONE] {
        let line = |pause: fn(&mut State), long: &str, short: &str| {
            let mut s = scene(crew::group_empty_scene);
            pause(&mut s);
            let rt = runtime_with(s, size);
            // A phone has the long words where they fit.
            assert!(says(&rt, long) || size == PHONE && says(&rt, short), "{size:?}: {long}");
        };
        let all = |s: &mut State| s.crew.paused_until = Some(crate::ids::now_ms() as u64 + 3_600_000);
        line(all, "Only the lead answers while your crew is paused", "Paused, only the lead answers");
        let raka = |s: &mut State| s.crew.members.iter_mut().find(|m| m.id == "raka").expect("Raka").paused = true;
        line(raka, "Everyone reads it, and whoever it fits answers. Raka reads it later.", "Raka reads it later");
    }
}

/// Raka is named in the group while these of Raka's chats work.
fn at_work(one_at_a_time: Option<bool>, chats: &[&str]) -> State {
    let mut s = scene(crew::group_empty_scene);
    let mut view = json!({"members": s.crew.members, "groups": s.crew.groups});
    for member in view["members"].as_array_mut().expect("members") {
        if member["id"] == "raka" {
            if let Some(one) = one_at_a_time {
                member["oneAtATime"] = json!(one);
            }
            member["chats"] = json!([
                {"chatId": "launch-raka", "place": {"kind": "group", "id": "launch"}, "ended": false},
                {"chatId": "asked-raka", "place": {"kind": "teammates"}, "ended": false},
            ]);
        }
    }
    s.crew.apply_watch(view).expect("a crew view");
    for chat in chats {
        let session = json!({"id": chat, "agentId": "assistant", "status": "active", "title": null, "activeTurn": true, "openTurnId": "turn-1"});
        let session = serde_json::from_value(session).expect("a session");
        s.session.chat.acp.sessions.insert((*chat).into(), session);
    }
    s.crew_ui.rooms.group_mut(GROUP).draft.insert("@");
    s.pick_group_mention(GROUP, "raka");
    s
}

fn named_while_at_work(one_at_a_time: Option<bool>, chats: &[&str]) -> String {
    let rt = runtime_with(at_work(one_at_a_time, chats), DESKTOP);
    let line = rt.elements().into_iter().filter_map(|e| e.text).find(|text| text.starts_with("Goes to"));
    line.expect("the line under the words")
}

/// How high the box is and what its line says, which is all there to read.
fn line_of_box(s: State, size: (f32, f32), tray: &str, line: &str) -> (f32, String) {
    let mut rt = runtime_with(s, size);
    rt.settle_all();
    rt.frame(0.1);
    let path = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(line)).expect("the line").path;
    let words = rt.elements().into_iter().find(|e| !e.exiting && e.path.starts_with(&path) && e.role == "status").expect("its words");
    let (said, room) = (words.text.unwrap_or_default(), words.rect[2]);
    let needs = rune::text::advance(&said, ui::type_::TEXT_TOUCH);
    assert!(needs <= room + 0.5, "{size:?}: {said:?} needs {needs} and has {room}");
    (rect(&rt, tray)[3], said)
}

/// The line had two rows at 320 px while Mia worked and one after that, so the box and the whole talk
/// over it moved when a turn ended.
#[test]
fn a_phones_box_is_as_high_whatever_the_teammates_do() {
    let chats: [fn(&mut State); 4] = [crew::simple_scene, crew::working_scene, crew::approval_chat_scene, crew::stopped_scene];
    for size in [PHONE, (320.0, 640.0)] {
        for name in ["Mia", "Maximiliana"] {
            let boxes: Vec<_> = chats
                .iter()
                .map(|of| {
                    let mut s = scene(*of);
                    s.crew.members.iter_mut().find(|m| m.name == "Mia").expect("Mia").name = name.to_owned();
                    line_of_box(s, size, "composer-chat-crew-mia-tray", "crew-member-goes-to")
                })
                .collect();
            assert!(boxes.iter().all(|(high, _)| (high - boxes[0].0).abs() < 0.1), "{size:?}: {boxes:?}");
        }
        let of = |s: State| line_of_box(s, size, "crew-group-composer", "crew-group-foot");
        // Nothing is written in these.
        let empty = [crew::group_empty_scene, crew::group_take_back_scene, crew::group_read_already_scene].map(|of_group| of(scene(of_group)));
        assert!(empty.iter().all(|(high, _)| (high - empty[0].0).abs() < 0.1), "{size:?}: {empty:?}");
        let named = [of(at_work(Some(false), &[])), of(at_work(Some(false), &["launch-raka", "asked-raka"]))];
        assert!((named[0].0 - named[1].0).abs() < 0.1 && named[0].1 != named[1].1, "{size:?}: {named:?}");
    }
}

#[test]
fn a_message_waits_only_for_who_takes_no_more_work() {
    let waits = "Goes to Raka. Raka is busy and gets to it after that.";
    assert_eq!(named_while_at_work(Some(false), &["crew-raka"]), "Goes to Raka", "the own chat holds nothing up");
    assert_eq!(named_while_at_work(Some(false), &["crew-raka", "launch-raka"]), "Goes to Raka");
    assert_eq!(named_while_at_work(Some(false), &["launch-raka", "asked-raka"]), waits);
    assert_eq!(named_while_at_work(Some(true), &[]), "Goes to Raka");
    assert_eq!(named_while_at_work(Some(true), &["crew-raka"]), waits);
    // An older host runs one turn of a teammate at a time.
    assert_eq!(named_while_at_work(None, &[]), "Goes to Raka");
    assert_eq!(named_while_at_work(None, &["crew-raka"]), waits);
    assert_eq!(named_while_at_work(None, &["launch-raka"]), waits);
}

#[test]
fn a_file_for_a_group_is_answered_in_words_until_the_draft_changes() {
    let mut rt = drawn(crew::group_empty_scene, DESKTOP);
    let only = model::crew_box_words::ONLY_WORDS;
    assert!(!says(&rt, only));
    tap_settled(&mut rt, "crew-group-add");
    tap_settled(&mut rt, "crew-group-box-shop-team-add-menu-item0");
    assert!(says(&rt, only));
    tap(&mut rt, "crew-group-field");
    rt.key(rune::KeyEvent {
        key: rune::Key::Text("Hi".into()),
        mods: rune::Mods::default(),
    });
    rt.frame(0.1);
    assert!(!says(&rt, only));
}

fn draft(s: &State) -> &str {
    &s.crew_ui.rooms.group(GROUP).expect("the room").draft.text
}

fn is_in_group(s: &State) -> bool {
    let room = &s.crew_ui.rooms.group(GROUP).expect("the room").room;
    room.message("m9").is_some() || room.turn("t9-bima").is_some()
}

fn gone() -> serde_json::Value {
    json!({"takenBack": true, "readBy": []})
}

/// What the host tells every device once a message is taken back.
fn hear_it_is_gone(s: &mut State) {
    let turn = json!({"kind": "turn", "id": "t9-bima", "seq": 41, "rev": 50, "requestId": "m9", "memberId": "bima",
        "memberName": "Bima", "cause": "message", "state": "stopped", "createdAt": 1, "finishedAt": 2});
    let delta = json!({"groupId": GROUP, "entries": [turn], "removed": ["m9", "t9-bima"]});
    s.crew_room_watched("group:shop-team", &delta, true);
}

/// The conversation as it is read again, with or without the last message.
fn read_again(s: &mut State, with_it: bool) {
    let mut entries = vec![
        json!({"kind": "message", "id": "m1", "seq": 1, "rev": 1, "at": 1, "text": "Hi", "mentions": []}),
    ];
    if with_it {
        entries.push(json!({"kind": "message", "id": "m9", "seq": 40, "rev": 40, "at": 2, "text": "@Bima order 20 kg of green beans for Tuesday.", "mentions": ["bima"]}));
        entries.push(json!({"kind": "turn", "id": "t9-bima", "seq": 41, "rev": 41, "requestId": "m9", "memberId": "bima",
            "memberName": "Bima", "cause": "message", "state": "queued", "createdAt": 2}));
    }
    let page = json!({"groupId": GROUP, "entries": entries, "hasMore": false, "canTakeBack": true});
    s.crew_room_watched("group:shop-team", &page, false);
}

#[test]
fn a_message_nobody_has_read_leaves_the_group_and_is_back_in_the_box() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(crew::group_take_back_scene, size);
        assert!(says(&rt, "Take it back"));
        tap(&mut rt, BUTTON);
        tap(&mut rt, BUTTON);
        let asked = calls(&rt.state, TAKE_BACK);
        assert_eq!(asked.len(), 1, "a second press asks nothing new");
        assert_eq!(asked[0].1, json!({"groupId": GROUP, "messageId": "m9"}));
        assert!(calls(&rt.state, STOP).is_empty());
        assert_eq!(draft(&rt.state), "", "not before the host has said so");

        update(&mut rt, |s| answer(s, TAKE_BACK, Ok(gone())));
        assert_eq!(draft(&rt.state), ORDER);
        assert!(!is_in_group(&rt.state));
        assert!(!says(&rt, "Take it back"), "nothing is left to take back");
        update(&mut rt, hear_it_is_gone);
        assert!(!is_in_group(&rt.state));
        assert_eq!(draft(&rt.state), ORDER, "once");
    }
}

#[test]
fn a_message_that_was_read_stays_and_says_who_has_it() {
    let mut rt = drawn(crew::group_take_back_scene, DESKTOP);
    tap(&mut rt, BUTTON);
    let read = json!({"takenBack": false, "readBy": [{"memberId": "bima", "memberName": "Bima"}]});
    update(&mut rt, |s| answer(s, TAKE_BACK, Ok(read)));
    assert!(says(
        &rt,
        "Bima has read it already. It stays in the group."
    ));
    assert!(says(&rt, "Stop and edit") && !says(&rt, "Take it back"));
    assert!(is_in_group(&rt.state));
    assert_eq!(draft(&rt.state), "");

    tap(&mut rt, BUTTON);
    assert_eq!(calls(&rt.state, STOP)[0].1, json!({"requestId": "m9"}));
    update(&mut rt, |s| answer(s, STOP, Ok(json!({"stopped": 1}))));
    assert_eq!(draft(&rt.state), ORDER);
    assert!(is_in_group(&rt.state), "it stays, as the line said");
}

#[test]
fn an_older_computer_stops_the_work_and_says_that_the_message_stays() {
    for size in [DESKTOP, PHONE] {
        let mut s = scene(crew::group_take_back_scene);
        s.crew_ui.rooms.group_mut(GROUP).room.can_take_back = false;
        let mut rt = runtime_with(s, size);
        assert!(says(&rt, "Stop and edit") && says(&rt, "It stays in the group."));
        assert!(!says(&rt, "Take it back"));
        tap(&mut rt, BUTTON);
        assert!(calls(&rt.state, TAKE_BACK).is_empty());
        update(&mut rt, |s| answer(s, STOP, Ok(json!({"stopped": 1}))));
        assert_eq!(draft(&rt.state), ORDER);
        assert!(is_in_group(&rt.state));
    }
}

#[test]
fn another_device_took_it_back() {
    let mut s = scene(crew::group_take_back_scene);
    hear_it_is_gone(&mut s);
    assert!(!is_in_group(&s));
    assert_eq!(draft(&s), "", "the words are where somebody asked for them");
}

#[test]
fn an_answer_that_was_lost_is_read_from_the_conversation() {
    let lost = || {
        let mut rt = drawn(crew::group_take_back_scene, DESKTOP);
        tap(&mut rt, BUTTON);
        update(&mut rt, |s| {
            answer(s, TAKE_BACK, Err((crate::sync::CLOSED, "")))
        });
        assert_eq!(draft(&rt.state), "", "nobody knows yet");
        rt
    };
    let mut rt = lost();
    update(&mut rt, |s| read_again(s, false));
    assert_eq!(draft(&rt.state), ORDER, "the computer did it");

    let mut rt = lost();
    update(&mut rt, |s| read_again(s, true));
    assert_eq!(draft(&rt.state), "");
    assert!(rt
        .state
        .toasts
        .visible()
        .iter()
        .any(|t| t.title == "Could not take it back"));
    tap(&mut rt, BUTTON);
    let asked = calls(&rt.state, TAKE_BACK);
    assert_eq!(asked[0].2, asked[1].2, "the same command again");
}

/// The first send was never answered, so its command may still be known to the host, which would
/// take the same words for the message that is gone.
#[test]
fn the_same_words_again_are_a_new_message() {
    let mut s = scene(crew::group_empty_scene);
    s.crew_ui
        .rooms
        .group_mut(GROUP)
        .draft
        .insert("Order the beans");
    assert!(s.send_group_message(GROUP));
    answer(&mut s, SEND, Err((crate::sync::CLOSED, "")));
    let message = json!({"kind": "message", "id": "m9", "seq": 40, "rev": 40, "at": 2, "text": "Order the beans", "mentions": []});
    s.crew_room_watched(
        "group:shop-team",
        &json!({"groupId": GROUP, "entries": [message]}),
        true,
    );
    s.crew_room_watched(
        "group:shop-team",
        &json!({"groupId": GROUP, "entries": [], "removed": ["m9"]}),
        true,
    );

    assert!(s.send_group_message(GROUP));
    let sent = calls(&s, SEND);
    assert_ne!(sent[0].2, sent[1].2);
}

#[test]
fn a_message_that_was_taken_back_before_its_answer_came_stays_in_the_field() {
    let mut s = scene(crew::group_empty_scene);
    s.crew_ui
        .rooms
        .group_mut(GROUP)
        .draft
        .insert("Order the beans");
    assert!(s.send_group_message(GROUP));
    answer(&mut s, SEND, Err((crate::sync::CLOSED, "")));
    // It was posted, and gone before this device was back.
    assert!(s.send_group_message(GROUP));
    answer(&mut s, SEND, Ok(json!({"entries": []})));
    assert_eq!(draft(&s), "Order the beans");
    assert!(says(
        &runtime_with(s, DESKTOP),
        "This was taken back on another device."
    ));
}

/// The answer to the second try can come before the conversation is read again.
#[test]
fn a_message_that_is_not_read_yet_was_not_taken_back() {
    let mut s = scene(crew::group_empty_scene);
    s.crew_ui
        .rooms
        .group_mut(GROUP)
        .draft
        .insert("Order the beans");
    assert!(s.send_group_message(GROUP));
    answer(&mut s, SEND, Err((crate::sync::CLOSED, "")));
    s.crew_ui.rooms.relink();
    assert!(s.send_group_message(GROUP));
    let message = json!({"kind": "message", "id": "m9", "seq": 40, "rev": 40, "at": 2, "text": "Order the beans", "mentions": []});
    answer(&mut s, SEND, Ok(json!({"entries": [message]})));
    assert_eq!(draft(&s), "");
    assert!(!says(&runtime_with(s, DESKTOP), "This was taken back"));
}

#[test]
fn words_that_come_back_over_others_are_offered() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(crew::group_take_back_scene, size);
        tap(&mut rt, BUTTON);
        update(&mut rt, |s| {
            s.crew_ui
                .rooms
                .group_mut(GROUP)
                .draft
                .insert("Something else");
        });
        update(&mut rt, |s| answer(s, TAKE_BACK, Ok(gone())));
        assert_eq!(draft(&rt.state), "Something else");
        assert!(says(&rt, "order 20 kg of green beans"));

        tap(&mut rt, "crew-group-back-add");
        assert_eq!(draft(&rt.state), format!("Something else\n{ORDER}"));
        let group = rt.state.shown_group(GROUP).expect("the group");
        assert_eq!(
            rt.state.group_message(&group).1,
            ["bima"],
            "the name is a name again"
        );
        assert!(!present(&rt, "crew-group-offered"));
    }
}

#[test]
fn offered_words_can_be_left_out() {
    let mut rt = drawn(crew::group_words_back_scene, PHONE);
    assert!(present(&rt, "crew-group-offered"));
    tap(&mut rt, "crew-group-back-leave");
    assert!(!present(&rt, "crew-group-offered"));
    assert_eq!(
        draft(&rt.state),
        "Can somebody count the bags on the shelf?"
    );
}

#[test]
fn a_failure_keeps_what_the_computer_said_under_details() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(crew::stopped_failed_scene, size);
        assert!(says(
            &rt,
            "Everything you two wrote is still here. Try again."
        ));
        assert!(!says(&rt, "AcpTransportError"), "plain words first");
        tap(&mut rt, "chat-error-crew-mia-details");
        assert!(says(&rt, "AcpTransportError: Resource not found"));
    }
    let rt = drawn(crew::stopped_details_scene, DESKTOP);
    assert!(says(&rt, "AcpTransportError") && says(&rt, "Code -32002"));
}

#[test]
fn somebody_who_is_not_signed_in_gets_the_way_to_the_sign_in() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(crew::stopped_signed_out_scene, size);
        assert!(says(
            &rt,
            "Mia's AI is not signed in. Sign in, then try again."
        ));
        assert!(says(&rt, "Try again"), "for when that is done");
        tap(&mut rt, "chat-error-crew-mia-fix");
        assert_eq!(
            rt.state.settings_ui.page,
            Some(crate::settings_accounts::PAGE)
        );
    }
}

#[test]
fn an_ai_whose_sign_in_troupe_does_not_have_can_be_changed() {
    let mut s = scene(crew::stopped_signed_out_scene);
    let mia = s
        .crew
        .members
        .iter_mut()
        .find(|m| m.id == "mia")
        .expect("Mia");
    mia.rest
        .insert("brain".into(), json!({"agentId": "assistant"}));
    let mut rt = runtime_with(s, DESKTOP);
    assert!(says(
        &rt,
        "Sign in to it on your computer or pick another AI"
    ));
    tap(&mut rt, "chat-error-crew-mia-fix");
    assert!(says(&rt, "Thinks with"));
}

#[test]
fn a_model_that_is_gone_leads_to_the_place_to_pick_one() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(crew::stopped_model_gone_scene, size);
        assert!(says(
            &rt,
            "The model Mia thinks with is not there any more."
        ));
        tap(&mut rt, "chat-error-crew-mia-fix");
        assert!(says(&rt, "Thinks with"));
    }
}

/// Code has a panel for this one, which starts a new chat there.
#[test]
fn a_signed_out_chatgpt_is_told_in_the_same_way() {
    let mut s = scene(crew::stopped_scene);
    let mia = s
        .crew
        .members
        .iter_mut()
        .find(|m| m.id == "mia")
        .expect("Mia");
    mia.rest
        .insert("brain".into(), json!({"agentId": "codex-acp"}));
    let chat = s.session.chat.acp.sessions.get_mut(CHAT).expect("her chat");
    chat.last_error = Some(Some(crate::chat_lifecycle::CODEX_SIGNED_OUT.into()));
    let rt = runtime_with(s, DESKTOP);
    assert!(!present(&rt, "chat-stopped-crew-mia"));
    assert!(says(&rt, "Mia's AI is not signed in.") && present(&rt, "chat-error-crew-mia-fix"));
}
