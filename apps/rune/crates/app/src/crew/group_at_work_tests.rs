//! Those who are at it in a group and did not write yet: one line at the end of the talk, which opens to
//! a row for each. Who answers leaves it, and the answer takes the place.

use std::collections::BTreeSet;

use rune::{ElementInfo, Runtime};
use serde_json::{Value, json};

use super::{FOLD, READS, ROW, STOP, TOGGLE};
use crate::crew::code_scenes::group_tab;
use crate::crew::deciding_scenes::{self as scenes, order};
use crate::crew::group_transcript::{ENTRIES, place};
use crate::crew::room_scenes::{message, show, turn};
use crate::crew_rooms_tests::{at_end, rect, rest, scene, update, update_in_place};
use crate::crew_routines_tests::{answer, calls};
use crate::tests::{present, runtime_with, tap};
use crate::{State, crew};

#[path = "group_at_work_still_tests.rs"]
mod still;

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const SMALL: (f32, f32) = (320.0, 640.0);
const STEPS: &str = "crew_turn_steps";
type Scene = fn(&mut State);

fn live(of: Scene) -> State {
    let mut s = scene(of);
    s.session.status = client::link::Status::Live;
    s.session.sync.sent.clear();
    s
}

fn drawn(of: Scene, size: (f32, f32)) -> Runtime<State> {
    let mut rt = runtime_with(live(of), size);
    update(&mut rt, |_| {});
    rt
}

/// What the host tells of the group next.
fn hears(s: &mut State, entries: &[Value], words: &[(&str, &str)]) {
    let live: Vec<Value> = words.iter().map(|(turn, text)| json!({"turnId": turn, "from": 0, "text": text})).collect();
    s.crew_room_watched("group:shop-team", &json!({"groupId": "shop-team", "entries": entries, "live": live}), true);
}

/// When the second message of [`long`] came, and when it was read.
const SECOND: i64 = 1_797_674_820_000;
const READ: i64 = SECOND + 1_000;

/// A newer copy of the turn of one who heard the message `request`.
fn heard(seq: i64, name: &str, request: &str, fields: &Value) -> Value {
    let mut turn = turn(seq, &format!("t-{}", name.to_lowercase()), name, &json!({"mayPass": true, "requestId": request}));
    if request == "m2" {
        (turn["createdAt"], turn["startedAt"]) = (json!(READ), json!(READ));
        turn["finishedAt"] = json!(READ + 1_000 + seq);
    }
    for (key, value) in fields.as_object().expect("fields") {
        turn[key] = value.clone();
    }
    turn
}

fn runs(rev: i64) -> Value {
    json!({"rev": rev, "state": "running", "finishedAt": null})
}

fn quiet(rev: i64) -> Value {
    json!({"rev": rev, "quiet": true})
}

/// What stands in the talk, by key and from the top.
fn rows(rt: &Runtime<State>) -> Vec<String> {
    let talk = ["crew-group-message-", "crew-group-turn-", "crew-group-stopped-", ROW];
    let mut rows: Vec<ElementInfo> = rt.elements().into_iter().filter(|e| !e.exiting).collect();
    rows.retain(|e| e.key.as_deref().is_some_and(|key| key == ROW || talk[..3].iter().any(|of| key.starts_with(of))));
    rows.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    let mut keys: Vec<String> = rows.into_iter().filter_map(|e| e.key).collect();
    keys.dedup();
    keys
}

fn in_row(rt: &Runtime<State>, row: &str, words: &str) -> Option<[f32; 4]> {
    let mut all = rt.elements().into_iter().filter(|e| !e.exiting && e.path.contains(row));
    all.find(|e| e.text.as_deref().is_some_and(|text| text.contains(words))).map(|e| e.rect)
}

/// What the line of those who read says to who cannot see it.
fn reads(rt: &Runtime<State>) -> Option<String> {
    rt.elements().into_iter().find(|e| !e.exiting && e.role == "status" && e.path.contains(READS)).and_then(|e| e.label)
}

/// How many things turn in the block, without the light over the words. One that is held still stands at its begin.
fn loops(rt: &mut Runtime<State>) -> usize {
    rt.frame(0.1);
    rt.elements().iter().filter(|e| !e.exiting && e.path.contains(ROW) && !e.path.contains("shimmer") && e.loop_phase.is_some_and(|at| at > 0.0)).count()
}

/// How many elements in the block have a key that begins so.
fn count(rt: &Runtime<State>, key: &str) -> usize {
    rt.elements().iter().filter(|e| !e.exiting && e.path.contains(ROW) && e.key.as_deref().is_some_and(|one| one.starts_with(key))).count()
}

#[test]
fn those_who_read_a_message_are_one_line_with_one_stop() {
    for (of, name, people) in [
        (scenes::three as Scene, "Nina, Raka and Mia are reading", 3),
        (scenes::two, "Nina and Mia are reading", 2),
        (scenes::many, "Nina, Raka, Mia, Bima, Leo, Sari, Dimas and Wulan are reading", 8),
        (scenes::three_code, "Nina, Raka and Mia are reading", 3),
        (scenes::many_code, "Nina, Raka, Mia, Bima, Leo, Sari, Dimas and Wulan are reading", 8),
    ] {
        for size in [DESKTOP, PHONE, SMALL] {
            let rt = drawn(of, size);
            assert_eq!(rows(&rt), ["crew-group-message-m1", ROW], "{size:?}");
            assert_eq!(reads(&rt).as_deref(), Some(name), "{size:?}");
            let faces = count(&rt, "face-");
            assert!(faces == people.min(5) || size == SMALL && people == 8 && faces >= 2, "{size:?}: {faces}");
            let words = in_row(&rt, READS, "reading").expect("the words");
            // Two of the eight have no place yet.
            let counts = if people == 8 { "6 reading, 2 waiting".to_owned() } else { format!("{people} reading") };
            assert!(in_row(&rt, READS, if size == DESKTOP { name } else { "reading" }).is_some(), "{size:?}: all names have room");
            assert!(size != SMALL || people == 2 || in_row(&rt, READS, &counts).is_some(), "{size:?}: {counts}");
            let stop = rect(&rt, STOP);
            assert!(stop[0] + stop[2] <= size.0, "{size:?}: {stop:?}");
            assert!(words[0] + words[2] <= stop[0] + 1.0, "{size:?}: {words:?} {stop:?}");
            assert!(words[3] < 30.0, "{size:?} {name}: one line of words, {words:?}");
            assert_eq!(count(&rt, "crew-group-skip-"), 0, "{size:?}: one button for all");
        }
    }
}

