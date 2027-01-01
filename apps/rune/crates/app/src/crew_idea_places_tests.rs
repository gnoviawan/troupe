//! A press on Start reaches the idea the person aimed at, whatever happens to the rows above it.

use rune::{Key, KeyEvent, Mods, Runtime, TouchPhase};
use serde_json::{Value, json};

use crate::State;
use crate::crew::idea_places::IdeaPlaces;
use crate::crew::initiative::{Answer, Said};
use crate::crew_initiative_tests::{DESKTOP, frame, idea, in_state, open, rect, starts, text_of, update, wait, with};
use crate::crew_routines_tests::answer;
use crate::tests::present;

/// Tall enough for the ideas, which are the last thing on a phone's page.
const PHONE: (f32, f32) = (390.0, 1800.0);

fn of(id: &str, member: &str) -> Value {
    let mut value = idea(id);
    value["memberId"] = json!(member);
    value
}

fn ideas() -> [Value; 3] {
    [idea("a"), of("b", "raka"), of("c", "bima")]
}

/// Three ideas of three members and nothing else that waits.
fn three(size: (f32, f32)) -> Runtime<State> {
    let mut s = with(&ideas());
    s.crew_ui.approvals.apply(&json!({"requests": []})).expect("no requests");
    open(s, size)
}

/// The same place, to what layout can tell apart.
fn stands(rt: &Runtime<State>, key: &str, place: [f32; 4]) -> bool {
    rect(rt, key).iter().zip(place).all(|(now, then)| (now - then).abs() < 0.5)
}

fn middle([x, y, w, h]: [f32; 4]) -> (f32, f32) {
    (x + w / 2.0, y + h / 2.0)
}

fn press(rt: &mut Runtime<State>, (x, y): (f32, f32)) {
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    rt.frame(0.016);
}

fn tap_at(rt: &mut Runtime<State>, (x, y): (f32, f32), clock: f64) {
    rt.touch(1, TouchPhase::Started, x, y, clock);
    rt.frame(0.016);
    rt.touch(1, TouchPhase::Ended, x, y, clock + 0.05);
    rt.frame(0.016);
    rt.frame(0.016);
}

fn started(rt: &Runtime<State>) -> Vec<Value> {
    starts(&rt.state).into_iter().map(|(_, sent, _)| sent["ideaId"].clone()).collect()
}

fn put_away(s: &mut State) {
    s.answer_idea("a", Answer::Dismiss);
    answer(s, "crew_idea_answer", Ok(json!({"idea": in_state("a", "dismissed")})));
}

/// The pointer waits on the second idea's Start while `change` takes the first one away.
fn the_next_start_stays(what: &str, line: &str, change: impl Fn(&mut State)) {
    for size in [DESKTOP, PHONE] {
        let mut rt = three(size);
        let place = rect(&rt, "crew-idea-start-b");
        let (x, y) = middle(place);
        rt.pointer_move(x, y);
        update(&mut rt, &change);
        assert!(stands(&rt, "crew-idea-start-b", place), "{what}: at once, {size:?}");
        assert_eq!(text_of(&rt, "crew-idea-note-a").as_deref(), Some(line), "{what}");
        wait(&mut rt, 30.0);
        assert!(stands(&rt, "crew-idea-start-b", place), "{what}: after its time, {size:?}");
        press(&mut rt, (x, y));
        assert_eq!(started(&rt), ["b"], "{what}: the press starts the idea it was aimed at");
        rt.pointer_move(5.0, 5.0);
        wait(&mut rt, 0.1);
        assert!(!present(&rt, "crew-idea-a"), "{what}: the row goes once the pointer left");
        assert!(rect(&rt, "crew-idea-start-c")[1] > 0.0);
    }
}

#[test]
fn putting_an_idea_away_moves_no_start() {
    the_next_start_stays("put away", "Put away", put_away);
}

#[test]
fn an_idea_that_runs_out_moves_no_start() {
    the_next_start_stays("expired", "This idea is gone", |s| {
        frame(s, &[in_state("a", "expired"), of("b", "raka"), of("c", "bima")]);
    });
    the_next_start_stays("removed", "This idea is gone", |s| frame(s, &ideas()[1..]));
}

#[test]
fn an_idea_answered_elsewhere_moves_no_start() {
    the_next_start_stays("elsewhere", "Already answered on another device", |s| {
        frame(s, &[in_state("a", "started"), of("b", "raka"), of("c", "bima")]);
    });
}

#[test]
fn letting_a_member_go_moves_no_start() {
    the_next_start_stays("let go", "This idea is gone", |s| s.crew.members.retain(|m| m.id != "leo"));
    the_next_start_stays("refused", "This idea is gone", |s| {
        s.start_idea("a", "Go");
        answer(s, "crew_idea_start", Err(("not_found", "no crew member is named leo")));
        s.session.sync.sent.clear();
    });
}

