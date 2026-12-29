//! What a person wrote or answered in Telegram, where it stands in Troupe.

use model::acp::types::Role;
use rune::Runtime;
use serde_json::json;

use crate::crew_groups_tests::{says, tells};
use crate::crew_rooms_tests::{rect, room_delta, scene, update};
use crate::tests::{present, runtime_with, tap};
use crate::{State, crew};

/// High enough for every row, since Code draws only those on screen.
const DESKTOP: (f32, f32) = (1440.0, 1800.0);
const PHONE: (f32, f32) = (390.0, 2400.0);
const SMALL: (f32, f32) = (320.0, 2400.0);
const SIZES: [(f32, f32); 3] = [DESKTOP, PHONE, SMALL];
const MARK: &str = "from Telegram";

type Scene = fn(&mut State);

fn marks(rt: &Runtime<State>) -> Vec<[f32; 4]> {
    let all = rt.elements().into_iter().filter(|e| !e.exiting && e.text.as_deref() == Some(MARK));
    all.map(|e| e.rect).collect()
}

/// Where every other text stands.
fn others(rt: &Runtime<State>) -> Vec<[f32; 4]> {
    let all = rt.elements().into_iter().filter(|e| !e.exiting && e.text.as_deref().is_some_and(|text| !text.is_empty() && text != MARK));
    all.map(|e| e.rect).collect()
}

/// How far apart what stood still and what moved went, when every text is as wide and high as before.
fn moved(before: &[[f32; 4]], after: &[[f32; 4]]) -> f32 {
    assert_eq!(before.len(), after.len());
    let down = before.iter().zip(after).map(|(a, b)| {
        assert!((a[0] - b[0]).abs() < 0.5 && (a[2] - b[2]).abs() < 0.5 && (a[3] - b[3]).abs() < 0.5, "{a:?} {b:?}");
        b[1] - a[1]
    });
    let (least, most) = down.fold((f32::MAX, f32::MIN), |(least, most), d| (least.min(d), most.max(d)));
    most - least
}

/// What the person wrote in Raka's chat, all of it from `via`.
fn all_from(s: &mut State, via: &str) {
    let messages = s.session.chat.acp.messages.get_mut("crew-raka").expect("the chat");
    for message in messages.iter_mut().filter(|m| m.role == Role::User) {
        let mut row = json!(&*message);
        row["via"] = json!(via);
        *message = serde_json::from_value(row).expect("a message");
    }
}

#[test]
fn each_message_from_the_phone_says_so_once_and_covers_nothing() {
    for (scene_of, free) in [(crew::chat_via_scene as Scene, 8.0), (crew::group_via_scene, 8.0), (crew::code_chat_via_scene, 0.0)] {
        for size in SIZES {
            let rt = runtime_with(scene(scene_of), size);
            let marks = marks(&rt);
            assert_eq!(marks.len(), 2, "{size:?}: the first message was written here");
            for [x, y, w, h] in marks {
                assert!(x >= 0.0 && x + w <= size.0, "{size:?}: {x} + {w}");
                let over = |&[ox, oy, ow, oh]: &[f32; 4]| ox + 0.5 < x + w && x + 0.5 < ox + ow && oy + 0.5 < y + h && y + 0.5 < oy + oh;
                assert_eq!(others(&rt).iter().find(|other| over(other)), None, "{size:?}: under the mark at {x}, {y}");
                let next = others(&rt).iter().map(|other| other[1]).filter(|top| *top >= y + h - 0.5).fold(f32::MAX, f32::min);
                assert!(next >= y + h + free - 0.5, "{size:?}: what comes next begins at {next}, under {y} + {h}");
            }
        }
    }
}