/// Nobody reads while all of them wait for a place.
#[test]
fn who_waits_for_another_job_is_named_in_words() {
    let waits = json!({"state": "queued", "waiting": "busy", "waitsFor": "host", "startedAt": null, "finishedAt": null});
    let mut rt = drawn(scenes::two, DESKTOP);
    update(&mut rt, |s| hears(s, &[heard(2, "Nina", "m1", &with(&waits, 20)), heard(4, "Mia", "m1", &with(&waits, 21))], &[]));
    assert!(in_row(&rt, ROW, "Nina and Mia read it when another job is done").is_some());
    assert_eq!(loops(&mut rt), 0, "nothing turns while nobody does anything");
    update(&mut rt, |s| hears(s, &[heard(2, "Nina", "m1", &runs(22))], &[]));
    assert_eq!((reads(&rt).as_deref(), loops(&mut rt)), (Some("Nina and Mia are reading"), 1));
}

fn with(fields: &Value, rev: i64) -> Value {
    let mut out = fields.clone();
    out["rev"] = json!(rev);
    out
}

/// One for all lines, and none where motion is reduced.
#[test]
fn one_spinner_says_that_it_goes_on() {
    for (of, size) in [(scenes::three as Scene, DESKTOP), (order::many, DESKTOP), (order::many, PHONE), (order::many_code, DESKTOP), (order::some, SMALL)] {
        for still in [false, true] {
            let mut rt = drawn(of, size);
            rt.set_system_reduced_motion(still);
            update(&mut rt, |_| {});
            assert_eq!(loops(&mut rt), usize::from(!still), "{size:?} {still}");
            assert_eq!(present(&rt, "shimmer-band"), !still, "{size:?} {still}: nor does the light go over the words");
        }
    }
}

/// The lines stand under each other: who, what and how long.
#[test]
fn the_lines_of_the_block_are_in_line() {
    for (of, size) in [(order::many_open as Scene, DESKTOP), (order::many_open, PHONE), (order::many_open, SMALL), (order::some_code, DESKTOP), (order::some_code, PHONE)] {
        let mut rt = drawn(of, size);
        if opened(&rt) == (0, 0) {
            press_line(&mut rt);
        }
        let of_all = |key: &str| -> Vec<[f32; 4]> {
            let all = rt.elements().into_iter().filter(|e| !e.exiting && e.path.contains(ROW));
            all.filter(|e| e.key.as_deref() == Some(key)).map(|e| e.rect).collect()
        };
        let (does, times) = (of_all("does"), of_all("time"));
        assert!(!does.is_empty() && !times.is_empty(), "{size:?}");
        assert!(does.iter().all(|rect| (rect[0] - does[0][0]).abs() < 0.5), "{size:?}: {does:?}");
        let end = |rect: &[f32; 4]| rect[0] + rect[2];
        assert!(times.iter().all(|rect| (end(rect) - end(&times[0])).abs() < 0.5), "{size:?}: {times:?}");
        assert!(times.iter().chain(&does).all(|rect| end(rect) <= size.0), "{size:?}");
    }
}

fn toggle(rt: &Runtime<State>) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(TOGGLE))
}

/// Press the line, and let it open or close.
fn press_line(rt: &mut Runtime<State>) {
    tap(rt, TOGGLE);
    update(rt, |_| {});
}

/// How many rows are open, of those who work and those who wait.
fn opened(rt: &Runtime<State>) -> (usize, usize) {
    (count(rt, "crew-group-works-"), count(rt, "crew-group-waits-t"))
}

#[test]
fn one_line_says_what_all_do_and_opens_a_row_for_each() {
    for (of, size) in [(order::many as Scene, DESKTOP), (order::many, PHONE), (order::many, SMALL), (order::many_code, DESKTOP), (order::many_code, PHONE)] {
        let mut rt = drawn(of, size);
        let line = toggle(&rt).expect("the line");
        assert_eq!(line.label.as_deref(), Some("Raka, Bima, Mia and Leo are working, Nina and Sari are waiting"), "{size:?}");
        let words = if size == DESKTOP { "Raka, Bima, Mia and Leo are working, 2 waiting" } else { "4 working, 2 waiting" };
        let drawn = in_row(&rt, TOGGLE, words).unwrap_or_else(|| panic!("{size:?}: {words}"));
        assert!(drawn[0] + drawn[2] <= rect(&rt, "chevron")[0], "{size:?}: whole, {drawn:?}");
        assert!(size == DESKTOP || line.rect[3] >= 44.0, "{size:?}: a finger has room, {:?}", line.rect);
        assert_eq!(opened(&rt), (0, 0), "{size:?}");

        press_line(&mut rt);
        assert_eq!(opened(&rt), (4, 2), "{size:?}");
        assert!(in_row(&rt, ROW, "busy in Launch").is_some() && in_row(&rt, ROW, "waits for another job to end").is_some(), "{size:?}");
        if size != DESKTOP {
            let [_, _, w, h] = rect(&rt, "crew-group-skip-t-nina");
            assert!(w >= 44.0 && h >= 44.0, "{size:?}: a finger has room, {w} {h}");
        }
        let (after, spinner) = (toggle(&rt).expect("the line").rect, rect(&rt, "mark"));
        assert_eq!([after[0], after[2], after[3]], [line.rect[0], line.rect[2], line.rect[3]], "{size:?}: nothing in it moves");
        assert!((spinner[1] - after[1]).abs() < 0.5, "{size:?}: the spinner is beside the line");
        press_line(&mut rt);
        assert_eq!(opened(&rt), (0, 0), "{size:?}");
    }
}

