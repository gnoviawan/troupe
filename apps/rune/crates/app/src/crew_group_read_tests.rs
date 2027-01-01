//! A group says that something in it is unread, opens where that begins, and is read once somebody
//! has looked at its end. The host keeps the mark, for all devices.

use client::link::Status;
use client::ws::Output;
use model::crew::CrewPage;
use model::crew_rooms;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::WsWatchName;

use crate::crew_rooms_tests::{at_end, rect, rest, room_delta, says, scene, turn, update, update_in_place};
use crate::crew_routines_tests::{answer, calls};
use crate::sync::CLOSED;
use crate::tests::{present, runtime_with};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const GROUP: &str = "shop-team";
const READ: &str = "crew_group_mark_read";
const NEW: &str = "crew-talk-new";
/// When the talk of the scenes began.
const BEGAN: i64 = 1_797_674_520_000;

fn live(of: fn(&mut State)) -> State {
    let mut s = scene(of);
    s.session.status = Status::Live;
    s
}

/// What the app does in its frame at `now`, and what is drawn then. Nothing takes the talk to its
/// end here.
fn look(rt: &mut Runtime<State>, now: f64) {
    rt.update_if(|s, tx| {
        s.crew_groups_read_tick(now, tx);
        true
    });
    rest(rt);
}

/// The groups as the host has them now.
fn groups(read: i64, said: i64) -> Output {
    let state = json!({"groups": [
        {"groupId": GROUP, "running": 0, "lastAt": 1, "unread": said > read, "readRev": read, "saidRev": said},
    ], "handoffsRev": 1});
    Output::WatchState { watch: WsWatchName::Crew, scope: "groups".into(), state }
}

/// Raka says something that is read at `rev`.
fn says_more(rev: i64) -> Output {
    let at = crate::ids::now_ms() as i64;
    let fields = json!({"state": "done", "text": "One more thing.", "saidRev": rev, "startedAt": at, "finishedAt": at});
    room_delta(&json!([turn(&format!("t-{rev}"), rev, &fields)]))
}

/// An answer with more lines than a window has.
fn long(id: &str, rev: i64) -> Value {
    let lines = (1..=48).map(|n| format!("- Crate {n}")).collect::<Vec<_>>().join("\n");
    let at = BEGAN + rev * 60_000;
    turn(id, rev, &json!({"state": "done", "text": lines, "saidRev": rev, "createdAt": at, "startedAt": at, "finishedAt": at}))
}

/// The group's newest page, as every watch of it brings one. There is more before it.
fn page(entries: &[Value]) -> Output {
    let state = json!({"groupId": GROUP, "entries": entries, "hasMore": true});
    Output::WatchState { watch: WsWatchName::Crew, scope: crew_rooms::scope(GROUP), state }
}

/// The talk stands at its "New" line, with more below than the window shows.
fn stands_at_new(rt: &Runtime<State>) {
    let (talk, new) = (rect(rt, "crew-group-transcript"), rect(rt, NEW));
    let below = new[1] - talk[1];
    assert!((0.0..=60.0).contains(&below) && !at_end(rt), "near the top: {new:?} in {talk:?}");
}

fn to_the_end(rt: &mut Runtime<State>) {
    rt.update_if(|_, tx| {
        tx.scroll_to_bottom_instant(ui::chat::scroll_key(&crew_rooms::scope(GROUP)));
        true
    });
    rest(rt);
}

fn up(rt: &mut Runtime<State>) {
    for _ in 0..8 {
        rt.wheel(800.0, 400.0, 120.0);
        rt.frame(0.016);
    }
    rest(rt);
    assert!(!at_end(rt), "it is read further up");
}

/// The points this window told the host.
fn told(s: &State) -> Vec<i64> {
    let sent = calls(s, READ).into_iter();
    sent.map(|(_, payload, _)| {
        assert_eq!(payload["groupId"], GROUP);
        payload["rev"].as_i64().expect("a point")
    })
    .collect()
}

fn answered(rev: i64) -> Result<Value, (&'static str, &'static str)> {
    Ok(json!({"groupId": GROUP, "readRev": rev}))
}

#[test]
fn the_new_stands_where_the_host_says_in_a_window_that_never_had_the_group_open() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(scene(crew::group_unread_scene), size);
        look(&mut rt, 1.0);
        let new = rect(&rt, NEW);
        let (before, after) = (rect(&rt, "crew-group-turn-t-nina"), rect(&rt, "crew-group-turn-t-bima"));
        assert!(before[1] < new[1] && new[1] < after[1], "{before:?} {new:?} {after:?}");
        assert!(!rt.state.session.chat.reader.is_away(&crew_rooms::scope(GROUP)), "all of it fits, so the end shows too");
    }
}

