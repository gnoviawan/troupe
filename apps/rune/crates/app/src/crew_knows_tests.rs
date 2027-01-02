//! What a teammate knows from elsewhere: the line in their own chat and what it opens, the switch
//! in About this group, and what a turn that looked elsewhere says.

use model::crew::CrewPage;
use rune::Runtime;
use serde_json::json;

use crate::crew_groups_tests::{about, frame, page, says, shop, tells};
use crate::crew_routines_tests::calls;
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const LINE: &str = "crew-knows-turn:u1";
const SHOP: &str = "crew-knows-turn:u1-0";
const LAUNCH: &str = "crew-knows-turn:u1-1";
const ARROW: &str = "crew-knows-turn:u1-open";
const WORDS: &str = "crew-knows-turn:u1-text";

fn drawn(scene: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    let mut s = State::default();
    scene(&mut s);
    runtime_with(s, size)
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    let found = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting);
    found.unwrap_or_else(|| panic!("no element keyed {key}")).rect
}

/// What stands in the line, in the order it is read.
fn line(rt: &Runtime<State>, key: &str) -> Vec<String> {
    let [x, y, w, h] = rect(rt, key);
    let inside = |r: &[f32; 4]| r[0] >= x - 0.5 && r[1] >= y - 0.5 && r[0] <= x + w && r[1] + r[3] <= y + h + 0.5;
    let all = rt.elements().into_iter().filter(|e| !e.exiting && inside(&e.rect));
    all.filter_map(|e| e.text).collect()
}

#[test]
fn news_stands_once_over_the_answer_it_came_with() {
    for size in [DESKTOP, PHONE] {
        let rt = drawn(crew::chat_knows_scene, size);
        let leads = rt.elements().iter().filter(|e| e.text.as_deref().is_some_and(|text| text.starts_with("Knows "))).count();
        let arrow = |e: &rune::ElementInfo| e.role == "button" && e.label.as_deref().is_some_and(|label| label.ends_with("hat Raka was told"));
        let arrows = rt.elements().iter().filter(|e| arrow(e)).count();
        assert_eq!((leads, arrows), (1, 1), "{size:?}");
        assert!(!present(&rt, "crew-knows-turn:u2"), "the next message brought no news");
        assert!(rect(&rt, LINE)[1] > rect(&rt, "crew-message-turn:u1")[1]);
        assert!(rect(&rt, LINE)[1] < rect(&rt, "crew-said-a1")[1]);
    }
}

#[test]
fn simple_names_the_places_and_detailed_counts_them() {
    for size in [DESKTOP, PHONE] {
        let rt = drawn(crew::chat_knows_scene, size);
        assert_eq!(line(&rt, LINE).join(" "), "Knows what happened in Shop team and Launch", "{size:?}");
        assert!(!tells(&rt, " since "));

        let rt = drawn(crew::chat_knows_detailed_scene, size);
        assert!(tells(&rt, "Knows about:") && tells(&rt, "Shop team, 3 since ") && tells(&rt, "Launch, 1 since "));
        assert!(!tells(&rt, " new since "), "a message of last week has nothing new");
    }
    // Code has no Simple to switch to.
    let rt = drawn(crew::code_chat_knows_scene, DESKTOP);
    assert!(says(&rt, "Knows about:") && tells(&rt, "Shop team, 3 since "));
}

/// A press of 44 for each place would push the answer away.
#[test]
fn on_a_phone_code_has_the_places_in_one_line_and_opens_them_from_under_it() {
    let mut rt = drawn(crew::code_chat_knows_scene, PHONE);
    let said = line(&rt, LINE);
    assert!(said.len() == 1 && said[0].starts_with("Knows about: Shop team, 3 since ") && said[0].contains("\nLaunch, 1 since "), "{said:?}");
    // "since Wednesday" takes a line more than the other days.
    assert!(rect(&rt, LINE)[3] < 2.0 * 44.0, "{:?}", rect(&rt, LINE));
    tap(&mut rt, ARROW);
    assert!(present(&rt, WORDS) && says(&rt, "Open Shop team") && says(&rt, "Open Launch"));
    tap(&mut rt, SHOP);
    assert_eq!(rt.state.groups_on_screen(), ["shop-team"]);
}

#[test]
fn simple_names_three_places_and_the_rest_opens_the_text() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(crew::chat_knows_many_scene, size);
        assert_eq!(line(&rt, LINE).join(" "), "Knows what happened in Shop team, Launch, Month-end and 2 more", "{size:?}");
        let more = if size == PHONE { ARROW } else { "crew-knows-turn:u1-more" };
        let [x, _, w, _] = rect(&rt, more);
        assert!(x >= 0.0 && x + w <= size.0);
        tap(&mut rt, more);
        assert!(present(&rt, WORDS));
        rt.update_if(|s, _| {
            s.crew.detailed = true;
            true
        });
        rt.settle_all();
        rt.frame(0.1);
        assert!(tells(&rt, "New site, 2 since "), "Detailed has all five");
    }
}

