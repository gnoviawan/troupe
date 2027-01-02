//! The emoji of teammates on a message of the person.

use rune::{ElementInfo, Runtime};
use serde_json::{Value, json};

use crate::crew::deciding_scenes::order;
use crate::crew::room_scenes::{message, show, turn};
use crate::crew_rooms_tests::{rect, scene, update};
use crate::tests::{runtime_with, tap};
use crate::{State, settings_troupe_connect_tests::toast_titles};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const SMALL: (f32, f32) = (320.0, 640.0);
type Scene = fn(&mut State);

/// `of`, on a computer that draws emoji or does not, whatever fonts the one has that runs this.
fn drawn(of: Scene, size: (f32, f32), draws: bool) -> Runtime<State> {
    let s = scene(of);
    for sign in ["👍", "🎉", "❤️"] {
        s.crew_ui.talk.draws.borrow_mut().insert(sign.to_owned(), draws);
    }
    let mut rt = runtime_with(s, size);
    update(&mut rt, |_| {});
    rt
}

/// The pills on a message, by what they are called, and the letters in them.
fn pills(rt: &Runtime<State>, message: &str) -> Vec<(String, String)> {
    let key = format!("crew-reactions-{message}-");
    let all: Vec<ElementInfo> = rt.elements().into_iter().filter(|e| !e.exiting).collect();
    let drawn = all.iter().filter(|e| e.key.as_deref().is_some_and(|one| one.starts_with(&key)));
    drawn
        .map(|pill| {
            let letters = all.iter().filter(|e| e.path.starts_with(&pill.path)).filter_map(|e| e.text.clone());
            (pill.label.clone().unwrap_or_default(), letters.collect::<Vec<_>>().join(" "))
        })
        .collect()
}

#[test]
fn an_emoji_on_a_message_says_who_put_it_there_and_two_of_the_same_are_one() {
    for (of, size) in [(order::reactions as Scene, DESKTOP), (order::reactions, PHONE), (order::reactions, SMALL), (order::reactions_code, DESKTOP), (order::reactions_code, PHONE)] {
        let rt = drawn(of, size, true);
        let one = |words: &str, letters: &str| (words.to_owned(), letters.to_owned());
        assert_eq!(pills(&rt, "m1"), [one("Mia reacted 👍", "👍")], "{size:?}");
        assert_eq!(pills(&rt, "m2"), [one("Raka reacted 🎉", "🎉"), one("Mia and Nina reacted 👍", "👍 2")], "{size:?}");
        assert_eq!(pills(&rt, "m3"), [one("Mia, Nina and Raka reacted ❤️", "❤️ 3")], "{size:?}");
        let row = |key: &str| rect(&rt, key);
        for (message, next) in [("m1", "crew-group-message-m2"), ("m2", "crew-group-turn-t-bima"), ("m3", "crew-group-turn-t-bima-2")] {
            let [x, y, w, h] = row(&format!("crew-reactions-{message}"));
            assert!(x >= 0.0 && x + w <= size.0, "{size:?} {message}: in the window, {x} {w}");
            let drawn = if size == DESKTOP { y + h } else { y + h - 9.0 };
            assert!(drawn <= row(next)[1] + 1.0, "{size:?} {message}: {drawn} is over the next row, {:?}", row(next));
        }
    }
}

fn talk(reaction: Option<&str>) -> Vec<Value> {
    let quiet = json!({"mayPass": true, "quiet": true, "rev": if reaction.is_some() { 10 } else { 9 }, "requestId": "m1", "reaction": reaction});
    vec![message("I'm at the shop from nine tomorrow.", &json!([])), turn(2, "r1", "Mia", &quiet), turn(3, "t-raka", "Raka", &json!({"text": "Good."}))]
}

fn plain(s: &mut State) {
    show(s, &talk(None), 0);
}

fn plain_code(s: &mut State) {
    crate::crew::code_scenes::group_tab(s, plain);
}

#[test]
fn nothing_moves_when_an_emoji_comes() {
    for (of, size) in [(plain as Scene, DESKTOP), (plain, PHONE), (plain_code, DESKTOP), (plain_code, PHONE)] {
        let mut rt = drawn(of, size, true);
        let places = |rt: &Runtime<State>| ["crew-group-message-m1", "bubble", "crew-group-turn-t-raka"].map(|key| rect(rt, key));
        let before = places(&rt);
        assert_eq!(pills(&rt, "m1"), []);
        update(&mut rt, |s| {
            s.crew_room_watched("group:shop-team", &json!({"groupId": "shop-team", "entries": talk(Some("👍"))}), true);
        });
        assert_eq!(pills(&rt, "m1").len(), 1, "{size:?}");
        assert_eq!(places(&rt), before, "{size:?}");
    }
}

/// An empty box would say nothing, and who hears the message read still hears of it.
#[test]
fn where_no_emoji_can_be_drawn_there_is_no_pill() {
    for size in [DESKTOP, PHONE] {
        let rt = drawn(order::reactions, size, false);
        assert!(["m1", "m2", "m3"].iter().all(|message| pills(&rt, message).is_empty()), "{size:?}");
        let says = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("crew-reactions-m2")).and_then(|e| e.label);
        assert_eq!(says.as_deref(), Some("Raka reacted 🎉. Mia and Nina reacted 👍"), "{size:?}");
    }
}

#[test]
fn a_press_on_a_phone_says_who() {
    let mut rt = drawn(order::reactions, PHONE, true);
    let [_, _, _, high] = rect(&rt, "crew-reactions-m3-0");
    assert!(high >= 44.0, "a finger has room: {high}");
    tap(&mut rt, "crew-reactions-m3-0");
    assert_eq!(toast_titles(&rt.state), ["Mia, Nina and Raka reacted ❤️"]);
}