#[test]
fn it_takes_eight_px_in_crew_and_a_messenger_nobody_knows_says_nothing() {
    for (scene_of, takes) in [(crew::chat_knows_scene as Scene, 8.0), (crew::code_chat_knows_scene, 0.0)] {
        for size in SIZES {
            let drawn = |via: Option<&str>| {
                let mut s = scene(scene_of);
                if let Some(via) = via {
                    all_from(&mut s, via);
                }
                runtime_with(s, size)
            };
            let (here, there, unknown) = (drawn(None), drawn(Some("telegram")), drawn(Some("pigeon")));
            assert_eq!((marks(&here).len(), marks(&there).len(), marks(&unknown).len()), (0, 2, 0), "{size:?}");
            // Two messages have it. What is under both moved by both.
            let far = moved(&others(&here), &others(&there));
            assert!((far - 2.0 * takes).abs() < 0.5, "{size:?}: {far}");
            assert_eq!(others(&here), others(&unknown), "{size:?}");
        }
    }
}

#[test]
fn it_takes_eight_px_in_a_group() {
    for size in SIZES {
        let mut rt = runtime_with(scene(crew::group_looked_scene), size);
        update(&mut rt, |_| {});
        let before = others(&rt);
        let mut from = |rev: i64, via: &str| {
            let room = &rt.state.crew_ui.rooms.group("shop-team").expect("the room").room;
            let message = room.message("m1").expect("the message");
            let row = json!({
                "kind": "message", "id": "m1", "seq": message.seq, "rev": rev, "groupId": "shop-team", "at": message.at,
                "text": message.text, "mentions": message.mentions, "via": via,
            });
            update(&mut rt, |s| {
                s.apply(room_delta(&json!([row])));
            });
            (marks(&rt).len(), others(&rt))
        };
        let (marks, after) = from(100, "telegram");
        let far = moved(&before, &after);
        assert!(marks == 1 && (far - 8.0).abs() < 0.5, "{size:?}: {marks} {far}");
        assert_eq!(from(101, "pigeon"), (0, before.clone()), "{size:?}");
    }
}

#[test]
fn what_was_forwarded_reads_as_a_quote_with_its_lines() {
    for scene_of in [crew::chat_via_scene as Scene, crew::group_via_scene, crew::code_chat_via_scene] {
        for size in SIZES {
            let rt = runtime_with(scene(scene_of), size);
            assert!(tells(&rt, "Forwarded from Rudi:\nStock this morning:\nGayo Wine 14 kg\nToraja 6 kg\n"), "{size:?}");
            assert!(!tells(&rt, "> "), "{size:?}: no marks of a quote");
        }
    }
}

#[test]
fn what_a_person_types_in_code_stays_as_typed() {
    let mut s = scene(crew::code_chat_via_scene);
    all_from(&mut s, "pigeon");
    let rt = runtime_with(s, DESKTOP);
    assert!(tells(&rt, "> Forwarded from Rudi:\n> Stock this morning:"));
}

#[test]
fn a_message_from_the_phone_is_copied_as_it_was_written() {
    let in_group = crew::FORWARDED.replace("Put only", "@Raka put only");
    for (scene_of, key, words) in [
        (crew::chat_via_scene as Scene, "crew-copy-turn:u2", crew::FORWARDED),
        (crew::group_via_scene, "crew-copy-m2", in_group.as_str()),
        (crew::code_chat_via_scene, "copy:message:crew-raka:turn:u2-action", crew::FORWARDED),
    ] {
        let clipboard = rune::clipboard::memory();
        let mut rt = runtime_with(scene(scene_of), DESKTOP);
        rt.use_clipboard(&clipboard);
        tap(&mut rt, key);
        assert_eq!(clipboard.text().as_deref().map(String::as_str), Some(words));
    }
}

#[test]
fn an_approval_answered_in_telegram_says_where() {
    for size in SIZES {
        let rt = runtime_with(scene(crew::approval_answered_there_scene), size);
        assert!(says(&rt, "Allowed to send · from Telegram"), "{size:?}");
        assert!(!present(&rt, "crew-approval-perm-mia"), "nothing is asked any more");
        let [x, _, w, _] = rect(&rt, "crew-approval-result-perm-mia");
        assert!(x >= 0.0 && x + w <= size.0, "{size:?}: {x} + {w}");
    }
}