/// On the smallest phone the words that count are whole, and faces make the room for them.
#[test]
fn the_smallest_phone_counts_in_words_that_are_whole() {
    for (of, words) in [(order::many as Scene, "4 working, 2 waiting"), (order::many_code, "4 working, 2 waiting"), (order::some, "3 at work, 1 waiting")] {
        let rt = drawn(of, SMALL);
        assert!(in_row(&rt, TOGGLE, words).is_some(), "{words}");
        assert!((2..5).contains(&count(&rt, "face-")), "{words}");
        assert!(toggle(&rt).and_then(|line| line.label).is_some_and(|label| label.contains("Raka") && label.contains("Nina")), "{words}");
    }
}

/// There is nothing to open, so nothing says so, and the line has what a row would have.
#[test]
fn one_line_alone_has_no_chevron() {
    let waits = json!({"state": "queued", "waiting": "busy", "waitsFor": {"place": null}, "startedAt": null, "finishedAt": null, "rev": 30});
    for size in [DESKTOP, PHONE, SMALL] {
        let mut rt = drawn(order::one_done, size);
        assert!(toggle(&rt).is_none() && !present(&rt, "chevron") && in_row(&rt, ROW, "Raka is reading").is_some(), "{size:?}: one works");
        assert_eq!(count(&rt, "time"), 1, "{size:?}: and how long");
        let reads = drawn(scenes::three, size);
        assert!(toggle(&reads).is_none() && present(&reads, STOP) && in_row(&reads, READS, if size == DESKTOP { "Nina, Raka and Mia are reading" } else { "3 reading" }).is_some(), "{size:?}: all read");
        update(&mut rt, |s| hears(s, &[turn(2, "t-raka", "Raka", &waits)], &[]));
        assert!(toggle(&rt).is_none() && present(&rt, "crew-group-skip-t-raka") && in_row(&rt, ROW, "busy in another chat").is_some(), "{size:?}: one waits");
    }
}

/// Six are at it. Who comes and goes does not close what the person opened, and the next time it is
/// closed again.
#[test]
fn it_stays_open_until_nobody_is_at_work() {
    for (of, size) in [(order::many as Scene, DESKTOP), (order::many, PHONE), (order::many_code, DESKTOP)] {
        let mut rt = drawn(of, size);
        press_line(&mut rt);
        let ends = |seq: i64, name: &str| turn(seq, &format!("t-{}", name.to_lowercase()), name, &json!({"rev": 20 + seq, "text": "Done."}));
        update(&mut rt, |s| hears(s, &[ends(3, "Bima")], &[]));
        assert_eq!(opened(&rt), (3, 2), "{size:?}: an answer leaves it open");
        update(&mut rt, |s| hears(s, &[ends(4, "Mia"), ends(5, "Leo"), ends(6, "Nina"), ends(7, "Sari")], &[]));
        assert!(toggle(&rt).is_none() && present(&rt, "crew-group-works-t-raka"), "{size:?}: one line");
        let more = |seq: i64, name: &str| turn(seq, &format!("t-{}-2", name.to_lowercase()), name, &runs(seq + 30));
        update(&mut rt, |s| hears(s, &[more(8, "Bima")], &[]));
        assert_eq!(opened(&rt), (2, 0), "{size:?}: and open when there is more again");
        let last = [ends(2, "Raka"), turn(8, "t-bima-2", "Bima", &json!({"rev": 50, "text": "Done."}))];
        update(&mut rt, |s| hears(s, &last, &[]));
        assert!(!present(&rt, ROW), "{size:?}");
        update(&mut rt, |s| hears(s, &[more(9, "Mia"), more(10, "Leo")], &[]));
        assert!(toggle(&rt).is_some_and(|line| line.expanded == Some(false)) && opened(&rt) == (0, 0), "{size:?}: closed the next time");
    }
}

/// The keys that Tab stops at, until it has been everywhere.
fn tab_stops(rt: &mut Runtime<State>) -> BTreeSet<String> {
    let mut stops = BTreeSet::new();
    for _ in 0..120 {
        rt.key(rune::KeyEvent { key: rune::Key::Tab, mods: rune::Mods::default() });
        rt.frame(0.016);
        stops.extend(rt.elements().into_iter().filter(|e| e.focused).filter_map(|e| e.key));
    }
    stops
}

#[test]
fn stop_and_skip_are_on_the_way_of_tab_only_while_it_is_open() {
    let buttons = [STOP, "crew-group-skip-t-nina"].map(str::to_owned);
    let mut rt = drawn(order::some, DESKTOP);
    let stops = tab_stops(&mut rt);
    assert!(stops.contains(TOGGLE) && !buttons.iter().any(|key| stops.contains(key)), "{stops:?}");
    press_line(&mut rt);
    let stops = tab_stops(&mut rt);
    assert!(stops.contains(TOGGLE) && buttons.iter().all(|key| stops.contains(key)), "{stops:?}");
}

