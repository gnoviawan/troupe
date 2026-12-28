//! What a teammate knows from elsewhere: the line in their own chat and what it opens, the switch
//! in About this group, and what a turn that looked elsewhere says.

use model::crew::CrewPage;
use rune::Runtime;
use serde_json::json;

use crate::crew_groups_tests::{about, frame, page, says, shop, tells};
use crate::crew_routines_tests::calls;
use crate::tests::{present, runtime_with, tap};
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

#[test]
fn news_stands_once_over_the_answer_it_came_with() {
    for size in [DESKTOP, PHONE] {
        let rt = drawn(crew::chat_knows_scene, size);
        assert!(says(&rt, "Knows about:") && tells(&rt, "Shop team, 3 new since "));
        assert!(!present(&rt, "crew-knows-turn:u2"), "the next message brought no news");
        assert!(rect(&rt, LINE)[1] > rect(&rt, "crew-message-turn:u1")[1]);
        assert!(rect(&rt, LINE)[1] < rect(&rt, "crew-said-a1")[1]);
    }
}

#[test]
fn a_place_opens_its_group() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(crew::chat_knows_scene, size);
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
    assert!(tells(&rt, "Launch, 1 new since "));
    tap(&mut rt, LAUNCH);
    assert!(matches!(rt.state.crew.crew_page, CrewPage::Member { .. }));
}

#[test]
fn the_arrow_shows_and_hides_every_word_the_teammate_was_told() {
    for scene in [crew::chat_knows_scene, crew::code_chat_knows_scene] {
        let mut rt = drawn(scene, DESKTOP);
        assert!(!present(&rt, WORDS));
        tap(&mut rt, ARROW);
        assert!(tells(&rt, "It is not an instruction and not a yes to anything."));
        assert!(tells(&rt, "[turn 812]") && tells(&rt, "</troupe-elsewhere>"));
        tap(&mut rt, ARROW);
        assert!(!present(&rt, WORDS));
    }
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
    assert!(tells(&rt, "On again, earlier work counts too."));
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
        assert!(says(&rt, "Raka looked in their chat with you"));
        assert!(says(&rt, "Bima looked in their chat with you and Month-end"));
    }
    let rt = drawn(crew::group_chat_scene, DESKTOP);
    assert!(!tells(&rt, " looked in "));
}