#[test]
fn the_scene_shows_the_line_without_a_look() {
    let rt = runtime_with(scene(crew::group_new_line_scene), DESKTOP);
    assert!(rect(&rt, NEW)[1] < rect(&rt, "crew-group-turn-t-bima")[1]);
}

#[test]
fn a_long_talk_opens_where_the_new_begins_and_is_not_read_before_its_end() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(live(crew::group_unread_long_scene), size);
        for tick in 1..7 {
            look(&mut rt, f64::from(tick));
            stands_at_new(&rt);
        }
        assert!(told(&rt.state).is_empty(), "its end was not in view");
        to_the_end(&mut rt);
        look(&mut rt, 10.0);
        look(&mut rt, 10.3);
        assert_eq!(told(&rt.state), [4]);
        assert!(present(&rt, NEW), "the line stays");
    }
}

#[test]
fn the_line_stays_while_the_talk_is_open_until_the_person_writes() {
    let mut rt = runtime_with(live(crew::group_unread_scene), DESKTOP);
    look(&mut rt, 1.0);
    look(&mut rt, 1.3);
    update(&mut rt, |s| {
        answer(s, READ, answered(4));
        s.apply(groups(4, 4));
        s.apply(says_more(9));
    });
    look(&mut rt, 2.0);
    let (new, first) = (rect(&rt, NEW), rect(&rt, "crew-group-turn-t-bima"));
    assert!(new[1] < first[1], "read, and more came: it is where it was");
    assert_eq!(told(&rt.state), [4, 9]);

    // On this device or on another.
    let at = crate::ids::now_ms() as i64;
    let own = json!({"kind": "message", "id": "m2", "seq": 10, "rev": 10, "at": at, "text": "Thanks!", "mentions": []});
    update(&mut rt, |s| s.apply(room_delta(&json!([own]))));
    look(&mut rt, 3.0);
    assert!(says(&rt, "Thanks!") && !present(&rt, NEW));
}

#[test]
fn a_talk_that_was_read_opens_without_the_line() {
    let mut s = scene(crew::group_unread_scene);
    s.apply(groups(4, 4));
    let mut rt = runtime_with(s, DESKTOP);
    look(&mut rt, 1.0);
    assert!(!present(&rt, NEW));
}

/// A page from before can be old, so the line waits for the new one.
#[test]
fn a_talk_that_is_opened_again_waits_for_its_page() {
    let mut s = live(crew::group_unread_scene);
    s.open_crew_page(CrewPage::Today);
    s.crew_rooms_tick();
    s.open_crew_page(CrewPage::Group { id: GROUP.into() });
    s.crew_rooms_tick();
    let mut rt = runtime_with(s, DESKTOP);
    look(&mut rt, 1.0);
    look(&mut rt, 1.3);
    assert!(!present(&rt, NEW) && told(&rt.state).is_empty());
    let entries = [turn("t-bima", 3, &json!({"state": "done", "text": "It is enough.", "saidRev": 3}))];
    let state = json!({"groupId": GROUP, "entries": entries, "hasMore": false});
    let state = Output::WatchState { watch: WsWatchName::Crew, scope: crew_rooms::scope(GROUP), state };
    update(&mut rt, |s| s.apply(state));
    look(&mut rt, 2.0);
    assert!(present(&rt, NEW));
}

#[test]
fn a_group_is_read_once_its_end_was_in_view() {
    let mut rt = runtime_with(live(crew::group_unread_scene), DESKTOP);
    look(&mut rt, 1.0);
    assert!(told(&rt.state).is_empty(), "not in the frame it opens in");
    look(&mut rt, 1.3);
    look(&mut rt, 1.6);
    assert_eq!(told(&rt.state), [4], "once");
    update(&mut rt, |s| answer(s, READ, answered(4)));
    update(&mut rt, |s| {
        s.open_crew_page(CrewPage::Today);
    });
    look(&mut rt, 2.0);
    assert!(!present(&rt, "crew-rail-group-shop-team-unread"), "its row says so before the next list");
    assert!(present(&rt, "crew-rail-group-month-end-unread"), "nobody looked at the other");
}