/// How high the whole talk is drawn, each 120th of a second from now.
fn heights(rt: &mut Runtime<State>, frames: usize, mut each: impl FnMut(&Runtime<State>)) -> Vec<f32> {
    let one = |_| {
        rt.frame(1.0 / 120.0);
        each(rt);
        high(rt)
    };
    (0..frames).map(one).collect()
}

fn high(rt: &Runtime<State>) -> f32 {
    rt.presented(ENTRIES).expect("the talk").0[3]
}

fn click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

/// The way every fold of Code opens: 250 ms, out and back, and another press turns it round.
#[test]
fn it_opens_and_closes_as_the_folds_in_code_do() {
    for (of, size) in [(order::many as Scene, DESKTOP), (order::many, PHONE), (order::many_code, DESKTOP)] {
        let mut rt = drawn(of, size);
        let (low, ends) = (high(&rt), |all: &[f32]| all[all.len() - 1]);
        click(&mut rt, TOGGLE);
        let opens = heights(&mut rt, 48, |_| {});
        let top = ends(&opens);
        let way = top - low;
        assert!(way > 100.0 && opens[0] < low + way * 0.2, "{size:?}: {low} {opens:?}");
        assert!(opens.windows(2).all(|two| two[1] >= two[0] - 0.01) && top - opens[29] < way * 0.05, "{size:?}: {low} {opens:?}");
        click(&mut rt, TOGGLE);
        let closes = heights(&mut rt, 10, |_| {});
        let half = ends(&closes);
        assert!(half > low + 1.0 && half < top - 1.0, "{size:?}: {low} {closes:?}");
        click(&mut rt, TOGGLE);
        let back = heights(&mut rt, 48, |_| {});
        assert!((back[0] - half).abs() < way * 0.25 && (ends(&back) - top).abs() < 0.5, "{size:?}: it turns round where it is, {half} {back:?}");
        click(&mut rt, TOGGLE);
        assert!((ends(&heights(&mut rt, 48, |_| {})) - low).abs() < 0.5, "{size:?}");
    }
}

/// With reduced motion, and while a card waits that the person is about to press.
#[test]
fn it_opens_at_once_where_nothing_may_move() {
    let asks = |s: &mut State| {
        order::asks(s);
        let more = turn(5, "t-nina", "Nina", &runs(40));
        s.crew_room_watched("group:shop-team", &json!({"groupId": "shop-team", "entries": [more]}), true);
    };
    for (of, still) in [(order::many as Scene, true), (asks as Scene, false)] {
        for size in [DESKTOP, PHONE] {
            let mut rt = drawn(of, size);
            rt.set_system_reduced_motion(still);
            crate::crew_approval_guard_tests::look(&mut rt);
            update(&mut rt, |_| {});
            let low = high(&rt);
            click(&mut rt, TOGGLE);
            let all = heights(&mut rt, 20, |_| {});
            assert!(all[1] > low + 20.0 && all[1..].iter().all(|high| (high - all[1]).abs() < 0.5), "{size:?} {still}: {all:?}");
        }
    }
}

/// Who is at the end of a long talk stays there on the way, and who reads further up sees nothing move.
#[test]
fn a_talk_stays_at_its_end_or_where_it_is_read_while_it_opens() {
    fn two(s: &mut State) {
        long(s, &[(4, "Mia"), (5, "Raka")]);
        hears(s, &[turn(6, "t-leo", "Leo", &json!({"rev": 9, "state": "running", "startedAt": READ, "finishedAt": null}))], &[]);
    }
    for (of, size) in [(two as Scene, DESKTOP), (two, PHONE), ((|s| group_tab(s, two)) as Scene, DESKTOP)] {
        let mut rt = in_place(of, size);
        click(&mut rt, TOGGLE);
        heights(&mut rt, 40, |rt| assert!(at_end(rt), "{size:?}"));
        click(&mut rt, TOGGLE);
        heights(&mut rt, 40, |rt| assert!(at_end(rt), "{size:?}"));
        rest(&mut rt);

        rt.wheel(size.0 * 0.55, size.1 * 0.45, 30.0);
        rest(&mut rt);
        assert!(!at_end(&rt), "{size:?}");
        let before = stands(&rt);
        click(&mut rt, TOGGLE);
        heights(&mut rt, 40, |rt| assert!((stands(rt)[1] - before[1]).abs() < 0.5, "{size:?}: {before:?} {:?}", stands(rt)));
    }
}

/// Ten are at it, and the talk is not pushed away for it.
#[test]
fn many_rows_scroll_in_their_own_place() {
    for (size, line) in [(DESKTOP, 28.0), (PHONE, 40.0)] {
        let mut rt = drawn(order::many, size);
        let more = (0..4).map(|n| turn(20 + n, &format!("t-more-{n}"), &format!("Ana {n}"), &runs(60 + n))).collect::<Vec<_>>();
        update(&mut rt, |s| hears(s, &more, &[]));
        press_line(&mut rt);
        assert_eq!(opened(&rt).0, 8, "{size:?}");
        assert!((rect(&rt, FOLD)[3] - 8.5 * line).abs() < 1.0, "{size:?}: {:?}", rect(&rt, FOLD));
    }
}

/// The steps of who works stay readable in Detailed, in the same block.
#[test]
fn detailed_has_the_steps_of_who_works_in_the_block() {
    for size in [DESKTOP, PHONE] {
        let rt = drawn(order::detailed, size);
        assert!(in_row(&rt, ROW, "last posts").is_some(), "{size:?}");
        let mut simple = drawn(order::both_work, size);
        press_line(&mut simple);
        assert!(in_row(&simple, ROW, "last posts").is_none(), "{size:?}: and Simple does not");
        let mut alone = live(order::one_done);
        alone.crew.detailed = true;
        let rt = runtime_with(alone, size);
        assert!(in_row(&rt, ROW, "last posts").is_some() && toggle(&rt).is_none(), "{size:?}: one who works alone has them too");
    }
}

