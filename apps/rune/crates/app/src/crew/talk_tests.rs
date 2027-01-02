//! Code has one look for every talk: a teammate's chat and a group side by side, with the same words
//! in both.

use rune::{ElementInfo, Runtime, TextEdit};
use serde_json::json;

use crate::composer::Host;
use crate::crew::code_scenes::group_tab;
use crate::crew::room_scenes::turn;
use crate::crew_rooms_tests::{rect, says, scene, update};
use crate::tests::{present, runtime_with, tap};
use crate::{State, crew};

/// A link of 300 signs: one word that no line has room for.
fn link() -> String {
    format!("https://example.com/{}", "a1b2c3d4e5".repeat(28))
}

/// High enough for all of both talks, since Code draws only the rows on screen. In the second both
/// message boxes are narrow.
const WIDE: (f32, f32) = (1440.0, 1800.0);
const NARROW: (f32, f32) = (1024.0, 1800.0);
const PHONE: (f32, f32) = (390.0, 1800.0);
const ASKS: &str = "Which photo goes";
const SAYS: &str = "The one with the Gayo Wine";
const GO: &str = "Good. Post it.";

fn beside(size: (f32, f32)) -> Runtime<State> {
    let mut s = scene(crew::code_group_beside_scene);
    // The fields take words once there is a host.
    s.session.host = Some(crate::host::Host::quiet());
    let mut rt = runtime_with(s, size);
    update(&mut rt, |_| {});
    rt
}

fn scroller(talk: &str) -> String {
    ui::chat::scroll_key(talk)
}

fn group() -> String {
    scroller(&model::crew_rooms::scope("shop-team"))
}

/// What of the talk that `scroller` holds has these words.
fn find(rt: &Runtime<State>, scroller: &str, words: &str) -> ElementInfo {
    let all = rt.elements().into_iter().filter(|e| !e.exiting && e.path.contains(scroller));
    let mut fits = all.filter(|e| e.text.as_deref().is_some_and(|text| text.contains(words)));
    fits.next().unwrap_or_else(|| panic!("no {words:?} in {scroller}"))
}

/// The same from the left edge of its pane.
fn at(rt: &Runtime<State>, scroller: &str, words: &str) -> [f32; 4] {
    let [x, y, w, h] = find(rt, scroller, words).rect;
    [x - rect(rt, scroller)[0], y, w, h]
}

fn near(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1.5)
}

#[test]
fn a_group_in_code_reads_as_a_teammates_chat_beside_it() {
    for size in [WIDE, NARROW] {
        let rt = beside(size);
        let (mia, shop) = (scroller("crew-mia"), group());
        // The card of the teammate over one of them moves all its rows by as much.
        let down = at(&rt, &shop, ASKS)[1] - at(&rt, &mia, ASKS)[1];
        for (hers, theirs) in [(ASKS, ASKS), ("Mia", "Raka"), (SAYS, SAYS), (GO, GO)] {
            let ([x, y, w, h], there) = (at(&rt, &mia, hers), at(&rt, &shop, theirs));
            let w = if hers == theirs { w } else { there[2] };
            assert!(near([x, y + down, w, h], there), "{size:?} {theirs}: {:?} {there:?}", [x, y + down, w, h]);
            let type_ = |scroller: &str, words: &str| find(&rt, scroller, words).text_style.map(|style| (style.size, style.line_height));
            assert_eq!(type_(&mia, hers), type_(&shop, theirs), "{size:?} {theirs}");
        }
    }
}