#[test]
fn a_group_behind_another_window_stays_unread() {
    let mut s = live(crew::group_unread_scene);
    s.notify.focused = false;
    let mut rt = runtime_with(s, DESKTOP);
    for now in 1..5 {
        look(&mut rt, f64::from(now));
    }
    assert!(told(&rt.state).is_empty());
    // More comes while nobody looks, and the line stays at the first of it.
    update(&mut rt, |s| {
        s.apply(says_more(9));
        s.apply(groups(2, 9));
    });
    look(&mut rt, 5.0);
    assert!(rect(&rt, NEW)[1] < rect(&rt, "crew-group-turn-t-bima")[1]);
    update(&mut rt, |s| s.notify.focused = true);
    look(&mut rt, 6.0);
    assert!(told(&rt.state).is_empty(), "a glance is no reading");
    look(&mut rt, 6.3);
    assert_eq!(told(&rt.state), [9]);
}

#[test]
fn a_talk_with_something_over_it_is_not_read() {
    type Case = (&'static str, fn(&mut State), fn(&mut State));
    let cases: [Case; 6] = [
        ("About this group", |s| s.open_group_about(GROUP), State::close_group_about),
        ("Settings", |s| s.open_settings(None), State::close_settings),
        ("the name sheet", |s| s.edit_crew_member(Some("raka")), |s| s.crew_ui.editor = None),
        ("New group", State::new_group, State::close_new_group),
        ("the archived groups", |s| s.crew_ui.groups.archived_open = true, |s| s.crew_ui.groups.archived_open = false),
        ("the question before a group is deleted", |s| s.crew_ui.groups.delete = Some(GROUP.into()), |s| s.crew_ui.groups.delete = None),
    ];
    for size in [DESKTOP, PHONE] {
        for (name, open, close) in cases {
            let mut rt = runtime_with(live(crew::group_unread_scene), size);
            update(&mut rt, open);
            look(&mut rt, 1.0);
            look(&mut rt, 2.0);
            assert!(told(&rt.state).is_empty(), "{name} is over it at {size:?}");
            update(&mut rt, close);
            look(&mut rt, 3.0);
            look(&mut rt, 3.3);
            assert_eq!(told(&rt.state), [4], "{name} is closed at {size:?}");
        }
    }
}

/// What came while something lay over the talk is what one sees first after that.
#[test]
fn a_long_answer_under_settings_or_about_is_gone_to() {
    type Case = (fn(&mut State), fn(&mut State));
    let cases: [Case; 2] =
        [(|s| s.open_settings(None), State::close_settings), (|s| s.open_group_about(GROUP), State::close_group_about)];
    for (open, close) in cases {
        for size in [DESKTOP, PHONE] {
            let mut rt = runtime_with(read_to_its_end(), size);
            look(&mut rt, 1.0);
            update_in_place(&mut rt, open);
            look(&mut rt, 2.0);
            update_in_place(&mut rt, |s| s.apply(room_delta(&json!([long("t-5", 5)]))));
            look(&mut rt, 3.0);
            update_in_place(&mut rt, close);
            look(&mut rt, 4.0);
            look(&mut rt, 5.0);
            stands_at_new(&rt);
            assert!(told(&rt.state).is_empty());
        }
    }
}

/// The talk of the scene, of which this device has nothing left to read.
fn read_to_its_end() -> State {
    let mut s = live(crew::group_unread_scene);
    s.apply(groups(4, 4));
    s
}

#[test]
fn a_long_answer_behind_another_window_is_gone_to() {
    let mut rt = runtime_with(read_to_its_end(), DESKTOP);
    look(&mut rt, 1.0);
    update_in_place(&mut rt, |s| s.notify.focused = false);
    for rev in [5, 6] {
        update_in_place(&mut rt, |s| {
            s.apply(room_delta(&json!([long(&format!("t-{rev}"), rev)])));
            s.apply(groups(4, rev));
        });
        look(&mut rt, rev as f64);
    }
    update_in_place(&mut rt, |s| s.notify.focused = true);
    look(&mut rt, 7.0);
    look(&mut rt, 8.0);
    stands_at_new(&rt);
    assert!(rect(&rt, NEW)[1] < rect(&rt, "crew-group-turn-t-5")[1], "at the first of them");
    assert!(told(&rt.state).is_empty(), "their end was not in view");
}

/// The phone was locked until the link was gone. The app is in front again before the page is here.
#[test]
fn answers_from_while_the_link_was_lost_are_new() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(read_to_its_end(), size);
        look(&mut rt, 1.0);
        look(&mut rt, 2.0);
        assert!(!present(&rt, NEW) && at_end(&rt));
        update_in_place(&mut rt, |s| s.crew_ui.rooms.relink());
        look(&mut rt, 3.0);
        // The page can be here before the marks. Nothing is read by an old mark.
        update_in_place(&mut rt, |s| s.apply(page(&[long("t-raka", 4), long("t-5", 5), long("t-6", 6)])));
        look(&mut rt, 4.0);
        look(&mut rt, 5.0);
        assert!(told(&rt.state).is_empty() && at_end(&rt), "not before the marks are here");
        update_in_place(&mut rt, |s| s.apply(groups(4, 6)));
        look(&mut rt, 6.0);
        look(&mut rt, 7.0);
        stands_at_new(&rt);
        let (new, before) = (rect(&rt, NEW), rect(&rt, "crew-group-turn-t-raka"));
        assert!(before[1] < new[1] && new[1] < rect(&rt, "crew-group-turn-t-5")[1]);
        assert!(told(&rt.state).is_empty(), "their end was not in view");
        to_the_end(&mut rt);
        look(&mut rt, 8.0);
        look(&mut rt, 8.3);
        assert_eq!(told(&rt.state), [6]);
    }
}