#[test]
fn a_member_hired_again_brings_only_what_the_host_lists() {
    let mut rt = three(DESKTOP);
    let leo = rt.state.crew.members.iter().find(|m| m.id == "leo").expect("Leo").clone();
    update(&mut rt, |s| s.crew.members.retain(|m| m.id != "leo"));
    assert_eq!(rt.state.crew_ui.initiative.note("a"), Some(Said::Gone));
    update(&mut rt, |s| {
        s.crew.members.push(leo);
        frame(s, &[of("d", "leo"), of("b", "raka"), of("c", "bima")]);
    });
    assert!(!present(&rt, "crew-idea-start-a"), "an idea of the hire that ended");
    assert!(present(&rt, "crew-idea-start-d"));
    wait(&mut rt, 11.0);
    assert!(!present(&rt, "crew-idea-a"));
}

#[test]
fn a_row_that_just_moved_takes_no_press() {
    let mut rt = three(DESKTOP);
    let end = rect(&rt, "crew-idea-start-a");
    update(&mut rt, put_away);
    let before = rect(&rt, "crew-idea-start-b");
    wait(&mut rt, 11.0);
    let after = rect(&rt, "crew-idea-start-b");
    assert!(after[1] < before[1], "nobody was at the list, so the rows closed up");
    press(&mut rt, middle(after));
    assert!(started(&rt).is_empty(), "the row still glides: that press was aimed at what was there before");
    wait(&mut rt, 0.3);
    let place = middle(rect(&rt, "crew-idea-start-b"));
    press(&mut rt, place);
    assert!(started(&rt).is_empty(), "it came to its place less than half a second ago");
    wait(&mut rt, 0.6);
    assert!(stands(&rt, "crew-idea-start-b", end), "the glide took it to the first row's place");
    press(&mut rt, middle(end));
    assert_eq!(started(&rt), ["b"]);
}

#[test]
fn a_finger_keeps_the_rows_for_ten_seconds() {
    let mut rt = three(PHONE);
    let place = rect(&rt, "crew-idea-start-b");
    let away = middle(rect(&rt, "crew-idea-dismiss-a"));
    tap_at(&mut rt, away, 0.0);
    update(&mut rt, |s| answer(s, "crew_idea_answer", Ok(json!({"idea": in_state("a", "dismissed")}))));
    assert!(stands(&rt, "crew-idea-start-b", place), "the line is as high as the row was");
    wait(&mut rt, 8.0);
    // Reading on: a tap on the words answers nothing, and the finger is still there.
    let words = middle(rect(&rt, "crew-idea-title-b"));
    tap_at(&mut rt, words, 9.0);
    wait(&mut rt, 6.0);
    assert!(stands(&rt, "crew-idea-start-b", place), "the line had its time, the touch had not");
    tap_at(&mut rt, middle(place), 16.0);
    assert_eq!(started(&rt), ["b"]);
    wait(&mut rt, 11.0);
    assert!(!present(&rt, "crew-idea-a"));
}

#[test]
fn a_finger_on_a_row_that_just_moved_starts_nothing() {
    let mut rt = three(PHONE);
    let end = rect(&rt, "crew-idea-start-a");
    update(&mut rt, put_away);
    wait(&mut rt, 11.0);
    let after = middle(rect(&rt, "crew-idea-start-b"));
    tap_at(&mut rt, after, 12.0);
    assert!(started(&rt).is_empty(), "the row still glides");
    wait(&mut rt, 0.3);
    let place = middle(rect(&rt, "crew-idea-start-b"));
    tap_at(&mut rt, place, 13.0);
    assert!(started(&rt).is_empty(), "it came to its place less than half a second ago");
    wait(&mut rt, 0.6);
    assert!(stands(&rt, "crew-idea-start-b", end), "the glide took it to the first row's place");
    tap_at(&mut rt, middle(end), 14.0);
    assert_eq!(started(&rt), ["b"]);
}

#[test]
fn leaving_today_ends_the_lines() {
    let mut rt = three(DESKTOP);
    let (x, y) = middle(rect(&rt, "crew-idea-start-b"));
    rt.pointer_move(x, y);
    update(&mut rt, put_away);
    update(&mut rt, |s| s.open_crew_member("raka"));
    update(&mut rt, |s| s.open_crew_page(model::crew::CrewPage::Today));
    assert!(!present(&rt, "crew-idea-a"));
    assert!(present(&rt, "crew-idea-b"));
}

#[test]
fn a_press_that_began_on_a_row_that_just_moved_starts_nothing() {
    let mut rt = three(DESKTOP);
    update(&mut rt, put_away);
    wait(&mut rt, 11.0);
    let (x, y) = middle(rect(&rt, "crew-idea-start-b"));
    rt.pointer_down(x, y);
    rt.frame(0.016);
    rt.frame(0.7);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert!(started(&rt).is_empty(), "the press counts from when it went down");
}

