//! A long talk of Crew lays out only the rows near what shows, and nobody can tell: it follows its
//! end, every row is there once it is scrolled to, and what is read stays where it is.

use client::link::Status;
use rune::Runtime;
use serde_json::{Value, json};

use super::words_cost::{CHAT, DESKTOP, GROUP, PHONE, Talk, answer, comes, pieces, talk};
use crate::State;
use crate::crew_rooms_tests::{rect, rest, room_delta, says, update_in_place};
use crate::tests::{present, runtime_with};

const BOTH: [Talk; 2] = [Talk::Chat, Talk::Group];
const SIZES: [(f32, f32); 2] = [DESKTOP, PHONE];

fn open(of: Talk, messages: usize, size: (f32, f32)) -> Runtime<State> {
    let mut rt = runtime_with(talk(of, messages), size);
    rest(&mut rt);
    rt
}

/// The key of the row with the `n`th message.
fn row(of: Talk, n: usize) -> String {
    match of {
        Talk::Group if n.is_multiple_of(2) => format!("crew-group-message-m{n}"),
        Talk::Group => format!("crew-group-turn-t{n}"),
        _ => format!("crew-message-turn:r{n}"),
    }
}

fn ends(rt: &Runtime<State>, of: Talk) -> bool {
    let talk = if of == Talk::Group { model::crew_rooms::scope(GROUP) } else { CHAT.to_owned() };
    rt.scroll_at_bottom(&ui::chat::scroll_key(&talk)).expect("a talk that scrolls")
}

/// Scroll by `dy`, up when it is over 0, over the middle of the talk.
fn wheel(rt: &mut Runtime<State>, size: (f32, f32), dy: f32) {
    rt.wheel(size.0 * 0.55, size.1 * 0.45, dy);
    rt.frame(0.016);
}

/// The message in the upper half of the view, and where it begins.
fn read(rt: &Runtime<State>, of: Talk, messages: usize, size: (f32, f32)) -> (String, f32) {
    let keys: Vec<String> = (0..messages).map(|n| row(of, n)).collect();
    let in_view = |e: &rune::ElementInfo| !e.exiting && (100.0..size.1 * 0.6).contains(&e.rect[1]) && keys.iter().any(|key| e.key.as_deref() == Some(key));
    let row = rt.elements().into_iter().find(in_view).expect("a message in view");
    (row.key.expect("its key"), row.rect[1])
}

fn stays(rt: &Runtime<State>, (key, y): &(String, f32), why: &str) {
    let now = rect(rt, key)[1];
    assert!((now - y).abs() <= 1.0, "{why}: {key} was at {y} and is at {now}");
}

#[test]
fn a_long_talk_lays_out_no_more_than_a_shorter_one() {
    for size in SIZES {
        for of in BOTH {
            let nodes = [40, 300].map(|messages| {
                let mut rt = open(of, messages, size);
                update_in_place(&mut rt, |s| comes(s, of, 0, "Ninety bags "));
                assert!(says(&rt, "Ninety bags") && ends(&rt, of));
                rt.stats.layout_total_nodes
            });
            assert!(nodes[1] < nodes[0] * 5 / 4, "{of:?} at {size:?}: {nodes:?}");
        }
    }
}

#[test]
fn a_row_far_away_is_there_once_it_is_scrolled_to() {
    for size in SIZES {
        for of in BOTH {
            let mut rt = open(of, 60, size);
            assert!(ends(&rt, of) && !present(&rt, &row(of, 0)));
            for _ in 0..400 {
                if present(&rt, &row(of, 0)) && rect(&rt, &row(of, 0))[1] > 0.0 {
                    break;
                }
                wheel(&mut rt, size, 120.0);
            }
            rest(&mut rt);
            assert!(rect(&rt, &row(of, 0))[1] > 0.0 && !present(&rt, &row(of, 59)), "{of:?} at {size:?}");
            for _ in 0..400 {
                if ends(&rt, of) {
                    break;
                }
                wheel(&mut rt, size, -120.0);
            }
            rest(&mut rt);
            assert!(ends(&rt, of) && present(&rt, &row(of, 59)), "{of:?} at {size:?}");
        }
    }
}

/// The rows above were never laid out, so how high they are is not known while it is scrolled.
#[test]
fn a_long_talk_goes_as_far_as_it_is_scrolled() {
    for size in SIZES {
        for of in BOTH {
            let mut rt = open(of, 120, size);
            for step in 0..30 {
                let (key, before) = read(&rt, of, 120, size);
                wheel(&mut rt, size, 40.0);
                rest(&mut rt);
                let went = rect(&rt, &key)[1] - before;
                assert!((went - 40.0).abs() <= 1.0, "{of:?} at {size:?}, step {step}: {went}");
            }
        }
    }
}