/// The rows go under the edges of both by and by. In Crew they end at the bar and at the box.
#[test]
fn a_group_in_code_fades_at_its_edges_as_a_teammates_chat_does() {
    let fades = |rt: &Runtime<State>, key: &str| -> Vec<[f32; 4]> {
        let all = rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref() == Some(key));
        all.map(|e| e.rect).collect()
    };
    let rt = beside(WIDE);
    let talk = rect(&rt, &group());
    for (key, y) in [("chat-fade-top", talk[1]), ("chat-fade-bottom", talk[1] + talk[3] - ui::chat::LIST_PADDING_Y)] {
        let drawn = fades(&rt, key);
        assert_eq!(drawn.len(), 2, "{key}: {drawn:?}");
        assert!(drawn.iter().any(|drawn| near(*drawn, [talk[0], y, talk[2], ui::chat::LIST_PADDING_Y])), "{key}: {talk:?} {drawn:?}");
    }
    let rt = runtime_with(scene(crew::group_chat_scene), (1440.0, 900.0));
    assert_eq!(fades(&rt, "chat-fade-top"), Vec::<[f32; 4]>::new());
}

/// Copy stands beside the bubble and not in it, so the bubble is only as wide as its words.
#[test]
fn copy_beside_a_message_in_code_can_be_pressed() {
    let clipboard = rune::clipboard::memory();
    let mut rt = beside(WIDE);
    rt.use_clipboard(&clipboard);
    let ([x, _, w, _], words) = (rect(&rt, "crew-copy-m2"), find(&rt, &group(), GO).rect);
    assert!(x + w < words[0], "{x} {w} {words:?}");
    tap(&mut rt, "crew-copy-m2");
    assert_eq!(clipboard.text().as_deref().map(String::as_str), Some(GO));
}

#[test]
fn a_card_that_waits_is_as_wide_in_both() {
    for size in [WIDE, NARROW] {
        let rt = beside(size);
        let card = |scroller: &str, key: &str| {
            let [x, _, w, _] = rect(&rt, key);
            [x - rect(&rt, scroller)[0], 0.0, w, 0.0]
        };
        let (hers, theirs) = (card(&scroller("crew-mia"), "crew-approval-perm-mia"), card(&group(), "crew-approval-perm-raka"));
        assert!(near(hers, theirs), "{size:?}: {hers:?} {theirs:?}");
    }
}

#[test]
fn the_box_of_a_group_in_code_stands_where_a_teammates_does() {
    const SHORT: &str = "Take the other one.";
    const LONG: &str = "Take the other one, please, the one with the two cups on the bench by the window, and say in the first line that we stand in the square this week and that the shop is closed until noon.";
    let link = link();
    for size in [WIDE, NARROW] {
        for words in ["", SHORT, LONG, &link] {
            let mut rt = beside(size);
            update(&mut rt, |s| {
                s.draft_mut(&Host::Chat("crew-mia".into())).edit = TextEdit::new(words);
                s.crew_ui.rooms.group_mut("shop-team").draft.insert(words);
            });
            let from_pane = |scroller: &str, key: &str| {
                let [x, y, w, h] = rect(&rt, key);
                [x - rect(&rt, scroller)[0], y, w, h]
            };
            for part in ["tray", "card"] {
                let hers = from_pane(&scroller("crew-mia"), &format!("composer-chat-crew-mia-{part}"));
                let theirs = from_pane(&group(), if part == "tray" { "crew-group-composer" } else { "crew-group-composer-card" });
                assert!(near(hers, theirs), "{size:?} {words:?} {part}: {hers:?} {theirs:?}");
            }
            // Who gets it stands where hers says her folder.
            let line = |words: &str| {
                let all = rt.elements().into_iter();
                let mut lines = all.filter(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.starts_with(words)) && e.rect[1] > size.1 - 80.0);
                lines.next().unwrap_or_else(|| panic!("no {words:?} at the bottom"))
            };
            let (hers, theirs) = (line("Mia's folder"), line("Everyone reads it"));
            assert!((hers.rect[1] - theirs.rect[1]).abs() < 1.5 && (hers.rect[3] - theirs.rect[3]).abs() < 0.5, "{:?} {:?}", hers.rect, theirs.rect);
        }
    }
}