#[test]
fn a_double_click_on_undo_starts_nothing() {
    let mut rt = three(DESKTOP);
    let [start, _, width, _] = rect(&rt, "crew-idea-start-a");
    update(&mut rt, put_away);
    let undo = rect(&rt, "crew-idea-undo-a");
    assert!(undo[0] > start && undo[0] < start + width, "the two buttons share a place");
    let point = ((undo[0] + start + width) / 2.0, middle(undo).1);
    press(&mut rt, point);
    update(&mut rt, |s| answer(s, "crew_idea_answer", Ok(json!({"idea": idea("a")}))));
    assert!(present(&rt, "crew-idea-start-a"));
    press(&mut rt, point);
    assert!(started(&rt).is_empty(), "the second click was for Undo too");
    wait(&mut rt, 0.6);
    press(&mut rt, point);
    assert_eq!(started(&rt), ["a"]);
}

#[test]
fn an_undo_from_another_device_starts_nothing_either() {
    let mut rt = three(DESKTOP);
    let start = middle(rect(&rt, "crew-idea-start-a"));
    update(&mut rt, put_away);
    update(&mut rt, |s| frame(s, &ideas()));
    press(&mut rt, start);
    assert!(started(&rt).is_empty());
}

/// Tab until the focus is in the element `key`, or until it is not.
fn tab_until(rt: &mut Runtime<State>, key: &str, inside: bool) {
    for _ in 0..120 {
        rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
        rt.frame(0.016);
        let mut within = false;
        rt.update_if(|_, tx| {
            within = tx.focus_within(key);
            false
        });
        if within == inside {
            return;
        }
    }
    panic!("the focus never came to {key}, or never left it");
}

#[test]
fn the_keyboards_focus_keeps_the_line() {
    let mut rt = three(DESKTOP);
    update(&mut rt, put_away);
    tab_until(&mut rt, "crew-idea-undo-a", true);
    wait(&mut rt, 30.0);
    assert!(present(&rt, "crew-idea-undo-a"), "it is still being read");
    tab_until(&mut rt, "crew-ideas", false);
    wait(&mut rt, 0.1);
    assert!(!present(&rt, "crew-idea-a"));
}

#[test]
fn start_takes_a_press_right_after_a_scroll() {
    let mut s = with(&["a", "b", "c", "d", "e", "f"].map(idea));
    s.crew_ui.approvals.apply(&json!({"requests": []})).expect("no requests");
    let (width, height) = (1440.0, 360.0);
    let mut rt = open(s, (width, height));
    let before = rect(&rt, "crew-idea-start-a")[1];
    let [x, _, _, _] = rect(&rt, "crew-idea-title-a");
    for _ in 0..10 {
        rt.wheel(x + 10.0, height / 2.0, -40.0);
        rt.frame(0.016);
    }
    let moved = before - rect(&rt, "crew-idea-start-a")[1];
    assert!(moved > 20.0, "the page scrolled by {moved}");
    let places = ["a", "b", "c", "d", "e", "f"].map(|id| (id, middle(rect(&rt, &format!("crew-idea-start-{id}")))));
    let (id, place) = places.into_iter().find(|(_, (_, y))| (120.0..height - 40.0).contains(y)).expect("a Start in view");
    press(&mut rt, place);
    assert_eq!(started(&rt), [id]);
}

#[test]
fn a_scroll_is_not_a_move() {
    let mut places = IdeaPlaces::default();
    places.page_at(100.0, 0.0);
    places.row_at("a", 300.0, 70.0, 0.0);
    let pressed_at = |places: &mut IdeaPlaces, now: f64| {
        places.press(false, true, now);
        places.just_moved("a")
    };
    assert!(pressed_at(&mut places, 0.4), "it only just appeared");
    assert!(!pressed_at(&mut places, 0.5));
    places.page_at(40.0, 5.0);
    places.row_at("a", 240.0, 70.0, 5.0);
    assert!(!pressed_at(&mut places, 5.1), "the page scrolled under it");
    places.row_at("a", 180.0, 70.0, 6.0);
    assert!(pressed_at(&mut places, 6.4));
    places.back("a", 8.0);
    assert!(pressed_at(&mut places, 8.1), "other buttons stand in the same place");
    assert_eq!(places.height("a"), Some(70.0));
}

#[test]
fn a_finger_that_scrolls_is_still_there() {
    let mut places = IdeaPlaces::default();
    places.page_at(100.0, 0.0);
    assert!(!places.held(0.0));
    places.press(true, true, 1.0);
    places.page_at(60.0, 9.0);
    assert_eq!(places.touch_ends(18.0), Some(19.0));
    assert!(!places.held(19.0));
    places.at_list(true, false);
    assert!(!places.held(19.0), "a lifted finger does not hover");
    places.press(false, false, 20.0);
    assert!(places.held(20.0));
}
