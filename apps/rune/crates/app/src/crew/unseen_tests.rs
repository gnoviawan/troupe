//! What was written in Telegram was seen once a person had it in front of them in Troupe. A window
//! that only stands open says nothing.

use client::link::Status;
use client::ws::Output;
use model::crew::CrewPage;
use model::crew_rooms;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::WsWatchName;

use super::{AGAIN, LOOKED};
use crate::crew_rooms_tests::{at_end, rect, rest, says, scene, update, update_in_place};
use crate::crew_routines_tests::{answer, calls};
use crate::tests::{present, runtime_with, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONES: [(f32, f32); 2] = [(390.0, 844.0), (320.0, 640.0)];
const GROUP: &str = "shop-team";
const SEEN: &str = "crew_talk_seen";
const SAYS: &str = "Mia asks because you haven't seen what was written in Telegram.";

fn in_group(rev: i64) -> Value {
    json!({"groupId": GROUP, "rev": rev})
}

fn in_mias(rev: i64) -> Value {
    json!({"memberId": "mia", "rev": rev})
}

/// The host's list of the talks with such words.
fn unseen(talks: &[Value]) -> Output {
    let groups = json!([{"groupId": GROUP, "running": 0, "lastAt": 1, "unread": false, "readRev": 9, "saidRev": 9}]);
    let state = json!({"groups": groups, "handoffsRev": 1, "unseen": talks});
    Output::WatchState { watch: WsWatchName::Crew, scope: "groups".into(), state }
}

fn live(of: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    let mut s = scene(of);
    s.session.status = Status::Live;
    runtime_with(s, size)
}

fn hears(rt: &mut Runtime<State>, talks: &[Value]) {
    update_in_place(rt, |s| s.apply(unseen(talks)));
}

/// What the app does in its frames from `now` on, for longer than a look takes.
fn stands_open(rt: &mut Runtime<State>, now: f64) {
    for at in [now, now + LOOKED + 0.05] {
        rt.update_if(|s, _| {
            s.crew_unseen_tick(at);
            true
        });
        rest(rt);
    }
}

/// A press in the middle of the talk.
fn presses(rt: &mut Runtime<State>, size: (f32, f32)) {
    rt.pointer_down(size.0 * 0.6, size.1 * 0.4);
    rt.pointer_up(size.0 * 0.6, size.1 * 0.4);
    rest(rt);
}

fn told(rt: &Runtime<State>) -> Vec<Value> {
    calls(&rt.state, SEEN).into_iter().map(|(_, payload, _)| payload).collect()
}

#[test]
fn a_talk_that_only_stands_open_was_not_seen_and_one_somebody_presses_in_was() {
    for size in [DESKTOP, PHONES[0]] {
        for (of, talk) in [(crew::group_unread_scene as fn(&mut State), in_group as fn(i64) -> Value), (crew::simple_scene, in_mias)] {
            let mut rt = live(of, size);
            hears(&mut rt, &[talk(7)]);
            stands_open(&mut rt, 1.0);
            stands_open(&mut rt, 60.0);
            assert_eq!(told(&rt), [] as [Value; 0], "nobody is there");
            presses(&mut rt, size);
            assert_eq!(told(&rt), [] as [Value; 0], "not yet");
            stands_open(&mut rt, 70.0);
            stands_open(&mut rt, 80.0);
            assert_eq!(told(&rt), [talk(7)], "once");

            // More came, and they went away meanwhile.
            hears(&mut rt, &[talk(9)]);
            stands_open(&mut rt, 90.0);
            assert_eq!(told(&rt).len(), 1);
            presses(&mut rt, size);
            stands_open(&mut rt, 100.0);
            assert_eq!(told(&rt)[1..], [talk(9)]);
        }
    }
}

#[test]
fn a_press_elsewhere_is_no_look_and_the_talk_it_opens_is_one() {
    let mut rt = live(crew::simple_scene, DESKTOP);
    hears(&mut rt, &[in_group(7), in_mias(8)]);
    update_in_place(&mut rt, |s| s.open_crew_page(CrewPage::Today));
    presses(&mut rt, DESKTOP);
    stands_open(&mut rt, 1.0);
    assert_eq!(told(&rt), [] as [Value; 0], "neither talk is on screen");
    update_in_place(&mut rt, |s| {
        s.open_crew_page(CrewPage::Member { id: "mia".into() });
        s.crew.member_chat = model::crew::MemberChat::Open { member_id: "mia".into(), chat_id: "crew-mia".into() };
    });
    stands_open(&mut rt, 2.0);
    assert_eq!(told(&rt), [in_mias(8)]);
}

#[test]
fn it_takes_a_window_in_front_and_the_end_of_the_talk() {
    let mut rt = live(crew::group_unread_long_scene, DESKTOP);
    hears(&mut rt, &[in_group(7)]);
    for _ in 0..8 {
        rt.wheel(800.0, 400.0, 120.0);
        rt.frame(0.016);
    }
    rest(&mut rt);
    assert!(!at_end(&rt));
    presses(&mut rt, DESKTOP);
    stands_open(&mut rt, 1.0);
    assert_eq!(told(&rt), [] as [Value; 0], "they read further up");
    rt.update_if(|s, tx| {
        s.notify.focused = false;
        tx.scroll_to_bottom_instant(ui::chat::scroll_key(&crew_rooms::scope(GROUP)));
        true
    });
    rest(&mut rt);
    stands_open(&mut rt, 2.0);
    assert_eq!(told(&rt), [] as [Value; 0], "another window is in front");
    update_in_place(&mut rt, |s| s.notify.focused = true);
    stands_open(&mut rt, 3.0);
    assert_eq!(told(&rt), [in_group(7)]);
}

#[test]
fn a_look_that_does_not_get_through_goes_again_and_not_for_ever() {
    let mut rt = live(crew::group_unread_scene, DESKTOP);
    hears(&mut rt, &[in_group(7)]);
    presses(&mut rt, DESKTOP);
    stands_open(&mut rt, 1.0);
    let mut now = 2.0;
    for tries in 1..=AGAIN.len() + 2 {
        assert_eq!(told(&rt).len(), tries.min(AGAIN.len() + 1));
        update_in_place(&mut rt, |s| answer(s, SEEN, Err(("APPROVE_NOT_ALLOWED", "This device can't approve."))));
        stands_open(&mut rt, now);
        now += AGAIN[AGAIN.len() - 1] + 1.0;
        stands_open(&mut rt, now);
        now += 1.0;
    }

    // A new link brings what is on screen anew.
    hears(&mut rt, &[in_group(9)]);
    presses(&mut rt, DESKTOP);
    update_in_place(&mut rt, |s| s.crew_ui.rooms.relink());
    stands_open(&mut rt, now);
    assert_eq!(told(&rt).len(), AGAIN.len() + 1);
}

/// Mia's request, which waits only for a look at what stands in `talk`.
fn waits_for(rt: &mut Runtime<State>, talk: &Value) {
    update(rt, |s| {
        let request = s.crew_ui.approvals.requests.iter_mut().find(|r| r.request_id == "perm-mia").expect("her request");
        request.unseen = serde_json::from_value(talk.clone()).expect("a talk");
    });
}

#[test]
fn the_card_says_why_it_asks_and_has_the_way_to_a_talk_that_is_elsewhere() {
    let (note, read) = ("crew-approval-unread-perm-mia", "crew-approval-read-perm-mia");
    for size in [DESKTOP, PHONES[0], PHONES[1]] {
        let mut rt = live(crew::approval_chat_scene, size);
        assert!(!present(&rt, note), "a request of an older computer");
        waits_for(&mut rt, &json!({"memberId": "mia"}));
        assert!(says(&rt, SAYS) && !present(&rt, read), "it is this talk");
        waits_for(&mut rt, &json!({"groupId": "nobody-knows"}));
        assert!(says(&rt, SAYS) && !present(&rt, read), "nothing to open");

        let mut rt = live(crew::approval_unread_scene, size);
        let (note, read) = ("crew-approval-unread-perm-leo", "crew-approval-read-perm-leo");
        let (card, line, press) = (rect(&rt, "crew-approval-perm-leo"), rect(&rt, note), rect(&rt, read));
        for [x, _, width, _] in [line, press] {
            assert!(x >= card[0] && x + width <= card[0] + card[2], "{size:?}: inside the card");
        }
        if size != DESKTOP {
            assert!(press[3] >= 44.0, "a finger finds it");
        }
        tap_settled(&mut rt, read);
        assert_eq!(rt.state.crew.crew_page, CrewPage::Member { id: "leo".into() });
    }
}
