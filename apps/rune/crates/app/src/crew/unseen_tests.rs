//! What was written in Telegram was seen once a person had all of it in front of them in Troupe. A
//! window that only stands open says nothing.

use client::link::Status;
use client::ws::Output;
use model::crew::CrewPage;
use model::crew_rooms;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::WsWatchName;

use super::{AGAIN, GONE, LOOKED, TOP};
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

/// `talk` with the messages from the phone that nobody has seen, the oldest first.
fn with(mut talk: Value, messages: &[&str]) -> Value {
    talk["messages"] = json!(messages);
    talk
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
        rt.update_if(|s, tx| {
            s.crew_unseen_tick(at, tx);
            true
        });
        rest(rt);
    }
}

/// The page of Shop team with the messages `from` to `to`, where `long` has eighty lines.
fn group_page(s: &mut State, from: i64, to: i64, long: i64) -> Value {
    if s.crew.groups.is_empty() {
        crew::group_empty_scene(s);
    }
    let said = |n: i64| {
        let text = if n == long { "One more line.\n".repeat(80) } else { format!("Note {n}\nabout the order.") };
        json!({"kind": "message", "id": format!("m-{n}"), "seq": n, "rev": n, "at": n, "text": text, "mentions": [], "via": "telegram"})
    };
    json!({"groupId": GROUP, "entries": (from..=to).map(said).collect::<Vec<_>>(), "hasMore": from > 1})
}

/// Shop team open at the end of the messages `from` to `to`.
fn group_with(from: i64, to: i64, long: i64, size: (f32, f32)) -> Runtime<State> {
    let mut s = State::default();
    let state = group_page(&mut s, from, to, long);
    s.session.sync.sent.clear();
    s.apply(Output::WatchState { watch: WsWatchName::Crew, scope: format!("group:{GROUP}"), state });
    s.session.status = Status::Live;
    let mut rt = runtime_with(s, size);
    rt.settle_all();
    rest(&mut rt);
    rt
}