/// Bima was asked after Raka and is done first.
#[test]
fn an_answer_takes_its_place_when_it_is_sent_and_who_works_stays_under_it() {
    let (raka, bima) = ("crew-group-turn-t-raka", "crew-group-turn-t-bima");
    for size in [DESKTOP, PHONE] {
        assert_eq!(rows(&drawn(order::both_work, size)), ["crew-group-message-m1", ROW], "{size:?}");
        let first = drawn(order::one_done, size);
        assert_eq!(rows(&first), ["crew-group-message-m1", bima, ROW], "{size:?}");
        assert!(present(&first, "crew-group-works-t-raka"));
        assert_eq!(rows(&drawn(order::both_done, size)), ["crew-group-message-m1", bima, raka], "{size:?}");
    }
}

/// The card that asks stays where it is, and what is sent after it stands under it.
#[test]
fn an_answer_sent_while_somebody_asks_stands_under_the_card() {
    for (of, size) in [(order::asks as Scene, DESKTOP), (order::asks, PHONE), (order::asks_code, DESKTOP)] {
        let rt = drawn(of, size);
        assert_eq!(rows(&rt), ["crew-group-message-m1", "crew-group-turn-t-raka", "crew-group-turn-t-bima", ROW], "{size:?}");
        assert!(!present(&rt, "crew-group-works-t-raka"), "who waits for the person does nothing now");
    }
}

#[test]
fn who_begins_to_write_has_a_row_and_who_begins_to_work_a_line() {
    let mut rt = drawn(scenes::three, DESKTOP);
    update(&mut rt, |s| hears(s, &[], &[("t-raka", "The post is ")]));
    assert_eq!(rows(&rt), ["crew-group-message-m1", "crew-group-turn-t-raka", ROW]);
    assert_eq!(reads(&rt).as_deref(), Some("Nina and Mia are reading"));
    assert!(in_row(&rt, "crew-group-turn-t-raka", "The post is").is_some());

    // The host does not tell of a first step, so the steps of all three are asked for.
    update(&mut rt, |s| {
        s.crew_rooms_tick();
    });
    let asked: Vec<String> = calls(&rt.state, STEPS).into_iter().filter_map(|call| Some(call.1["turnId"].as_str()?.to_owned())).collect();
    let others: BTreeSet<&str> = asked.iter().map(String::as_str).collect();
    assert_eq!(others, BTreeSet::from(["t-mia", "t-nina"]), "Raka writes already");
    let step = json!({"id": "s1", "title": "Sheets · read Stok", "kind": "read", "status": "in_progress", "startedAt": 1});
    update(&mut rt, |s| answer(s, STEPS, Ok(json!({"steps": [step]}))));
    // The last one that was asked about works, and the other one still reads.
    press_line(&mut rt);
    let (who, works) = if asked[1] == "t-mia" { ("Nina is reading", "t-mia") } else { ("Mia is reading", "t-nina") };
    assert!(present(&rt, &format!("crew-group-works-{works}")));
    assert_eq!(reads(&rt).as_deref(), Some(who));
    update(&mut rt, |s| {
        s.crew_rooms_tick();
    });
    assert_eq!(calls(&rt.state, STEPS).len(), 2, "not again at once");
    assert!(rt.state.next_look_at_steps().is_some());
}

#[test]
fn one_answer_of_three_is_all_that_stays() {
    for (size, before, after) in [
        (DESKTOP, scenes::three as Scene, scenes::one_answered as Scene),
        (PHONE, scenes::three, scenes::one_answered),
        (DESKTOP, scenes::three_code, scenes::one_answered_code),
    ] {
        let mut rt = drawn(before, size);
        let done = rt.state.crew_ui.rooms.group("shop-team").expect("the room").room.turns().count();
        assert_eq!(done, 3, "Bima had nothing to say");
        update(&mut rt, |s| hears(s, &[], &[("t-raka", "The post is ")]));
        let text = "The post for Friday 10:00 is ready. I still need a photo of the new bag by Thursday.";
        let end = [heard(2, "Nina", "m1", &quiet(11)), heard(3, "Raka", "m1", &json!({"rev": 12, "text": text})), heard(4, "Mia", "m1", &quiet(13))];
        update(&mut rt, |s| hears(s, &end, &[]));
        assert_eq!(rows(&rt), ["crew-group-message-m1", "crew-group-turn-t-raka"], "{size:?}");
        assert!(rt.state.next_look_at_steps().is_none(), "nobody is looked at any more");
        // No hole where the others stood: it is as if only Raka had been asked.
        let only = drawn(after, size);
        let row = |rt: &Runtime<State>| [rect(rt, "crew-group-message-m1"), rect(rt, "crew-group-turn-t-raka")].map(|[x, _, w, h]| [x, w, h]);
        let gap = |rt: &Runtime<State>| rect(rt, "crew-group-turn-t-raka")[1] - rect(rt, "crew-group-message-m1")[1];
        assert_eq!(row(&rt), row(&only), "{size:?}");
        assert!((gap(&rt) - gap(&only)).abs() < 0.5, "{size:?}: {} {}", gap(&rt), gap(&only));
    }
}

const OLD: &str = "Last week in short. ";

