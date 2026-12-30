use rune::Runtime;
use serde_json::json;

use super::*;
use crate::crew::new_topic_scenes as scenes;
use crate::crew_groups_tests::says;
use crate::crew_rooms_tests::{rect, room_delta, update};
use crate::tests::{present, runtime_with, tap};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const SMALL: (f32, f32) = (320.0, 640.0);
const GROUP: &str = "shop-team";
const CHAT: &str = "crew-raka";
const OFFER: &str = "crew-long-talk";

type Scene = fn(&mut State);

const LONG: [Scene; 4] = [scenes::long_scene, scenes::code_long_scene, scenes::group_long_scene, scenes::code_group_long_scene];

fn scene(scene: Scene) -> State {
    let mut s = crate::crew_rooms_tests::scene(scene);
    s.session.host = Some(crate::host::Host::quiet());
    s
}

fn drawn(of: Scene, size: (f32, f32)) -> Runtime<State> {
    let mut rt = runtime_with(scene(of), size);
    rt.settle_all();
    rt.frame(0.1);
    rt
}

fn raka() -> Host {
    Host::Chat(CHAT.into())
}

fn shop() -> Host {
    Host::Group(GROUP.into())
}

fn told(s: &mut State, last_at: f64, is_long: bool) {
    s.crew_rooms_activity(&json!({"groups": [{"groupId": GROUP, "running": 0, "lastAt": last_at as i64, "isLong": is_long}], "handoffsRev": 1}));
}

/// The talk is long since the message `topic`.
fn long_since(s: &mut State, topic: Option<&str>) {
    s.crew_rooms_activity(&json!({"groups": [{"groupId": GROUP, "running": 0, "lastAt": 1, "isLong": true, "topic": topic}], "handoffsRev": 1}));
}

#[test]
fn the_offer_only_puts_the_strip_of_a_new_topic_over_the_words() {
    for of in LONG {
        for size in [DESKTOP, PHONE, SMALL] {
            let mut rt = drawn(of, size);
            assert!(present(&rt, OFFER) && says(&rt, WORDS), "{size:?}");
            let ([x, _, w, _], words, cross) = (rect(&rt, OFFER), rect(&rt, "crew-long-talk-start"), rect(&rt, "crew-long-talk-leave"));
            assert!(x >= 0.0 && x + w <= size.0 && words[0] + words[2] <= x + w && cross[0] + cross[2] <= x + w, "{size:?}");
            if size == DESKTOP {
                let middle = |[_, y, _, h]: [f32; 4]| y + h / 2.0;
                assert!((middle(words) - middle(cross)).abs() < 2.0, "one line where there is room");
            } else {
                assert!(words[3] >= 44.0 && cross[2] >= 44.0 && cross[3] >= 44.0, "{size:?}: {words:?} {cross:?}");
            }
            let before = rt.state.session.sync.sent.len();
            tap(&mut rt, "crew-long-talk-start");
            rt.settle_all();
            assert!(!present(&rt, OFFER) && present(&rt, "crew-topic-strip"), "{size:?}");
            assert_eq!(rt.state.session.sync.sent.len(), before, "it begins with the next message");
        }
    }
}

#[test]
fn a_talk_that_somebody_is_in_is_left_alone() {
    let mut s = scene(scenes::long_scene);
    assert!(s.offers_new_topic(&raka()));
    s.session.chat.acp.messages.get_mut(CHAT).expect("a talk").last_mut().expect("a message").timestamp = now_ms() - 23.0 * 60.0 * 60.0 * 1000.0;
    assert!(!s.offers_new_topic(&raka()), "somebody wrote within a day");

    let mut s = scene(scenes::long_scene);
    let busy = json!({"id": CHAT, "agentId": "other", "status": "active", "title": null, "activeTurn": true, "openTurnId": "turn:u9"});
    s.session.chat.acp.sessions.insert(CHAT.into(), serde_json::from_value(busy).expect("a session"));
    assert!(!s.offers_new_topic(&raka()), "Raka is at work");

    let mut s = scene(scenes::long_scene);
    s.crew.takes.new_topic = false;
    assert!(!s.offers_new_topic(&raka()), "an older computer knows no topics");
    assert!(!scene(scenes::add_scene).offers_new_topic(&raka()), "the computer did not say that it is long");

    let mut s = scene(scenes::group_long_scene);
    assert!(s.offers_new_topic(&shop()));
    told(&mut s, now_ms(), true);
    assert!(!s.offers_new_topic(&shop()), "somebody wrote within a day");
    told(&mut s, 1.0, false);
    assert!(!s.offers_new_topic(&shop()), "it is not long");
    told(&mut s, 1.0, true);
    assert!(s.offers_new_topic(&shop()));
    let turn = crate::crew_rooms_tests::turn("t9", 40, &json!({"groupId": GROUP}));
    s.apply(room_delta(&json!([turn])));
    assert!(!s.offers_new_topic(&shop()), "Raka is at work");
}