#[test]
fn who_reads_further_up_is_not_moved_by_a_new_link() {
    let mut s = live(crew::group_unread_long_scene);
    s.apply(room_delta(&json!([long("t-raka", 4)])));
    s.apply(groups(4, 4));
    let mut rt = runtime_with(s, DESKTOP);
    look(&mut rt, 1.0);
    up(&mut rt);
    look(&mut rt, 2.0);
    let before = rect(&rt, "crew-group-turn-t-bima")[1];
    update_in_place(&mut rt, |s| {
        s.crew_ui.rooms.relink();
        s.apply(groups(4, 6));
        s.apply(page(&[long("t-raka", 4), long("t-5", 5), long("t-6", 6)]));
    });
    look(&mut rt, 3.0);
    look(&mut rt, 4.0);
    assert!((rect(&rt, "crew-group-turn-t-bima")[1] - before).abs() <= 1.0, "it stays where it is");
    assert!(rect(&rt, NEW)[1] < rect(&rt, "crew-group-turn-t-5")[1], "the line is there on the way down");
    assert!(told(&rt.state).is_empty());
}

/// The row where the new begins was never laid out: the talk has only those near its end.
#[test]
fn a_talk_opens_where_the_new_begins_far_above_its_end() {
    for size in [DESKTOP, PHONE] {
        let mut s = live(crew::group_empty_scene);
        s.apply(groups(10, 80));
        let entries: Vec<Value> = (1..=80).map(|rev| long(&format!("t-{rev}"), rev)).collect();
        s.apply(page(&entries));
        let mut rt = runtime_with(s, size);
        for tick in 1..5 {
            look(&mut rt, f64::from(tick));
        }
        stands_at_new(&rt);
        assert!(rect(&rt, NEW)[1] < rect(&rt, "crew-group-turn-t-11")[1] && !present(&rt, "crew-group-turn-t-80"), "{size:?}");
    }
}

fn press(rt: &mut Runtime<State>) {
    let [x, y, w, h] = rect(rt, "crew-group-transcript");
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    rest(rt);
}

/// The row that the top of the talk goes through, and where it begins.
fn top_row(rt: &Runtime<State>) -> (&'static str, f32) {
    let top = rect(rt, "crew-group-transcript")[1];
    let rows = ["crew-group-turn-t-nina", "crew-group-turn-t-bima", "crew-group-turn-t-raka"];
    let mut rows = rows.into_iter().map(|row| (row, rect(rt, row)));
    let (row, [_, y, ..]) = rows.find(|(_, [_, y, _, h])| y + h > top).expect("a row of the talk");
    (row, y)
}

/// It shows what is kept of it until its page comes.
#[test]
fn a_talk_that_was_touched_before_it_opened_stays_where_it_is() {
    type Case = (Option<fn(&mut Runtime<State>)>, bool);
    let cases: [Case; 3] = [(None, true), (Some(up), false), (Some(press), false)];
    for (touch, goes) in cases {
        let mut s = live(crew::group_unread_long_scene);
        s.apply(room_delta(&json!([long("t-raka", 4)])));
        s.open_crew_page(CrewPage::Today);
        s.crew_rooms_tick();
        s.open_crew_page(CrewPage::Group { id: GROUP.into() });
        s.crew_rooms_tick();
        let mut rt = runtime_with(s, DESKTOP);
        look(&mut rt, 1.0);
        assert!(!present(&rt, NEW));
        if let Some(touch) = touch {
            touch(&mut rt);
        }
        // The line can come under the row at the top, and what is under the line gives way.
        let (row, before) = top_row(&rt);
        update_in_place(&mut rt, |s| s.apply(page(&[long("t-raka", 4)])));
        look(&mut rt, 2.0);
        look(&mut rt, 3.0);
        assert!(present(&rt, NEW));
        let after = rect(&rt, row)[1];
        assert_eq!((after - before).abs() > 1.0, goes, "{row} was at {before} and is at {after}");
    }
}