/// What the person wrote later than the first message.
fn wrote(seq: i64, id: &str, text: &str, at: i64) -> Value {
    let mut message = message(text, &json!([]));
    for (key, value) in [("id", json!(id)), ("seq", json!(seq)), ("rev", json!(seq)), ("at", json!(at))] {
        message[key] = value;
    }
    message
}

/// A talk that is longer than the window, at whose end `names` read a second message.
fn long(s: &mut State, names: &[(i64, &str)]) {
    let asks = wrote(3, "m2", "And what is open for Sunday?", SECOND);
    let mut entries = vec![message("@Bima how was last week?", &json!(["bima"])), turn(2, "t-old", "Bima", &json!({"text": OLD.repeat(400)})), asks];
    entries.extend(names.iter().map(|(seq, name)| heard(*seq, name, "m2", &runs(*seq))));
    show(s, &entries, names.len() as u32);
}

fn one(s: &mut State) {
    long(s, &[(4, "Mia")]);
}

fn three(s: &mut State) {
    long(s, &[(4, "Mia"), (5, "Raka"), (6, "Nina")]);
}

fn one_code(s: &mut State) {
    group_tab(s, one);
}

/// The same after so many messages that only those near the view are laid out.
fn far(s: &mut State, names: &[(i64, &str)]) {
    let old = (1..=60).map(|n| wrote(n, &format!("f{n}"), &format!("Order {n} is packed."), SECOND - (61 - n) * 60_000));
    let asks = wrote(61, "m2", "And what is open for Sunday?", SECOND);
    let reads = names.iter().map(|(seq, name)| heard(*seq, name, "m2", &runs(*seq)));
    show(s, &old.chain([asks]).chain(reads).collect::<Vec<_>>(), names.len() as u32);
}

fn far_one(s: &mut State) {
    far(s, &[(62, "Mia")]);
}

fn far_three(s: &mut State) {
    far(s, &[(62, "Mia"), (63, "Raka"), (64, "Nina")]);
}

fn far_one_code(s: &mut State) {
    group_tab(s, far_one);
}

fn far_three_code(s: &mut State) {
    group_tab(s, far_three);
}

fn in_place(of: Scene, size: (f32, f32)) -> Runtime<State> {
    let mut rt = runtime_with(live(of), size);
    rest(&mut rt);
    assert!(at_end(&rt), "it opens at its end");
    rt
}

fn stands(rt: &Runtime<State>) -> [f32; 4] {
    rect(rt, "crew-group-message-m2")
}

/// The row is as high as an answer without words yet, so nothing over it moves when it gives its place
/// away at the end of a talk.
#[test]
fn nothing_moves_when_the_first_word_takes_the_row() {
    let scenes = [one as Scene, one_code, far_one, far_one_code];
    for (of, size) in scenes.into_iter().flat_map(|of| [(of, DESKTOP), (of, PHONE)]) {
        let mut rt = in_place(of, size);
        let (before, row) = (stands(&rt), rect(&rt, ROW));
        update_in_place(&mut rt, |s| hears(s, &[], &[("t-mia", "Only the milk.")]));
        assert!(!present(&rt, ROW));
        let (after, first) = (stands(&rt), rect(&rt, "crew-group-turn-t-mia"));
        assert!((before[1] - after[1]).abs() < 3.0, "{size:?}: {before:?} {after:?}");
        assert!((row[1] - first[1]).abs() < 3.0 && (row[3] - first[3]).abs() < 3.0, "{size:?}: {row:?} {first:?}");
    }
}

/// It is a row like the others there: nothing of it is laid out or changes while it is out of view,
/// and a jump to its place finds it as it was.
#[test]
fn a_long_talk_has_the_row_at_its_end_and_only_there() {
    let scope = model::crew_rooms::scope("shop-team");
    for (of, size) in [(far_three as Scene, DESKTOP), (far_three, PHONE), (far_three_code, DESKTOP), (far_three_code, PHONE)] {
        let mut rt = in_place(of, size);
        assert!(!present(&rt, "crew-group-message-f1"), "{size:?}: only the rows near the view are laid out");
        assert_eq!(reads(&rt).as_deref(), Some("Mia, Raka and Nina are reading"), "{size:?}");
        assert_eq!(loops(&mut rt), 1, "{size:?}");
        let row = rect(&rt, ROW);
        for _ in 0..400 {
            if present(&rt, "crew-group-message-f1") {
                break;
            }
            rt.wheel(size.0 * 0.55, size.1 * 0.45, 120.0);
            rt.frame(0.016);
        }
        rest(&mut rt);
        assert!(present(&rt, "crew-group-message-f1") && !present(&rt, ROW), "{size:?}");
        assert_eq!(loops(&mut rt), 0, "{size:?}");
        // Somebody decides while it is out of view.
        update_in_place(&mut rt, |s| hears(s, &[heard(63, "Raka", "m2", &quiet(70))], &[]));
        rt.update(|_, tx| tx.scroll_key_to(place(&scope, ROW), 0.0));
        rest(&mut rt);
        assert!(at_end(&rt), "{size:?}");
        assert_eq!((reads(&rt).as_deref(), loops(&mut rt)), (Some("Mia and Nina are reading"), 1), "{size:?}");
        let again = rect(&rt, ROW);
        assert!((row[1] - again[1]).abs() < 1.0 && row[3] == again[3], "{size:?}: {row:?} {again:?}");
    }
}

