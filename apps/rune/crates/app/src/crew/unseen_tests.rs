//! What was written in Telegram was seen once a person had all of it in front of them in Troupe. A
//! window that only stands open says nothing.

use client::link::Status;
use client::ws::Output;
use model::crew::CrewPage;
use model::crew_rooms;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::WsWatchName;

use super::{AGAIN, END, GONE, LINE, LOOKED, Place, Places, SLACK, TOP, Talk};
use crate::crew_rooms_tests::{at_end, rect, rest, says, scene, update, update_in_place};
use crate::crew_routines_tests::{answer, calls};
use crate::tests::{present, runtime_with, tap_settled};
use crate::{Route, State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONES: [(f32, f32); 2] = [(390.0, 844.0), (320.0, 640.0)];
const GROUP: &str = "shop-team";
const SEEN: &str = "crew_talk_seen";
const SAYS: &str = "Mia asks because you haven't seen what was written in Telegram.";
const SAID: &str = "Mia asked because you hadn't seen what was written in Telegram.";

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
    let row = format!("{}/crew-group-entries/crew-group-message-{id}", ui::chat::scroll_key(&crew_rooms::scope(GROUP)));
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

/// The host answers each look with `code` until the app gives up.
fn refuses(rt: &mut Runtime<State>, code: &'static str, now: &mut f64) {
    for _ in 0..=AGAIN.len() + 1 {
        update_in_place(rt, |s| answer(s, SEEN, Err((code, "No."))));
        stands_open(rt, *now);
        *now += AGAIN[AGAIN.len() - 1] + 1.0;
        stands_open(rt, *now);
        *now += 1.0;
    }
}

fn link_breaks(rt: &mut Runtime<State>) {
    update_in_place(rt, |s| {
        s.apply(Output::Status(Status::Reconnecting { tries: 1, delay_s: 1.0 }));
        s.apply(Output::Status(Status::Live));
    });
}

#[test]
fn a_look_that_does_not_get_through_goes_again_and_waits_for_the_next_press_or_link() {
    let mut rt = live(crew::group_unread_scene, DESKTOP);
    hears(&mut rt, &[in_group(7)]);
    presses(&mut rt, DESKTOP);
    stands_open(&mut rt, 1.0);
    let (mut now, all) = (2.0, AGAIN.len() + 1);
    refuses(&mut rt, "internal", &mut now);
    assert_eq!(told(&rt).len(), all, "not for ever");
    presses(&mut rt, DESKTOP);
    stands_open(&mut rt, now);
    assert_eq!(told(&rt).len(), all + 1, "a press sends it again");
    refuses(&mut rt, "internal", &mut now);
    assert_eq!(told(&rt).len(), 2 * all);
    link_breaks(&mut rt);
    stands_open(&mut rt, now);
    stands_open(&mut rt, now + AGAIN[0]);
    assert_eq!(told(&rt).len(), 2 * all + 1, "a link that is back as well");

    // A new link brings what is on screen anew.
    hears(&mut rt, &[in_group(9)]);
    presses(&mut rt, DESKTOP);
    update_in_place(&mut rt, |s| s.crew_ui.rooms.relink());
    stands_open(&mut rt, now + 10.0);
    assert_eq!(told(&rt).len(), 2 * all + 1);
}

#[test]
fn a_device_that_may_not_say_it_asks_once() {
    for code in super::REFUSED {
        let mut rt = live(crew::group_unread_scene, DESKTOP);
        hears(&mut rt, &[in_group(7)]);
        presses(&mut rt, DESKTOP);
        stands_open(&mut rt, 1.0);
        let mut now = 2.0;
        refuses(&mut rt, code, &mut now);
        presses(&mut rt, DESKTOP);
        link_breaks(&mut rt);
        stands_open(&mut rt, now);
        stands_open(&mut rt, now + AGAIN[0]);
        assert_eq!(told(&rt).len(), 1, "{code}");
    }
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
        assert!(says(&rt, SAYS) && !present(&rt, read), "the computer has not said more");
        hears(&mut rt, &[]);
        assert!(says(&rt, SAID) && !present(&rt, read), "somebody looked since");
        hears(&mut rt, &[in_mias(7)]);
        assert!(says(&rt, SAYS) && !present(&rt, read), "it is this talk");
        waits_for(&mut rt, &json!({"groupId": "nobody-knows"}));
        hears(&mut rt, &[json!({"groupId": "nobody-knows", "rev": 7})]);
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
        hears(&mut rt, &[]);
        assert!(says(&rt, SAID) && !says(&rt, SAYS), "{size:?}: the computer has the look");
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
    let mut rt = group_with(1, 3, 0, DESKTOP);
    hears(&mut rt, &[with(in_group(7), &["m-gone"])]);
    presses(&mut rt, DESKTOP);
    stands_open(&mut rt, 1.0);
    assert!(told(&rt).is_empty(), "it can be on its way");
    stands_open(&mut rt, 1.0 + GONE);
    assert_eq!(told(&rt), [in_group(7)]);

    // More is written while the link is broken.
    link_breaks(&mut rt);
    hears(&mut rt, &[with(in_group(8), &["m-4"])]);
    presses(&mut rt, DESKTOP);
    stands_open(&mut rt, 20.0);
    stands_open(&mut rt, 20.0 + GONE);
    assert_eq!(told(&rt).len(), 1, "the group was not read again");
    update_in_place(&mut rt, |s| {
        let state = group_page(s, 1, 3, 0);
        s.apply(Output::WatchState { watch: WsWatchName::Crew, scope: format!("group:{GROUP}"), state });
    });
    stands_open(&mut rt, 40.0);
    stands_open(&mut rt, 40.0 + GONE);
    assert_eq!(told(&rt)[1..], [in_group(8)]);
}

/// The host answers that it follows the chat of Mia, and sends `replayed` events up to 7.
fn follows_mia(rt: &mut Runtime<State>, replayed: u64) {
    let reply = json!({"sessionId": "crew-mia", "replayed": replayed, "logEpoch": "e1", "headSeq": 7});
    update_in_place(rt, |s| s.apply(Output::Subscribed(serde_json::from_value(reply).expect("a reply"))));
}

/// Longer than something can be on its way.
fn waits_long(rt: &mut Runtime<State>, now: f64) {
    stands_open(rt, now);
    stands_open(rt, now + GONE);
}

#[test]
fn a_message_that_is_not_there_yet_is_not_gone() {
    let mut rt = live(crew::simple_scene, DESKTOP);
    hears(&mut rt, &[with(in_mias(7), &["turn:late"])]);
    presses(&mut rt, DESKTOP);
    waits_long(&mut rt, 1.0);
    assert!(told(&rt).is_empty(), "nobody follows the chat yet");
    update_in_place(&mut rt, |s| {
        let cursor = client::cursor::Cursor::default();
        s.send(client::ws::Command::Subscribe { session_id: "crew-mia".into(), cursor });
    });
    waits_long(&mut rt, 20.0);
    assert!(told(&rt).is_empty(), "the host has not answered");
    follows_mia(&mut rt, 2);
    waits_long(&mut rt, 40.0);
    assert!(told(&rt).is_empty(), "two events are on their way");
    let event = |seq: u64| Output::RawEvent { sid: Some("crew-mia".into()), seq, kind: "not-known-yet".into(), payload: json!({}) };
    update_in_place(&mut rt, |s| s.apply(event(4)));
    waits_long(&mut rt, 60.0);
    assert!(told(&rt).is_empty(), "one is");
    // The host does not send what it did not keep, here the one at 7.
    update_in_place(&mut rt, |s| s.apply(event(5)));
    waits_long(&mut rt, 80.0);
    assert_eq!(told(&rt), [in_mias(7)]);

    hears(&mut rt, &[with(in_mias(9), &["turn:later"])]);
    link_breaks(&mut rt);
    presses(&mut rt, DESKTOP);
    waits_long(&mut rt, 100.0);
    assert_eq!(told(&rt).len(), 1, "it was not read over this link");
    follows_mia(&mut rt, 0);
    waits_long(&mut rt, 120.0);
    assert_eq!(told(&rt)[1..], [in_mias(9)]);
}

#[test]
fn a_chat_that_opens_again_is_not_whole() {
    let mut s = scene(crew::simple_scene);
    let mia = json!({"id": "crew-mia", "agentId": "assistant", "status": "closed", "title": null, "activeTurn": false});
    s.session.chat.acp.sessions.insert("crew-mia".into(), serde_json::from_value(mia).expect("a session"));
    s.session.status = Status::Live;
    let cursor = client::cursor::Cursor::default();
    s.send(client::ws::Command::Subscribe { session_id: "crew-mia".into(), cursor });
    let talk = serde_json::from_value(json!({"memberId": "mia"})).expect("a talk");
    let mut rt = runtime_with(s, DESKTOP);
    follows_mia(&mut rt, 0);
    assert!(rt.state.talk_is_whole(&talk));
    update_in_place(&mut rt, |s| s.open_stopped_chat("crew-mia"));
    assert!(rt.state.session.chat.acp.history_opening("crew-mia") && rt.state.talk_on_screen(&talk));
    assert!(!rt.state.talk_is_whole(&talk));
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

/// Beside an open keyboard or in a flat window a talk can be too low for a whole message. "Read it"
/// did nothing there, and the teammate went on asking.
#[test]
fn read_it_shows_the_beginning_in_a_talk_that_is_too_low_for_more() {
    let talk = |rt: &Runtime<State>| rt.state.crew_ui.rooms.looks.places.talks[&crew_rooms::scope(GROUP)];
    for wide in [DESKTOP.0, PHONES[0].0] {
        let around = 700.0 - talk(&group_with(1, 20, 10, (wide, 700.0)))[3];
        for high in [LINE + 4.0, END - 10.0] {
            let size = (wide, around + high);
            let mut rt = group_with(1, 20, 10, size);
            let [_, top, _, height] = talk(&rt);
            assert!((LINE..END).contains(&height), "{size:?}: the talk is {height} high");
            hears(&mut rt, &[with(in_group(7), &["m-10"])]);
            update_in_place(&mut rt, |s| {
                s.crew_ui.rooms.looks.person_is_here();
                s.read_unseen(&serde_json::from_value(json!({"groupId": GROUP})).expect("a talk"));
            });
            stands_open(&mut rt, 1.0);
            let row = rect(&rt, "crew-group-message-m-10");
            assert!(row[1] >= top - 0.5 && row[1] + LINE <= top + height + 0.5, "{size:?}: {row:?} in {top} and {height}");
            stands_open(&mut rt, 2.0);
            assert_eq!(told(&rt), [in_group(7)], "{size:?}");
        }
    }
}

/// A message of three lines counted as seen there while its third was under the edge.
#[test]
fn a_message_that_fits_in_a_low_talk_is_seen_when_its_last_line_was() {
    let name = crew_rooms::scope(GROUP);
    let at = |rt: &Runtime<State>| rt.state.crew_ui.rooms.looks.places.messages[&(name.clone(), "m-10".to_owned())].row.expect("the row");
    let talk = |rt: &Runtime<State>| rt.state.crew_ui.rooms.looks.places.talks[&name];
    for wide in [DESKTOP.0, PHONES[0].0] {
        let opens = |high: f32| {
            let mut s = State::default();
            let mut state = group_page(&mut s, 1, 20, 0);
            state["entries"][9]["text"] = json!("The order is ready.\nIt goes out today.\nSend no money.");
            s.apply(Output::WatchState { watch: WsWatchName::Crew, scope: format!("group:{GROUP}"), state });
            s.session.sync.sent.clear();
            s.session.status = Status::Live;
            let mut rt = runtime_with(s, (wide, high));
            rt.settle_all();
            hears(&mut rt, &[with(in_group(7), &["m-10"])]);
            reads_at(&mut rt, "m-10", TOP);
            rt
        };
        let first = opens(700.0);
        let whole = at(&first)[3] + 2.0;
        assert!((LINE..END).contains(&whole), "{wide}: a talk of {whole} is a low one with room for the message");
        let mut rt = opens(700.0 - talk(&first)[3] + whole);
        assert!((talk(&rt)[3] - whole).abs() < 1.0, "{wide}: the talk is {} high and not {whole}", talk(&rt)[3]);
        update_in_place(&mut rt, |s| s.crew_ui.rooms.looks.person_is_here());
        stands_open(&mut rt, 1.0);
        assert_eq!(told(&rt), [] as [Value; 0], "{wide}: its last line is under the edge");
        update_in_place(&mut rt, |s| s.read_unseen(&serde_json::from_value(json!({"groupId": GROUP})).expect("a talk")));
        stands_open(&mut rt, 2.0);
        let ([_, top, _, height], [_, y, _, high]) = (talk(&rt), at(&rt));
        assert!(y >= top - SLACK && y + high <= top + height + SLACK, "{wide}: {y} and {high} in {top} and {height}");
        stands_open(&mut rt, 3.0);
        assert_eq!(told(&rt), [in_group(7)], "{wide}");
    }
}

/// "Read it" brings every message into view in a low talk, also one whose words are under a picture:
/// first the row, or its beginning, and then the words.
#[test]
fn read_it_leads_somewhere_in_every_low_talk() {
    let place = |y: f32, high: f32| [0.0, y, 390.0, high];
    let key = || ("talk".to_owned(), "m".to_owned());
    for whole in [LINE, 78.0, 90.0, END - 1.0] {
        for over in [0.0, 8.0, 24.0, 180.0] {
            for more in [30.0, 62.0, whole - over, whole - over + 1.0, whole, whole + 1.0, 400.0] {
                let high = over + more.max(20.0);
                let mut places = Places { sight: [0.0, 844.0].into(), ..Places::default() };
                places.talks.insert("talk".into(), place(100.0, whole));
                assert_eq!(places.goes_at("talk", "m", false), 0.0, "it is not drawn");
                let stands = |places: &mut Places, at: f32| {
                    let y = 100.0 + at;
                    places.messages.insert(key(), Place { row: Some(place(y, high)), words: Some(place(y + over, high - over)) });
                    places.in_view("talk", "m")
                };
                stands(&mut places, 500.0);
                let at = places.goes_at("talk", "m", false);
                let seen = stands(&mut places, at);
                assert!(seen[0], "the row of {high} in {whole}, its words {over} under it");
                let at = places.goes_at("talk", "m", true);
                let seen = stands(&mut places, at);
                assert!(seen[1] && seen[2], "the words {over} under the row of {high} in {whole}");
            }
        }
    }
}

/// A row has room and buttons around its words. With those alone in view nobody read a line.
#[test]
fn the_beginning_and_the_end_have_a_line_of_the_words() {
    let raka = json!({"memberId": "raka", "rev": 7});
    for scene_of in [crew::chat_via_scene as fn(&mut State), crew::code_chat_via_scene] {
        for size in [DESKTOP, PHONES[0]] {
            let mut rt = live(scene_of, size);
            hears(&mut rt, &[with(raka.clone(), &["turn:u3"])]);
            rest(&mut rt);
            let all = rt.elements();
            let words = all.iter().find(|e| e.text.as_deref() == Some("Good. Post it at ten.")).expect("the words").rect;
            let row = rt.state.crew_ui.rooms.looks.places.messages.values().next().and_then(|at| at.row).expect("the row");
            let over = words[1] - row[1];
            let under = row[1] + row[3] - words[1] - words[3];
            assert!(over + words[3] <= LINE && under + words[3] <= END, "{size:?}: {over} over it, {under} under it");
        }
    }
}

/// A browser moves the page up when the keyboard of a phone comes, and the top of a talk goes out of
/// the window. The bar that a tablet has there instead covers nothing of it.
#[test]
fn what_a_keyboard_may_hide_was_not_seen() {
    let size = PHONES[0];
    // The last one stands low, and the tenth where it is in sight however far the page was moved.
    for (keyboard, id, is_seen) in [(0.0, "m-20", true), (40.0, "m-20", true), (336.0, "m-20", false), (336.0, "m-10", true)] {
        let mut rt = group_with(1, 20, 0, size);
        rt.set_keyboard_inset(keyboard);
        rest(&mut rt);
        assert!(!rt.core().app_handles_keyboard(), "the browser still moves the page");
        if id == "m-10" {
            let top = rt.state.crew_ui.rooms.looks.places.talks[&crew_rooms::scope(GROUP)][1];
            reads_at(&mut rt, id, 350.0 - top);
        }
        hears(&mut rt, &[with(in_group(20), &[id])]);
        presses(&mut rt, size);
        stands_open(&mut rt, 1.0);
        assert_eq!(told(&rt).len(), usize::from(is_seen), "{id} under {keyboard}");
    }
}

#[test]
fn a_chats_own_window_does_not_say_that_somebody_looked() {
    let leo = Talk::Member("leo".into());
    let mut rt = live(crew::simple_scene, DESKTOP);
    hears(&mut rt, &[in_mias(7), json!({"memberId": "leo", "rev": 7})]);
    presses(&mut rt, DESKTOP);
    assert!(rt.state.has_unseen_to_read(&leo));
    rt.state.route = Route::ThreadWindow("crew-mia".into());
    assert!(!rt.state.has_unseen_to_read(&leo), "nor has it a way to them");
    stands_open(&mut rt, 1.0);
    assert_eq!(told(&rt), [] as [Value; 0]);
    rt.state.route = Route::default();
    stands_open(&mut rt, 2.0);
    assert_eq!(told(&rt), [in_mias(7)]);
}

/// A talk from 100 down that is `high`, and in it a message with its row and the words in it, each as
/// where it begins and how high it is.
#[test]
fn the_beginning_the_words_and_the_end_are_in_view_or_not() {
    let sees_in = |sight: [f32; 2], high: f32, row: [f32; 2], words: Option<[f32; 2]>| {
        let place = |[y, high]: [f32; 2]| [0.0, y, 390.0, high];
        let mut places = Places { sight: sight.into(), ..Places::default() };
        places.talks.insert("talk".into(), place([100.0, high]));
        places.messages.insert(("talk".into(), "m".into()), Place { row: Some(place(row)), words: words.map(place) });
        places.in_view("talk", "m")
    };
    let sees = |high: f32, row: [f32; 2], words: Option<[f32; 2]>| sees_in([0.0, 844.0], high, row, words);
    // One line, and one line under a photo.
    assert_eq!(sees(600.0, [400.0, 60.0], None), [true; 3]);
    assert_eq!(sees(600.0, [300.0, 240.0], Some([476.0, 40.0])), [true; 3]);
    // Higher than the talk: a long text, and one under a photo.
    assert_eq!(sees(600.0, [110.0, 2000.0], None), [true, true, false]);
    assert_eq!(sees(600.0, [600.0, 2000.0], Some([776.0, 1824.0])), [true, false, false], "only the photo");
    assert_eq!(sees(600.0, [-60.0, 2000.0], Some([116.0, 1824.0])), [false, true, false], "only the words");
    assert_eq!(sees(600.0, [-1400.0, 2000.0], Some([-1224.0, 1824.0])), [false, false, true]);
    // One line under a photo, which is still under the lower edge.
    assert_eq!(sees(600.0, [470.0, 240.0], Some([646.0, 40.0])), [true, false, false]);
    // A low talk has room for a line at the end of a long text. In a lower one the beginning counts,
    // under a photo that of the words, and in one that is too low for a line nothing does.
    assert_eq!(sees(120.0, [-1880.0, 2100.0], None), [false, false, true]);
    let low = END - 1.0;
    assert_eq!(sees(low, [120.0, 40.0], None), [true; 3]);
    assert_eq!(sees(low, [110.0, 2000.0], Some([118.0, 1992.0])), [true; 3]);
    assert_eq!(sees(low, [-1880.0, 2100.0], None), [false; 3], "its end alone is no beginning");
    assert_eq!(sees(low, [110.0, 2000.0], Some([286.0, 1824.0])), [true, false, false], "only the photo");
    assert_eq!(sees(low, [-60.0, 2000.0], Some([116.0, 1824.0])), [false, true, true], "only the words");
    assert_eq!(sees(LINE - 1.0, [100.0, 40.0], None), [false; 3]);
    // What fits there is to be in view whole: three lines, a message as high as the talk, and the
    // words under a photo. Of one that is a little higher the beginning is enough.
    assert_eq!(sees(90.0, [124.0, 86.0], None), [false; 3], "the third line is under the edge");
    assert_eq!(sees(90.0, [104.0, 86.0], None), [true; 3]);
    assert_eq!(sees(90.0, [105.0, 90.0], None), [false; 3]);
    assert_eq!(sees(90.0, [100.0, 90.0], None), [true; 3]);
    assert_eq!(sees(90.0, [124.0, 91.0], None), [true; 3]);
    assert_eq!(sees(90.0, [-50.0, 250.0], Some([130.0, 70.0])), [false; 3], "the last line under the photo is cut");
    assert_eq!(sees(90.0, [-60.0, 250.0], Some([120.0, 70.0])), [false, true, true]);
    // Under the keyboard of a phone, over what the page can have been moved by, and between them.
    let sees = |row: [f32; 2]| sees_in([336.0, 508.0], 600.0, row, None);
    assert_eq!(sees([500.0, 60.0]), [false; 3]);
    assert_eq!(sees([300.0, 60.0]), [false; 3]);
    assert_eq!(sees([400.0, 60.0]), [true; 3]);
    assert_eq!(sees([340.0, 400.0]), [true, true, false]);
    assert_eq!(sees_in([336.0, 336.0 + END - 1.0], 600.0, [340.0, 40.0], None), [false; 3]);
}

/// The last message from the phone, in each place that shows one: a photo with eighty lines under it.
/// Over it the talk is higher than the window. With its talk and the name of its row.
fn photos(size: (f32, f32)) -> [(Runtime<State>, Value, String); 3] {
    let chat = |of: fn(&mut State)| {
        let mut s = scene(of);
        s.session.status = Status::Live;
        let said = s.session.chat.acp.messages.get_mut("crew-raka").expect("the chat");
        let photo = json!({"type": "image", "mimeType": "image/png", "data": "AA=="});
        let words = |line: &str| json!({"type": "text", "text": line.repeat(80)});
        for (id, blocks) in [("a2", vec![words("One more.\n\n")]), ("turn:u3", vec![photo, words("One more line.\n")])] {
            said.iter_mut().find(|message| message.id == id).expect("the message").blocks = blocks;
        }
        runtime_with(s, size)
    };
    let group = || {
        let mut s = State::default();
        let mut state = group_page(&mut s, 1, 20, 20);
        state["entries"][19]["files"] = json!([{"id": "photo", "name": "picture.png", "mimeType": "image/png", "size": 900}]);
        s.apply(Output::WatchState { watch: WsWatchName::Crew, scope: format!("group:{GROUP}"), state });
        s.session.sync.sent.clear();
        s.session.status = Status::Live;
        runtime_with(s, size)
    };
    let rakas = with(json!({"memberId": "raka", "rev": 7}), &["turn:u3"]);
    let scrolls = |talk: &str, row: &str| format!("{}/{row}", ui::chat::scroll_key(talk));
    [
        (chat(crew::chat_via_scene), rakas.clone(), scrolls("crew-raka", "crew-message-turn:u3")),
        // Code names the row after the message.
        (chat(crew::code_chat_via_scene), rakas, "turn:u3".to_owned()),
        (group(), with(in_group(7), &["m-20"]), scrolls(&crew_rooms::scope(GROUP), "crew-group-message-m-20")),
    ]
}

/// With the photo alone in view nobody read how the words begin.
#[test]
fn words_under_a_photo_are_seen_from_their_first_line() {
    for size in [DESKTOP, PHONES[0]] {
        for (mut rt, talk, row) in photos(size) {
            rt.settle_all();
            rest(&mut rt);
            hears(&mut rt, std::slice::from_ref(&talk));
            presses(&mut rt, size);
            stands_open(&mut rt, 1.0);
            let looks = &rt.state.crew_ui.rooms.looks.places;
            let high = looks.talks.values().next().expect("the talk")[3];
            let at = looks.messages.values().next().unwrap_or_else(|| panic!("{size:?} {row}: no message"));
            let [Some([_, top, ..]), Some([_, words, ..])] = [at.row, at.words] else {
                panic!("{size:?} {row}: the row is at {:?} and the words at {:?}", at.row, at.words);
            };
            let over = words - top;
            assert!(over > LINE, "{size:?} {row}: the photo is only {over} high");
            let goes = |rt: &mut Runtime<State>, at: f32| {
                rt.update_if(|_, tx| {
                    tx.scroll_key_to(row.clone(), at);
                    true
                });
                rest(rt);
            };
            goes(&mut rt, high - over);
            stands_open(&mut rt, 2.0);
            assert_eq!(told(&rt), [] as [Value; 0], "{size:?} {row}: its end, and the photo");
            goes(&mut rt, TOP);
            stands_open(&mut rt, 3.0);
            assert_eq!(told(&rt).len(), 1, "{size:?} {row}");
        }
    }
}