#[test]
fn a_mark_that_did_not_get_through_goes_again() {
    let mut rt = runtime_with(live(crew::group_unread_scene), DESKTOP);
    look(&mut rt, 1.0);
    look(&mut rt, 1.3);
    // The person is somewhere else by then: they have read it all the same.
    update(&mut rt, |s| s.open_crew_page(CrewPage::Today));
    let mut now = 2.0;
    for wait in [1.0, 5.0, 15.0] {
        update(&mut rt, |s| answer(s, READ, Err((CLOSED, ""))));
        look(&mut rt, now);
        let sent = told(&rt.state).len();
        look(&mut rt, now + wait - 0.1);
        assert_eq!(told(&rt.state).len(), sent, "not before {wait} s");
        now += wait;
        look(&mut rt, now);
        assert_eq!(told(&rt.state).len(), sent + 1);
    }
    update(&mut rt, |s| answer(s, READ, Err((CLOSED, ""))));
    look(&mut rt, now + 60.0);
    assert_eq!(told(&rt.state), [4, 4, 4, 4], "then it stops");
    // It goes again when somebody looks again.
    update(&mut rt, |s| s.open_crew_page(CrewPage::Group { id: GROUP.into() }));
    look(&mut rt, now + 61.0);
    look(&mut rt, now + 62.0);
    assert_eq!(told(&rt.state).len(), 5);
}

#[test]
fn a_mark_on_a_link_that_dropped_goes_again_on_the_next() {
    let mut rt = runtime_with(live(crew::group_unread_scene), DESKTOP);
    look(&mut rt, 1.0);
    look(&mut rt, 1.3);
    update(&mut rt, |s| s.crew_ui.rooms.relink());
    look(&mut rt, 2.0);
    look(&mut rt, 3.0);
    assert_eq!(told(&rt.state), [4, 4]);
    // Another device read it in between, so the next one has nothing to say.
    update(&mut rt, |s| {
        s.crew_ui.rooms.relink();
        s.apply(groups(4, 4));
    });
    look(&mut rt, 4.0);
    look(&mut rt, 9.0);
    assert_eq!(told(&rt.state), [4, 4]);
}

#[test]
fn reading_it_elsewhere_clears_the_row_here() {
    let mut rt = runtime_with(live(crew::rail_scene), DESKTOP);
    let row = "crew-rail-group-shop-team-unread";
    update(&mut rt, |s| {
        s.crew_ui.approvals = model::crew_requests::Approvals::default();
        s.apply(groups(3, 4));
    });
    assert!(present(&rt, row));
    update(&mut rt, |s| s.apply(groups(4, 4)));
    assert!(!present(&rt, row));
}

#[test]
fn mark_all_as_read_reads_the_groups_too() {
    let mut s = live(crew::rail_scene);
    assert!(s.any_unread_group());
    s.mark_all_groups_read();
    let sent: Vec<Value> = calls(&s, READ).into_iter().map(|(_, payload, _)| payload).collect();
    let wanted = [("shop-team", 3), ("month-end", 9), ("market", 14)];
    assert_eq!(sent, wanted.map(|(id, rev)| json!({"groupId": id, "rev": rev})));
}

/// Such a host has no mark to move, and nothing here calls its groups unread.
#[test]
fn an_older_host_is_told_nothing() {
    let mut s = live(crew::group_unread_scene);
    let state = json!({"groups": [{"groupId": GROUP, "running": 0, "lastAt": 1}], "handoffsRev": 1});
    s.apply(Output::WatchState { watch: WsWatchName::Crew, scope: "groups".into(), state });
    let mut rt = runtime_with(s, DESKTOP);
    look(&mut rt, 1.0);
    look(&mut rt, 2.0);
    assert!(told(&rt.state).is_empty() && !present(&rt, NEW));
    update(&mut rt, |s| {
        s.open_crew_page(CrewPage::Today);
    });
    assert!(!present(&rt, "crew-rail-group-shop-team-unread") && !rt.state.any_unread_group());
}