#[test]
fn the_persons_message_does_not_move_when_the_first_words_come() {
    for size in SIZES {
        for of in BOTH {
            let mut rt = open(of, 300, size);
            let key = row(of, if of == Talk::Group { 299 } else { 300 });
            let stood = (key.clone(), rect(&rt, &key)[1]);
            rt.update(|s, _| comes(s, of, 0, "Ninety "));
            for _ in 0..20 {
                rt.frame(0.016);
                stays(&rt, &stood, "the first word");
            }
        }
    }
}

#[test]
fn what_is_read_in_the_middle_stays_while_words_come_and_a_card_comes_and_goes() {
    for size in SIZES {
        for of in BOTH {
            let mut rt = open(of, 300, size);
            for _ in 0..40 {
                wheel(&mut rt, size, 120.0);
            }
            rest(&mut rt);
            assert!(!ends(&rt, of), "it is read further up");
            let seen = read(&rt, of, 300, size);
            let text = answer(200);
            let mut at = 0;
            for piece in pieces(&text) {
                rt.update(|s, _| comes(s, of, at, piece));
                rt.frame(0.016);
                stays(&rt, &seen, "a piece");
                at += piece.encode_utf16().count();
            }
            // All rows are laid out while a card waits.
            update_in_place(&mut rt, |s| {
                super::super::approval_scenes::supported(s);
                s.crew_ui.approvals.apply(&asks()).expect("a request");
            });
            assert!(present(&rt, &row(of, 0)), "{of:?}: the card is in the talk");
            stays(&rt, &seen, "a card that comes");
            update_in_place(&mut rt, |s| {
                s.crew_ui.approvals.apply(&json!({"requests": []})).expect("none");
            });
            stays(&rt, &seen, "a card that goes");
            assert!(!present(&rt, &row(of, 0)));
        }
    }
}

/// Raka asks in his chat and in his turn.
fn asks() -> Value {
    let mut request = super::super::approval_scenes::request("perm", "raka", CHAT, 1, "wants to post", "mcp__instagram__publish_post", "instagram", Some("Gayo Wine, 20% off."), Some("public_posting"));
    request["turnId"] = json!("crew-now");
    json!({"requests": [request]})
}

/// Under a turn that was stopped is empty room, so that nothing moves. It is as high as before while
/// rows above are laid out for the first time.
#[test]
fn the_room_under_a_stopped_turn_does_not_move_a_talk_that_is_scrolled() {
    for size in SIZES {
        let mut rt = open(Talk::Group, 300, size);
        let seen = read(&rt, Talk::Group, 300, size);
        let now = crate::ids::now_ms();
        let stopped = json!({"state": "stopped", "text": null, "createdAt": now, "startedAt": now, "finishedAt": now});
        let turn = super::super::room_scenes::turn(900, "now", "Raka", &stopped);
        update_in_place(&mut rt, |s| s.apply(room_delta(&json!([turn]))));
        stays(&rt, &seen, "the end of the turn");
        for step in 1..=12 {
            wheel(&mut rt, size, 8.0);
            rest(&mut rt);
            let went = rect(&rt, &seen.0)[1] - seen.1;
            assert!((went - 8.0 * step as f32).abs() <= 1.0, "step {step} at {size:?}: {went}");
        }
    }
}

/// What of a kept answer is not in its words. Rune draws each kept part again in a test, and says when
/// it came out different.
#[test]
fn kept_words_show_the_names_the_faces_and_the_theme_of_now() {
    fn bima(s: &mut State) -> &mut model::crew::CrewMemberView {
        s.crew.members.iter_mut().find(|m| m.id == "bima").expect("Bima")
    }
    let changes: [fn(&mut State); 5] = [
        |s| s.dark = !s.dark,
        |s| bima(s).name = "Bimo".into(),
        |s| bima(s).name = "Bima".into(),
        |s| drop(bima(s).rest.insert("avatar".into(), json!(model::crew_face::Face::default().encode()))),
        |s| s.crew.members.retain(|m| m.id != "bima"),
    ];
    for of in BOTH {
        let mut rt = open(of, 10, DESKTOP);
        update_in_place(&mut rt, |s| {
            s.session.status = Status::Live;
            comes(s, of, 0, &answer(120));
        });
        for (n, change) in changes.iter().enumerate() {
            update_in_place(&mut rt, change);
            let stale: Vec<String> = rune::memo::region_warnings().into_iter().filter(|w| w.contains("md-")).collect();
            assert!(stale.is_empty(), "{of:?}, change {n}: {stale:?}");
        }
    }
}