/// In the Crew workspace, where no other box stands beside it.
#[test]
fn a_long_link_breaks_inside_the_box() {
    for size in [(1440.0, 900.0), (390.0, 844.0)] {
        let mut s = scene(crew::group_chat_scene);
        s.session.host = Some(crate::host::Host::quiet());
        let mut rt = runtime_with(s, size);
        let mut card = |words: &str| {
            update(&mut rt, |s| s.crew_ui.rooms.group_mut("shop-team").draft = TextEdit::new(words));
            rect(&rt, "crew-group-composer-card")
        };
        let (short, long) = (card("https://example.com"), card(&link()));
        assert!(long[3] > short[3] + 40.0, "{size:?}: {short:?} {long:?}");
        assert!((long[0] - short[0]).abs() < 0.5 && (long[2] - short[2]).abs() < 0.5, "{size:?}: {short:?} {long:?}");
    }
}

/// The line of who works is the last thing in the talk, and the first word takes its place: who stands
/// over it does not move, and the spinner stood where the face of the answer comes.
#[test]
fn nothing_moves_when_the_first_word_comes() {
    for (size, code) in [(WIDE, true), (PHONE, true), ((1440.0, 900.0), false), (PHONE, false)] {
        let mut s = if code { State::default() } else { scene(crew::group_writing_two_scene) };
        if code {
            group_tab(&mut s, crew::group_writing_two_scene);
            s.session.host = Some(crate::host::Host::quiet());
        }
        let mut rt = runtime_with(s, size);
        update(&mut rt, |_| {});
        let (over, mia) = ("crew-group-turn-t-raka", "crew-group-turn-t-mia");
        assert!(present(&rt, "crew-group-works-t-mia") && !present(&rt, mia), "{size:?} {code}");
        let (before, block) = (rect(&rt, over), rect(&rt, "crew-group-at-work"));
        update(&mut rt, |s| {
            let live = json!([{"turnId": "t-mia", "from": 0, "text": "The first two chats are answered."}]);
            s.crew_room_watched("group:shop-team", &json!({"groupId": "shop-team", "entries": [], "live": live}), true);
        });
        assert!(!present(&rt, "crew-group-at-work"), "{size:?} {code}: nobody works without words");
        find(&rt, mia, "The first two chats");
        let (after, row) = (rect(&rt, over), rect(&rt, mia));
        // On a phone the last answer has room for Copy, from before its first word.
        assert!((before[1] - after[1]).abs() < 3.0, "{size:?} {code}: {before:?} {after:?}");
        assert!((block[1] - row[1]).abs() < 3.0 && (block[3] - row[3]).abs() < 3.0, "{size:?} {code}: {block:?} {row:?}");
    }
}

/// Where a teammate looked is over what they say, and not before they say anything.
#[test]
fn where_somebody_looked_comes_with_their_first_word() {
    for size in [(1440.0, 900.0), PHONE] {
        let mut rt = runtime_with(scene(crew::group_writing_two_scene), size);
        let looked = turn(4, "t-mia", "Mia", &json!({"state": "running", "finishedAt": null, "rev": 9, "lookedIn": [{"kind": "personal"}]}));
        let hears = |rt: &mut Runtime<State>, delta: serde_json::Value| update(rt, |s| s.crew_room_watched("group:shop-team", &delta, true));
        hears(&mut rt, json!({"groupId": "shop-team", "entries": [looked]}));
        let words = "Mia looked in Mia's chat with you";
        assert!(!says(&rt, words), "{size:?}");
        let live = json!([{"turnId": "t-mia", "from": 0, "text": "The first two chats are answered."}]);
        hears(&mut rt, json!({"groupId": "shop-team", "entries": [], "live": live}));
        let row = "crew-group-turn-t-mia";
        assert!(find(&rt, row, words).rect[1] < find(&rt, row, "The first two chats").rect[1], "{size:?}");
    }
}