#[test]
fn on_a_phone_the_cross_stands_at_the_first_line_of_the_words() {
    const LINE: f32 = TEXT_TOUCH.line_height;
    for of in LONG {
        for size in [PHONE, SMALL] {
            let rt = drawn(of, size);
            let ([_, y, _, h], [_, cross, _, side]) = (rect(&rt, "crew-long-talk-words"), rect(&rt, "crew-long-talk-leave"));
            let first = y + h - (h / LINE).floor() * LINE + LINE / 2.0;
            assert!((first - (cross + side / 2.0)).abs() < 1.0, "{size:?}: {first} {cross} {side}");
        }
    }
}

/// The computer can say a while after its start that a talk is long, and take it back.
#[test]
fn the_offer_does_not_come_or_go_while_somebody_reads() {
    let mut s = scene(scenes::group_long_scene);
    let away = |s: &mut State| {
        s.crew.enter(model::crew::CrewPage::Today);
        s.crew_long_talk_tick();
        s.crew.enter(model::crew::CrewPage::Group { id: GROUP.into() });
        s.crew_long_talk_tick();
    };
    told(&mut s, 1.0, false);
    s.crew_long_talk_tick();
    told(&mut s, 1.0, true);
    s.crew_long_talk_tick();
    assert!(!s.offers_new_topic(&shop()), "it would push up what is read");
    away(&mut s);
    assert!(s.offers_new_topic(&shop()), "the talk opens with it");
    told(&mut s, 1.0, false);
    s.crew_long_talk_tick();
    assert!(s.offers_new_topic(&shop()));
    told(&mut s, now_ms(), false);
    s.crew_long_talk_tick();
    assert!(!s.offers_new_topic(&shop()), "the talk goes on");
    told(&mut s, 1.0, false);
    away(&mut s);
    assert!(!s.offers_new_topic(&shop()), "and it is not long any more");
}

#[test]
fn a_teammates_talk_opens_with_the_offer_in_crew_and_in_code() {
    for of in [scenes::long_scene as Scene, scenes::code_long_scene] {
        let mut s = scene(of);
        s.session.chat.loaded.insert(CHAT.into());
        s.session.workspace.ready = true;
        s.crew_long_talk_tick();
        assert_eq!(s.crew_ui.talk.long.get(&raka()), Some(&true));
        assert!(s.offers_new_topic(&raka()));
    }
}

/// A page has 50 messages, and a talk is long after 60: the message its topic began with is mostly not
/// read yet.
#[test]
fn in_a_group_the_cross_counts_for_the_topic_of_now_and_no_other() {
    let begins = |id: &str, seq: i64| json!({"kind": "message", "id": id, "seq": seq, "rev": seq, "at": 3, "text": "Rain?", "mentions": [], "newTopic": true});
    let mut rt = drawn(scenes::group_long_scene, DESKTOP);
    update(&mut rt, |s| long_since(s, Some("m0")));
    tap(&mut rt, "crew-long-talk-leave");
    rt.settle_all();
    assert!(!present(&rt, OFFER) && !present(&rt, "crew-topic-strip"));
    update(&mut rt, |s| s.apply(room_delta(&json!([begins("m0", 1)]))));
    assert!(!present(&rt, OFFER), "it does not come back with the message that is read later");
    update(&mut rt, |s| long_since(s, Some("m2")));
    assert!(present(&rt, OFFER), "another topic got long, and nobody read where it began");
}

#[test]
fn the_cross_in_a_group_without_topics_counts_until_the_first_one() {
    let mut rt = drawn(scenes::group_long_scene, DESKTOP);
    tap(&mut rt, "crew-long-talk-leave");
    rt.settle_all();
    update(&mut rt, |s| long_since(s, None));
    assert!(!present(&rt, OFFER));
    update(&mut rt, |s| long_since(s, Some("m2")));
    assert!(present(&rt, OFFER));
}

#[test]
fn in_a_teammates_chat_the_cross_puts_it_away_on_this_device() {
    let mut rt = drawn(scenes::long_scene, PHONE);
    tap(&mut rt, "crew-long-talk-leave");
    rt.settle_all();
    assert!(!present(&rt, OFFER));
    assert_eq!(rt.state.crew.record().long_talks_put_away.get("raka").map(String::as_str), Some(CHAT));
}
