//! "Do it like this from now on" beside Copy on the last answer: what it sends, and everywhere it is
//! not.

use client::ws::Command;
use rune::{Runtime, TextEdit};
use serde_json::{Value, json};
use troupe_protocol::ws::{DeviceAccess, WsError, WsRequestType};

use crate::composer::Host;
use crate::crew::{new_skill_offer as new_offer, skill_change as change, skills_known as known};
use crate::crew_groups_tests::{live, says, update};
use crate::crew_rooms_tests::{room_delta, turn};
use crate::crew_routines_tests::{answer, calls};
use crate::sync::CLOSED;
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const CHAT: &str = "crew-bima";
const PRESS: &str = "crew-teach-a2";
const IN_GROUP: &str = "crew-teach-t-bima";
const IN_SHEET: &str = "message-sheet-teach";
const SEND: &str = "crew_group_send";

/// `scene`, where nothing came of any answer so far.
fn plain(scene: fn(&mut State)) -> State {
    let mut s = live(scene);
    s.crew_skills_watched(&known(&[], &[], &json!({})));
    s
}

fn chat() -> State {
    plain(crew::chat_learned_scene)
}

/// Whether the press is there after `change`, in Bima's chat or in his group.
fn offered(scene: fn(&mut State), key: &str, change: impl FnOnce(&mut State)) -> bool {
    let mut s = plain(scene);
    change(&mut s);
    present(&runtime_with(s, DESKTOP), key)
}

fn prompts(s: &State) -> Vec<Value> {
    let sent = s.session.sync.sent.iter().filter_map(|command| match command {
        Command::Call { kind: WsRequestType::SendPrompt, payload, .. } => Some(payload.clone()),
        _ => None,
    });
    sent.collect()
}

fn left(rt: &Runtime<State>, key: &str) -> f32 {
    let found = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting);
    found.unwrap_or_else(|| panic!("no element keyed {key}")).rect[0]
}

fn session(s: &mut State) -> &mut model::acp::types::Session {
    s.session.chat.acp.sessions.get_mut(CHAT).expect("Bima's chat")
}

#[test]
fn it_sends_the_sentence_and_leaves_the_box_alone() {
    let mut s = chat();
    let host = Host::Chat(CHAT.into());
    s.draft_mut(&host).edit = TextEdit::new("And the ones of");
    let mut rt = runtime_with(s, DESKTOP);
    assert!(!present(&rt, "crew-teach-a1"), "only on the last answer");
    assert!(left(&rt, PRESS) < left(&rt, "crew-copy-a2"), "Copy keeps its place");
    tap(&mut rt, PRESS);
    let sent = prompts(&rt.state);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["content"], json!([{"type": "text", "text": "Do it like this from now on."}]));
    assert_eq!(rt.state.draft_mut(&host).edit.text, "And the ones of");
    assert!(!present(&rt, PRESS), "an answer to it is on its way");
}

#[test]
fn it_is_not_there_when_nothing_could_come_of_it() {
    let there = |change: fn(&mut State)| offered(crew::chat_learned_scene, PRESS, change);
    assert!(there(|_| {}));
    assert!(!there(|s| session(s).active_turn = true), "they work");
    assert!(!there(|s| session(s).last_error = Some(Some("It stopped.".into()))), "it failed");
    assert!(!there(|s| s.session.chat.acp.messages.get_mut(CHAT).expect("messages").last_mut().expect("one").streaming = true));
    assert!(!there(|s| s.crew_skills_watched(&known(&[], &[], &json!({"learns": false})))), "learning is off");
    assert!(!there(|s| s.crew_skills_watched(&known(&[], &[], &json!({"readOnly": true})))), "their skills can't be read");
    assert!(!there(|s| s.device_trust.list.current_device_access = Some(DeviceAccess::ViewOnly)));
    assert!(!there(|s| s.session.status = client::link::Status::Connecting), "without a link");
    let older = WsError { code: "unsupported".into(), message: String::new(), details: None };
    assert!(!offered(crew::chat_learned_scene, PRESS, |s| s.crew_skills_refused(&older)), "an older computer");
}