#[test]
fn nothing_moves_when_nobody_answers_and_the_lead_steps_in() {
    for size in [DESKTOP, PHONE] {
        let mut rt = in_place(three, size);
        let before = stands(&rt);
        for (seq, name, rev) in [(4, "Mia", 20), (5, "Raka", 21), (6, "Nina", 22)] {
            update_in_place(&mut rt, |s| hears(s, &[heard(seq, name, "m2", &quiet(rev))], &[]));
            assert!((before[1] - stands(&rt)[1]).abs() < 0.5, "{size:?} {name}: {before:?} {:?}", stands(&rt));
        }
        assert!(!present(&rt, ROW), "nobody decides any more");
        let steps_in = turn(7, "t-steps-in", "Nina", &json!({"rev": 23, "requestId": "m2", "state": "running", "createdAt": READ + 9_000, "startedAt": READ + 9_000, "finishedAt": null}));
        update_in_place(&mut rt, |s| hears(s, &[steps_in], &[]));
        assert!(present(&rt, "crew-group-works-t-steps-in"));
        assert!((before[1] - stands(&rt)[1]).abs() < 3.0, "{size:?}: {before:?} {:?}", stands(&rt));
    }
}

/// The answer before has no Copy for that moment, which would push the message down on a phone.
#[test]
fn nothing_moves_when_all_who_decide_are_stopped() {
    for size in [DESKTOP, PHONE] {
        let mut rt = in_place(three, size);
        let before = stands(&rt);
        let all = [(4, "Mia"), (5, "Raka"), (6, "Nina")].map(|(seq, name)| heard(seq, name, "m2", &json!({"rev": 20 + seq, "state": "stopped"})));
        update_in_place(&mut rt, |s| hears(s, &all, &[]));
        assert!(present(&rt, "crew-group-stopped-t-mia"));
        assert!((before[1] - stands(&rt)[1]).abs() < 3.0, "{size:?}: {before:?} {:?}", stands(&rt));
    }
}

/// The room for Copy is under what stands last, and not between two who answer.
#[test]
fn a_phone_has_no_hole_between_two_who_answer() {
    let mut rt = drawn(scenes::two_answer, PHONE);
    let gap = |rt: &Runtime<State>, over: &str, under: &str| {
        let [_, y, _, h] = rect(rt, over);
        let end = in_row(rt, over, "photo of the new bag").or_else(|| in_row(rt, over, "46 regulars")).map_or(y + h, |[_, y, _, h]| y + h);
        rect(rt, under)[1] - end
    };
    let (raka, mia) = ("crew-group-turn-t-raka", "crew-group-turn-t-mia");
    assert!(gap(&rt, raka, mia) < 30.0 && gap(&rt, mia, ROW) < 30.0, "{} {}", gap(&rt, raka, mia), gap(&rt, mia, ROW));
    update(&mut rt, |s| hears(s, &[heard(2, "Nina", "m1", &quiet(20))], &[]));
    assert!(gap(&rt, raka, mia) < 30.0, "{}", gap(&rt, raka, mia));
}

fn stop_of(rt: &Runtime<State>) -> Vec<Value> {
    calls(&rt.state, "crew_turn_stop").into_iter().map(|call| call.1).collect()
}

#[test]
fn one_press_stops_all_who_decide() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(scenes::three, size);
        tap(&mut rt, STOP);
        assert_eq!(stop_of(&rt), [json!({"requestId": "m1"})], "{size:?}: and nobody steps in for them");
        tap(&mut rt, STOP);
        assert_eq!(stop_of(&rt).len(), 1, "{size:?}: once");
        let stopped = json!({"rev": 20, "state": "stopped"});
        let all = [(2, "Nina"), (3, "Raka"), (4, "Mia")].map(|(seq, name)| heard(seq, name, "m1", &stopped));
        update(&mut rt, |s| hears(s, &all, &[]));
        assert_eq!(rows(&rt), ["crew-group-message-m1", "crew-group-stopped-t-nina"], "{size:?}");
        assert!(in_row(&rt, "crew-group-stopped-t-nina", "Nina, Raka and Mia were stopped before the end.").is_some());
    }
}

/// They hear a second message while they still read the first one: two turns each, and one face.
#[test]
fn who_reads_two_messages_stands_in_the_row_once() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(scenes::three, size);
        let again = |seq: i64, name: &str| heard(seq, name, "m2", &json!({"id": format!("t-{}-2", name.to_lowercase()), "state": "queued", "startedAt": null, "finishedAt": null}));
        let second = wrote(6, "m2", "And who closes up?", SECOND);
        update(&mut rt, |s| hears(s, &[second, again(7, "Nina"), again(8, "Raka"), again(9, "Mia")], &[]));
        assert_eq!((reads(&rt).as_deref(), count(&rt, "face-")), (Some("Nina, Raka and Mia are reading"), 3), "{size:?}");
        tap(&mut rt, STOP);
        assert_eq!(stop_of(&rt), [json!({"requestId": "m1"}), json!({"requestId": "m2"})], "{size:?}: for both");
    }
}

/// Who was stopped after the first step has a row with it, until somebody tries it again.
#[test]
fn trying_again_takes_the_place_of_who_was_stopped_after_a_step() {
    for (of, size) in [(scenes::three as Scene, DESKTOP), (scenes::three, PHONE), (scenes::three_code, DESKTOP)] {
        let mut rt = drawn(of, size);
        update(&mut rt, |s| {
            s.crew_rooms_tick();
        });
        let asked = calls(&rt.state, STEPS).pop().expect("the steps of one");
        let id = asked.1["turnId"].as_str().expect("their turn").to_owned();
        let (seq, name) = [(2, "Nina"), (3, "Raka"), (4, "Mia")].into_iter().find(|(_, name)| id == format!("t-{}", name.to_lowercase())).expect("one of the three");
        let step = json!({"id": "s1", "title": "Sheets · read Stok", "kind": "read", "status": "completed", "startedAt": 1});
        update(&mut rt, |s| answer(s, STEPS, Ok(json!({"steps": [step]}))));
        update(&mut rt, |s| hears(s, &[heard(seq, name, "m1", &json!({"rev": 20, "state": "stopped"}))], &[]));
        let old = format!("crew-group-turn-{id}");
        assert_eq!(rows(&rt), ["crew-group-message-m1", old.as_str(), ROW], "{size:?}");
        let again = turn(9, "t-again", name, &json!({"rev": 21, "retryOf": id, "state": "running", "finishedAt": null}));
        update(&mut rt, |s| hears(s, &[again], &[]));
        assert_eq!(rows(&rt), ["crew-group-message-m1", ROW], "{size:?}: one line for both");
        press_line(&mut rt);
        assert!(present(&rt, "crew-group-works-t-again"), "{size:?}");
    }
}

