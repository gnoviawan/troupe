//! A card in a teammate's answer in a group: its button sends its words to that group, and what it
//! opens stays open.

use client::link::Status;
use rune::{ElementInfo, Runtime};
use serde_json::{Value, json};

use crate::chat_cards::SETTING;
use crate::crew_rooms_tests::{draft, says, update};
use crate::crew_routines_tests::{answer, calls};
use crate::tests::runtime_with;
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const GROUP: &str = "shop-team";
const SEND: &str = "crew_group_send";
const WORDS: &str = "Do the first one";
const CARD: &str = "Two ways.\n\n```openui\nroot = Col([Button(\"Go\", @ToAssistant(\"Do the first one\")), Select($size, [\"Small\", \"Large\"], \"Size\")])\n$size = \"Small\"\n```\n";
const DIALOG: &str = "```openui\nroot = Stack([Button(\"Open\", Action([@Set($open, true)])), Modal(\"Sure?\", $open, [TextContent(\"Inside\"), Button(\"Yes\", Action([@ToAssistant(\"Do the first one\")]))])])\n$open = false\n```\n";

/// The page of the group, where `name` answered with `text`.
fn page(name: &str, text: &str, takes_mark: bool) -> Value {
    let entries = json!([
        {"kind": "message", "id": "m1", "seq": 1, "rev": 1, "at": 1, "text": "How?", "mentions": []},
        {"kind": "turn", "id": "t1", "seq": 2, "rev": 2, "requestId": "m1", "memberId": name.to_lowercase(), "memberName": name,
         "cause": "message", "state": "done", "chatId": format!("crew-{}", name.to_lowercase()), "chatTurnId": "crew-t1",
         "createdAt": 2, "startedAt": 2, "finishedAt": 3, "text": text},
    ]);
    json!({"groupId": GROUP, "entries": entries, "hasMore": false, "canTakeBack": true, "takesFiles": true, "takesNewTopic": true,
           "takesWrittenBy": takes_mark})
}

fn open(page: &Value) -> State {
    let mut s = State::default();
    crew::group_empty_scene(&mut s);
    s.session.status = Status::Live;
    s.set_setting(SETTING, json!(true));
    s.crew_room_watched("group:shop-team", page, false);
    let saved = &mut s.crew_ui.rooms.group_mut(GROUP).saved;
    saved.key = Some("crew/group-draft/shop-team".into());
    saved.stored = Some(String::new());
    s.session.sync.sent.clear();
    s
}

fn drawn(s: State, size: (f32, f32)) -> Runtime<State> {
    let mut rt = runtime_with(s, size);
    update(&mut rt, |_| {});
    rt
}

fn shown(rt: &Runtime<State>, is: impl Fn(&ElementInfo) -> bool) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && is(e))
}

/// A press, and the ticks of the frames after it.
fn press(rt: &mut Runtime<State>, what: &str) {
    let found = shown(rt, |e| e.text.as_deref() == Some(what) || e.role == "combobox" && e.label.as_deref() == Some(what));
    let [x, y, w, h] = found.unwrap_or_else(|| panic!("{what} is drawn")).rect;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    for _ in 0..3 {
        update(rt, |s| {
            s.cards_tick(s.now);
        });
    }
}

fn sent(s: &State) -> Vec<Value> {
    calls(s, SEND).into_iter().map(|(_, payload, _)| payload).collect()
}

fn notices(s: &State) -> Vec<String> {
    s.toasts.visible().iter().map(|toast| toast.title.clone()).collect()
}

#[test]
fn a_press_sends_its_words_to_the_group_and_to_who_drew_it() {
    for size in [DESKTOP, PHONE] {
        let mut s = open(&page("Raka", CARD, true));
        s.crew_ui.rooms.group_mut(GROUP).draft.insert("half a thought");
        let mut rt = drawn(s, size);
        press(&mut rt, "Go");
        assert_eq!(notices(&rt.state), [""; 0]);
        let expected = json!({"groupId": GROUP, "text": WORDS, "mentions": ["raka"], "writtenBy": "ai"});
        assert_eq!(sent(&rt.state), [expected]);
        assert_eq!(draft(&rt.state), "half a thought");

        let posted = json!({"kind": "message", "id": "m2", "seq": 3, "rev": 3, "at": 4, "text": WORDS, "mentions": ["raka"], "writtenBy": "ai"});
        update(&mut rt, |s| answer(s, SEND, Ok(json!({"entries": [posted]}))));
        assert!(says(&rt, WORDS), "it stands in the group");
        assert_eq!(draft(&rt.state), "half a thought");
    }
}

#[test]
fn what_a_card_opens_in_a_group_stays_open() {
    let mut rt = drawn(open(&page("Raka", CARD, true)), DESKTOP);
    press(&mut rt, "Size");
    assert!(says(&rt, "Large"), "the list is open");

    let mut rt = drawn(open(&page("Raka", DIALOG, true)), DESKTOP);
    press(&mut rt, "Open");
    assert!(says(&rt, "Sure?"), "the dialog is open");
    press(&mut rt, "Yes");
    assert_eq!(sent(&rt.state).len(), 1, "a button in it sends as one in the card does");
}
