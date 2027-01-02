use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{json, Value};

use crate::tests::{present, runtime_with, tap};
use crate::{crew, State};

const GROUP: &str = "shop-team";

/// A group where two messages were written, with the caret in its box.
fn written() -> Runtime<State> {
    let mut s = State::default();
    crew::group_empty_scene(&mut s);
    let message = |n: i64, text: &str| json!({"kind": "message", "id": format!("m{n}"), "seq": n, "rev": n, "groupId": GROUP, "at": n, "text": text, "mentions": []});
    let entries: Vec<Value> = vec![
        message(1, "@Raka draft one post."),
        message(2, "Count the bags."),
    ];
    s.crew_room_watched(
        "group:shop-team",
        &json!({"groupId": GROUP, "entries": entries}),
        true,
    );
    let mut rt = runtime_with(s, (1440.0, 900.0));
    tap(&mut rt, "crew-group-field");
    rt
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.016);
    rt.frame(0.032);
}

fn draft(rt: &Runtime<State>) -> &str {
    &rt.state
        .crew_ui
        .rooms
        .group(GROUP)
        .expect("the room")
        .draft
        .text
}

fn mentions(s: &State) -> Vec<String> {
    s.group_message(&s.shown_group(GROUP).expect("the group")).1
}

#[test]
fn arrow_up_brings_back_what_was_written_and_arrow_down_the_draft() {
    let mut rt = written();
    press(&mut rt, Key::Text("Half".into()));
    press(&mut rt, Key::Up);
    assert_eq!(draft(&rt), "Count the bags.");
    assert!(present(&rt, "crew-group-history"));
    press(&mut rt, Key::Up);
    assert_eq!(draft(&rt), "Raka draft one post.");
    assert_eq!(mentions(&rt.state), ["raka"], "a name comes back as a name");
    press(&mut rt, Key::Up);
    assert_eq!(
        draft(&rt),
        "Raka draft one post.",
        "there is nothing before the first"
    );
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Down);
    assert_eq!(draft(&rt), "Half");
    assert!(!present(&rt, "crew-group-history"));
}

#[test]
fn a_changed_message_is_a_draft_like_any_other() {
    let mut rt = written();
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Text(" Twice".into()));
    assert_eq!(draft(&rt), "Count the bags. Twice");
    assert!(!present(&rt, "crew-group-history"));
    press(&mut rt, Key::Down);
    assert_eq!(
        draft(&rt),
        "Count the bags. Twice",
        "Arrow Down does not throw it away"
    );
}

#[test]
fn words_of_an_ai_that_are_brought_back_keep_the_mark() {
    let mut rt = written();
    let pressed = json!({"kind": "message", "id": "m3", "seq": 3, "rev": 3, "at": 3, "text": "Do the first one", "mentions": ["raka"], "writtenBy": "ai"});
    rt.update_if(move |s, _| {
        s.crew_room_watched("group:shop-team", &json!({"groupId": GROUP, "entries": [pressed]}), true);
        true
    });
    let is_of_ai = |rt: &Runtime<State>| rt.state.crew_ui.rooms.group(GROUP).is_some_and(|room| room.is_of_ai(&room.draft.text));
    press(&mut rt, Key::Up);
    assert_eq!(draft(&rt), "Do the first one");
    assert!(is_of_ai(&rt));
    press(&mut rt, Key::Up);
    assert_eq!(draft(&rt), "Count the bags.");
    assert!(!is_of_ai(&rt));
}

#[test]
fn the_list_of_names_has_the_arrows_while_it_is_open() {
    let mut rt = written();
    press(&mut rt, Key::Text("@".into()));
    press(&mut rt, Key::Up);
    assert_eq!(draft(&rt), "@");
}