/// Delete names who works, and nobody who only reads a message.
#[test]
fn who_only_reads_is_not_said_to_work_when_the_group_is_deleted() {
    for size in [DESKTOP, PHONE] {
        let mut s = live(scenes::three);
        s.open_group_about("shop-team");
        s.crew_ui.groups.delete = Some("shop-team".into());
        let mut rt = runtime_with(s, size);
        let asks = |rt: &Runtime<State>| rt.elements().into_iter().filter(|e| !e.exiting).find_map(|e| e.text.filter(|text| text.contains("Work under way here stops."))).expect("the question");
        assert!(asks(&rt).starts_with("Work under way"), "{size:?}: {}", asks(&rt));
        update(&mut rt, |s| hears(s, &[], &[("t-raka", "The post is ")]));
        assert!(asks(&rt).starts_with("Raka is working in it now."), "{size:?}: {}", asks(&rt));
    }
}

#[test]
fn who_writes_already_goes_on_when_the_others_are_stopped() {
    let mut rt = drawn(scenes::three, DESKTOP);
    update(&mut rt, |s| hears(s, &[], &[("t-raka", "The post is ")]));
    tap(&mut rt, STOP);
    assert_eq!(stop_of(&rt), [json!({"turnId": "t-nina"}), json!({"turnId": "t-mia"})]);
}

#[test]
fn who_cannot_stop_has_no_button() {
    let mut s = live(scenes::three);
    s.device_trust.list.current_device_access = Some(troupe_protocol::ws::DeviceAccess::ViewOnly);
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, ROW) && !present(&rt, STOP));
}

/// They have read it by the time the next message goes, so that waits for nobody.
#[test]
fn who_only_reads_is_not_busy_under_the_box() {
    let works = |turn: Value| {
        let mut s = live(crew::group_empty_scene);
        s.crew_rooms_activity(&json!({"groups": [{"groupId": "shop-team", "running": 1, "lastAt": 1}], "handoffsRev": 1}));
        hears(&mut s, &[message("What is open?", &json!([])), turn], &[]);
        let rt = runtime_with(s, DESKTOP);
        rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|text| text.contains("Raka later")))
    };
    assert!(!works(heard(2, "Raka", "m1", &runs(2))));
    assert!(works(turn(2, "t-raka", "Raka", &runs(2))));
}

/// In the teammate's own chat of the group, in Crew and in Code.
#[test]
fn who_had_nothing_to_add_says_so_in_plain_words() {
    for (of, size) in [(crew::work_passed_scene as Scene, DESKTOP), (crew::work_passed_scene, PHONE), (crew::code_work_passed_scene, DESKTOP)] {
        let mut rt = drawn(of, size);
        let has = |rt: &Runtime<State>, words: &str| rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(words)));
        assert!(has(&rt, "Read it and had nothing to add") && !has(&rt, "<pass"), "{size:?}");
        // An AI writes the sign in more than one way.
        for sign in ["`<pass/>`", "<PASS/>", "< pass/>", "```xml\n<pass/>\n```"] {
            update(&mut rt, |s| {
                let messages = s.session.chat.acp.messages.get_mut("shop-raka").expect("the chat");
                messages.last_mut().expect("the answer").blocks = vec![json!({"type": "text", "text": sign})];
            });
            assert!(has(&rt, "Read it and had nothing to add") && !has(&rt, "pass"), "{size:?}: {sign}");
        }
        // While it comes, a part of the sign is no word of theirs either.
        update(&mut rt, |s| {
            let messages = s.session.chat.acp.messages.get_mut("shop-raka").expect("the chat");
            let last = messages.last_mut().expect("the answer");
            last.blocks = vec![json!({"type": "text", "text": "<pa"})];
            last.streaming = true;
        });
        assert!(!has(&rt, "<pa") && !has(&rt, "Read it and had nothing to add"), "{size:?}");
        // A reaction before the work is no answer, and one comes after it.
        let answers = |rt: &mut Runtime<State>, all: [&str; 2]| {
            update(rt, |s| {
                let messages = s.session.chat.acp.messages.get_mut("shop-raka").expect("the chat");
                messages.retain(|message| message.id != "more");
                let mut first = messages.pop().expect("the answer");
                first.streaming = false;
                let mut more = first.clone();
                (more.id, more.timestamp) = ("more".into(), first.timestamp + 1.0);
                for (message, text) in [(&mut first, all[0]), (&mut more, all[1])] {
                    message.blocks = vec![json!({"type": "text", "text": text})];
                }
                messages.extend([first, more]);
            });
        };
        answers(&mut rt, ["<react \u{1F44D}/>", "The lids are here."]);
        assert!(has(&rt, "The lids are here.") && !has(&rt, "nothing to add") && !has(&rt, "<react"), "{size:?}");
        answers(&mut rt, ["I look.", "<react \u{1F44D}/>"]);
        assert!(has(&rt, "Reacted \u{1F44D} and had nothing to add"), "{size:?}");
    }
}