/// The person reads at the message `id` of the talk of the group, which stands `at` from the top.
fn reads_at(rt: &mut Runtime<State>, id: &str, at: f32) {
    let row = format!("{}/crew-group-message-{id}", ui::chat::scroll_key(&crew_rooms::scope(GROUP)));
    rt.update_if(|_, tx| {
        tx.scroll_key_to(row, at);
        true
    });
    rest(rt);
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
    let mut rt = group_with(1, 60, 0, DESKTOP);
    hears(&mut rt, &[with(in_group(7), &["m-60"])]);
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

        // What stands in this talk and was not in view has a way to it as well.
        waits_for(&mut rt, &json!({"memberId": "mia"}));
        hears(&mut rt, &[with(in_mias(7), &["turn:further-up"])]);
        assert!(says(&rt, SAYS) && present(&rt, read), "{size:?}");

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

#[test]
fn an_order_between_harmless_messages_is_seen_when_it_was_in_view() {
    for size in [DESKTOP, PHONES[0]] {
        let mut rt = group_with(1, 60, 0, size);
        hears(&mut rt, &[with(in_group(7), &["m-5", "m-30", "m-60"])]);
        presses(&mut rt, size);
        stands_open(&mut rt, 1.0);
        assert_eq!(told(&rt), [] as [Value; 0], "{size:?}: the last one alone");
        reads_at(&mut rt, "m-5", TOP);
        stands_open(&mut rt, 2.0);
        assert_eq!(told(&rt), [] as [Value; 0], "{size:?}: the first and the last");

        // It goes by faster than anybody reads.
        reads_at(&mut rt, "m-30", TOP);
        rt.update_if(|s, tx| {
            s.crew_unseen_tick(3.0, tx);
            true
        });
        reads_at(&mut rt, "m-5", TOP);
        stands_open(&mut rt, 3.0 + LOOKED);
        assert_eq!(told(&rt), [] as [Value; 0], "{size:?}: it only went by");
        reads_at(&mut rt, "m-30", TOP);
        stands_open(&mut rt, 4.0);
        assert_eq!(told(&rt), [in_group(7)], "{size:?}");
    }
}

#[test]
fn a_message_higher_than_the_screen_is_seen_when_both_its_ends_were() {
    for size in [DESKTOP, PHONES[0]] {
        let mut rt = group_with(1, 20, 20, size);
        hears(&mut rt, &[with(in_group(7), &["m-20"])]);
        assert!(rect(&rt, "crew-group-message-m-20")[3] > size.1);
        presses(&mut rt, size);
        stands_open(&mut rt, 1.0);
        assert_eq!(told(&rt), [] as [Value; 0], "{size:?}: only its end");
        reads_at(&mut rt, "m-20", TOP);
        stands_open(&mut rt, 2.0);
        assert_eq!(told(&rt), [in_group(7)], "{size:?}");
    }
}

#[test]
fn what_was_seen_stays_seen_when_more_is_written() {
    let mut rt = group_with(1, 60, 0, DESKTOP);
    hears(&mut rt, &[with(in_group(7), &["m-5", "m-59"])]);
    presses(&mut rt, DESKTOP);
    reads_at(&mut rt, "m-5", TOP);
    stands_open(&mut rt, 1.0);
    hears(&mut rt, &[with(in_group(8), &["m-5", "m-59", "m-60"])]);
    reads_at(&mut rt, "m-60", TOP);
    stands_open(&mut rt, 2.0);
    assert_eq!(told(&rt), [] as [Value; 0], "nobody was here since");
    presses(&mut rt, DESKTOP);
    stands_open(&mut rt, 3.0);
    assert_eq!(told(&rt), [in_group(8)]);
}

#[test]
fn read_it_goes_to_the_first_message_that_nobody_saw() {
    let read = "crew-approval-read-perm-mia";
    for size in [DESKTOP, PHONES[0]] {
        let mut s = scene(crew::approval_chat_scene);
        s.session.status = Status::Live;
        let rows = (1..=60).map(|n| {
            let blocks = json!([{"type": "text", "text": format!("Note {n}\nabout the order.")}]);
            let row = json!({"id": format!("turn:p{n}"), "role": "user", "blocks": blocks, "streaming": false, "timestamp": n, "via": "telegram"});
            serde_json::from_value(row).expect("a message")
        });
        s.session.chat.acp.messages.insert("crew-mia".into(), rows.collect());
        let mut rt = runtime_with(s, size);
        waits_for(&mut rt, &json!({"memberId": "mia"}));
        hears(&mut rt, &[with(in_mias(7), &["turn:p5", "turn:p30"])]);
        tap_settled(&mut rt, read);
        for (now, id) in [(1.0, "turn:p5"), (3.0, "turn:p30")] {
            update_in_place(&mut rt, |s| s.read_unseen(&serde_json::from_value(json!({"memberId": "mia"})).expect("a talk")));
            stands_open(&mut rt, now);
            let top = rect(&rt, &format!("crew-message-{id}"))[1];
            assert!((0.0..size.1 / 2.0).contains(&top), "{size:?}: {id} stands at {top}");
            assert!(told(&rt).is_empty(), "{size:?}: {id} is there since a moment");
            stands_open(&mut rt, now + 1.0);
        }
        assert_eq!(told(&rt), [in_mias(7)], "{size:?}");
        rt.update_if(|_, tx| {
            tx.scroll_to_bottom_instant(ui::chat::scroll_key("crew-mia"));
            true
        });
        rest(&mut rt);
        assert!(says(&rt, SAYS) && !present(&rt, read), "{size:?}: it was all in view");
    }
}

#[test]
fn read_it_reads_the_older_pages_up_to_the_message() {
    let mut rt = group_with(201, 250, 0, DESKTOP);
    hears(&mut rt, &[with(in_group(7), &["m-170"])]);
    presses(&mut rt, DESKTOP);
    stands_open(&mut rt, 1.0);
    stands_open(&mut rt, 1.0 + GONE);
    assert!(told(&rt).is_empty(), "it is on a page that is not here");
    update_in_place(&mut rt, |s| s.read_unseen(&serde_json::from_value(json!({"groupId": GROUP})).expect("a talk")));
    stands_open(&mut rt, 5.0);
    assert_eq!(calls(&rt.state, "crew_group_messages").len(), 1);
    rt.update(|s, tx| {
        let page = group_page(s, 151, 200, 0);
        answer(s, "crew_group_messages", Ok(page));
        s.crew_rooms_keep(tx);
    });
    rest(&mut rt);
    stands_open(&mut rt, 6.0);
    stands_open(&mut rt, 7.0);
    let ([_, top, _, height], row) = (rect(&rt, "crew-group-transcript"), rect(&rt, "crew-group-message-m-170"));
    assert!(row[1] >= top && row[1] + row[3] <= top + height, "it is in view");
    assert_eq!(told(&rt), [in_group(7)]);
}

#[test]
fn a_message_that_is_not_there_any_more_holds_nobody_up() {
    let mut rt = live(crew::group_unread_scene, DESKTOP);
    hears(&mut rt, &[with(in_group(7), &["m-gone"])]);
    presses(&mut rt, DESKTOP);
    stands_open(&mut rt, 1.0);
    assert!(told(&rt).is_empty(), "it can be on its way");
    stands_open(&mut rt, 1.0 + GONE);
    assert_eq!(told(&rt), [in_group(7)]);
}

#[test]
fn a_teammates_chat_is_looked_at_in_code_as_well() {
    let mut rt = live(crew::code_chat_via_scene, DESKTOP);
    let raka = json!({"memberId": "raka", "rev": 7});
    hears(&mut rt, &[with(raka.clone(), &["turn:u2", "turn:u3"])]);
    stands_open(&mut rt, 1.0);
    assert!(told(&rt).is_empty(), "nobody is there");
    presses(&mut rt, DESKTOP);
    stands_open(&mut rt, 2.0);
    assert_eq!(told(&rt), [raka]);
}