#[test]
fn it_is_not_there_once_something_came_of_the_answer() {
    let there = |changes: &[Value], fields: Value| offered(crew::chat_learned_scene, PRESS, |s| s.crew_skills_watched(&known(&[], changes, &fields)));
    assert!(there(&[change("s1", CHAT, "u1", &json!({}))], json!({})), "of the answer before");
    assert!(!there(&[change("s1", CHAT, "u2", &json!({}))], json!({})), "it was learned");
    assert!(!there(&[], json!({"offers": [new_offer("offer-2", "u2", &json!({}))]})), "it is suggested");
}

#[test]
fn in_a_group_it_names_who_gave_the_answer() {
    let mut s = plain(crew::group_learned_scene);
    s.crew_ui.rooms.group_mut("shop-team").draft = TextEdit::new("And");
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, IN_GROUP);
    tap(&mut rt, IN_GROUP);
    let sent = calls(&rt.state, SEND);
    assert_eq!(sent.len(), 1, "one press, one message");
    assert_eq!(sent[0].1, json!({"groupId": "shop-team", "text": "@Bima do it like this from now on.", "mentions": ["bima"]}));
    update(&mut rt, |s| answer(s, SEND, Err(("CREW_GROUP_ARCHIVED", ""))));
    assert!(says(&rt, "Your message was not sent"));
    assert_eq!(rt.state.crew_ui.rooms.group_mut("shop-team").draft.text, "And");
}

#[test]
fn a_group_offers_it_only_where_somebody_can_answer() {
    let there = |change: fn(&mut State)| offered(crew::group_learned_scene, IN_GROUP, change);
    assert!(there(|_| {}));
    assert!(!there(|s| s.crew.groups.iter_mut().for_each(|group| group.archived = true)), "nobody writes there any more");
    assert!(!there(|s| s.crew.groups.iter_mut().for_each(|group| group.members.retain(|id| id != "bima"))), "Bima left it");
    assert!(!there(|s| s.crew_skills_watched(&known(&[], &[change("s1", CHAT, "crew-t-bima", &json!({}))], &json!({})))));
}

#[test]
fn on_a_phone_it_is_a_row_under_copy() {
    let mut rt = runtime_with(live(crew::chat_teach_scene), PHONE);
    rt.settle_all();
    rt.frame(0.3);
    assert!(!present(&rt, PRESS), "said once");
    let row = |key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).expect("a row").rect;
    let (copy, press) = (row("message-sheet-copy"), row(IN_SHEET));
    assert!(copy[1] + copy[3] <= press[1] && press[3] >= 44.0);
    tap_settled(&mut rt, IN_SHEET);
    assert_eq!(prompts(&rt.state).len(), 1);
    assert!(!present(&rt, IN_SHEET), "the sheet closed");
}

#[test]
fn in_code_it_stands_beside_copy_too() {
    let mut rt = runtime_with(plain(crew::code_chat_learned_scene), DESKTOP);
    assert!(present(&rt, PRESS) && !present(&rt, "crew-teach-a1"));
    tap(&mut rt, PRESS);
    assert_eq!(prompts(&rt.state).len(), 1);
}

/// After a lost link the same press goes under the same id for ten minutes, so that the host sends it
/// once. Under another answer it is another message.
#[test]
fn a_press_under_a_later_answer_is_a_message_of_its_own() {
    let mut rt = runtime_with(plain(crew::group_learned_scene), DESKTOP);
    for _ in 0..2 {
        tap(&mut rt, IN_GROUP);
        update(&mut rt, |s| answer(s, SEND, Err((CLOSED, ""))));
    }
    let late = 4_000_000_000_000_i64;
    let fields = json!({"memberId": "bima", "memberName": "Bima", "chatId": CHAT, "state": "done", "text": "Here they are.",
                        "createdAt": late, "startedAt": late, "finishedAt": late + 1});
    update(&mut rt, |s| s.apply(room_delta(&json!([turn("t-later", 9, &fields)]))));
    tap(&mut rt, "crew-teach-t-later");
    let sent = calls(&rt.state, SEND);
    assert_eq!(sent.len(), 3);
    assert_eq!(sent[0].2, sent[1].2);
    assert_ne!(sent[1].2, sent[2].2);
}