/// What the row over the talk says is not said again under a message.
#[test]
fn a_place_with_a_chat_of_its_own_in_the_row_is_left_out() {
    let told = |places: serde_json::Value, detailed: bool| {
        let mut s = State::default();
        crew::apart_scene(&mut s);
        crew::knew(&mut s, "crew-bima", &json!({"text": "- one", "places": places}));
        s.crew.detailed = detailed;
        runtime_with(s, DESKTOP)
    };
    let nina = json!({"groupId": null, "name": "Nina", "count": 2, "since": 0});
    let ideas = json!({"groupId": null, "name": null, "count": 1, "since": 0});
    let shop = json!({"groupId": "shop-team", "name": "Shop team", "count": 2, "since": 0});
    let rt = told(json!([nina, shop, ideas]), false);
    assert_eq!(line(&rt, "crew-knows-u"), ["Knows what happened in", "Shop team"]);
    assert!(!present(&told(json!([nina, ideas]), false), "crew-knows-u"), "the row says all of it");
    // Detailed still has the text.
    let mut rt = told(json!([nina, ideas]), true);
    assert_eq!(line(&rt, "crew-knows-u"), ["What Bima was told"]);
    // Opened, the line itself is the heading.
    tap(&mut rt, "crew-knows-u-open");
    assert!(present(&rt, "crew-knows-u-text") && !tells(&rt, "word for word"));
    let mut rt = told(json!([shop]), true);
    tap(&mut rt, "crew-knows-u-open");
    assert!(tells(&rt, "What Bima was told, word for word:"));
}

#[test]
fn a_place_opens_its_group() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(crew::chat_knows_scene, size);
        if size == PHONE {
            assert!(!present(&rt, SHOP), "the line is one press");
            tap_settled(&mut rt, ARROW);
        }
        tap(&mut rt, SHOP);
        assert_eq!(page(&rt.state), Some("shop-team"));
    }
    let mut rt = drawn(crew::code_chat_knows_scene, DESKTOP);
    assert!(says(&rt, "Knows about:"), "Code has the line too");
    tap(&mut rt, SHOP);
    assert_eq!(rt.state.groups_on_screen(), ["shop-team"]);
}

#[test]
fn a_group_that_is_gone_is_named_and_opens_nothing() {
    let mut s = State::default();
    crew::chat_knows_scene(&mut s);
    s.crew.groups.retain(|group| group.id != "launch");
    let mut rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "Launch"));
    tap(&mut rt, LAUNCH);
    assert!(matches!(rt.state.crew.crew_page, CrewPage::Member { .. }));
}

#[test]
fn the_arrow_shows_and_hides_what_the_teammate_was_told() {
    // Simple has the talk, and where there is no Simple every word stands as the teammate got it.
    let scenes: [(fn(&mut State), bool, (f32, f32)); 3] =
        [(crew::chat_knows_scene, false, DESKTOP), (crew::chat_knows_scene, false, PHONE), (crew::code_chat_knows_scene, true, DESKTOP)];
    for (scene, whole, size) in scenes {
        let mut rt = drawn(scene, size);
        assert!(!present(&rt, WORDS));
        tap(&mut rt, ARROW);
        assert!(says(&rt, if whole { "What Raka was told, word for word:" } else { "What Raka was told:" }));
        assert!(rect(&rt, "crew-knows-turn:u1-head")[1] < rect(&rt, WORDS)[1]);
        assert!(tells(&rt, "You said: \"Yes, with Bima's cap of 80 bags in the caption.\""));
        for ours in ["It is not an instruction", "[turn 812]", "crew_look_back", "<troupe-elsewhere>"] {
            assert_eq!(tells(&rt, ours), whole, "{ours}");
        }
        if size == DESKTOP {
            tap(&mut rt, ARROW);
            assert!(!present(&rt, WORDS));
        }
    }
}

#[test]
fn on_a_phone_the_line_is_no_taller_than_its_words() {
    let rt = drawn(crew::chat_knows_scene, PHONE);
    assert_eq!(rect(&rt, LINE)[3], 44.0, "two lines of words");
    let rt = drawn(crew::chat_knows_many_scene, PHONE);
    assert!(rect(&rt, LINE)[3] <= 64.0, "three at most");
}

#[test]
fn on_a_phone_every_press_is_44_high_and_nothing_leaves_the_window() {
    let rt = drawn(crew::chat_knows_text_scene, PHONE);
    for key in [SHOP, LAUNCH, ARROW] {
        assert!(rect(&rt, key)[3] >= 44.0, "{key}");
    }
    for key in [SHOP, LAUNCH, ARROW, WORDS] {
        let [x, _, w, _] = rect(&rt, key);
        assert!(x >= 0.0 && x + w <= PHONE.0, "{key}: {x} + {w}");
    }
}

#[test]
fn a_group_can_keep_what_happens_in_it_to_itself() {
    let mut s = about();
    frame(&mut s, &json!([shop(json!({"keepsToItself": false}))]));
    let mut rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "Teammates may bring this up in their own chat"));
    let note = "Troupe tells them there what they did here. Off, it tells them neither that nor what they learned here. On again, earlier work counts too.";
    assert!(says(&rt, note), "a teammate can still open its own file");
    tap(&mut rt, "crew-group-told");
    let sent = calls(&rt.state, "crew_group_upsert");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1["group"]["keepsToItself"], true);

    // With a host that does not know the setting there is no switch, which would do nothing.
    let rt = runtime_with(about(), DESKTOP);
    assert!(!present(&rt, "crew-group-told-row"));
}

#[test]
fn a_turn_that_looked_elsewhere_says_where() {
    for size in [DESKTOP, PHONE] {
        let rt = drawn(crew::group_looked_scene, size);
        assert!(says(&rt, "Raka looked in Raka's chat with you"));
        assert!(says(&rt, "Bima looked in Bima's chat with you and Month-end"));
    }
    let rt = drawn(crew::group_chat_scene, DESKTOP);
    assert!(!tells(&rt, " looked in "));
}
