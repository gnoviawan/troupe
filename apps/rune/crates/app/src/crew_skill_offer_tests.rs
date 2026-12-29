//! A skill that a teammate suggests: the card under the right answer in each kind of chat, what it says
//! once it is answered, and the row on Today.

use model::crew::CrewPage;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::DeviceAccess;

use crate::crew::{new_skill_offer as new_offer, skill_invoices as invoices, skill_offer as offer, skills_known as known, until_job as job};
use crate::crew_groups_tests::{frame, live, says, shop, tells, update};
use crate::crew_routines_tests::{answer, calls};
use crate::crew_skill_sheet_tests::sheet_open;
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const SMALL_PHONE: (f32, f32) = (360.0, 780.0);
const NEW: &str = "crew-talk-skill-offer-2";
const CHANGE: &str = "crew-talk-skill-offer-1";
const CHECK: &str = "crew-talk-skill-check-offer-2";
const OPEN: &str = "crew-talk-skill-open-offer-2";
const ON_TODAY: &str = "crew-today-skill-offer-2";

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    let found = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting);
    found.unwrap_or_else(|| panic!("no element keyed {key}")).rect
}

fn hears(rt: &mut Runtime<State>, offers: &[Value]) {
    update(rt, |s| {
        s.crew_skills_watched(&known(&[invoices(&json!({}))], &[], &json!({"offers": offers})));
        s.crew_skill_offers_tick();
    });
}

/// `scene` on screen, as the app's poll has seen it.
fn polled(scene: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    let mut rt = runtime_with(live(scene), size);
    update(&mut rt, State::crew_skill_offers_tick);
    rt
}

#[test]
fn a_suggestion_stands_under_its_answer_and_opens_its_sheet() {
    for size in [DESKTOP, PHONE, SMALL_PHONE] {
        let mut rt = polled(crew::chat_skill_offer_scene, size);
        let (said, card) = (rect(&rt, "crew-said-a1"), rect(&rt, NEW));
        assert!(said[1] + said[3] <= card[1] && card[1] + card[3] <= rect(&rt, "crew-message-turn:u2")[1]);
        assert!(says(&rt, "Bima suggests a skill") && says(&rt, "When the month ends and the invoices go out"));
        assert!(says(&rt, "Bima wants to change a skill"));
        assert!(says(&rt, "“Put the total on top.” becomes “Put the total on page 2.”"));
        let button = rect(&rt, CHECK);
        assert!(button[0] + button[2] <= card[0] + card[2] && card[0] + card[2] <= size.0);
        assert!(size == DESKTOP || button[3] >= 44.0, "a thumb finds it");
        tap_settled(&mut rt, CHECK);
        assert!(sheet_open(&rt) && present(&rt, NEW), "over the chat");
    }
}

#[test]
fn a_kept_one_says_so_in_its_place_and_nothing_moves() {
    for size in [DESKTOP, PHONE] {
        let mut rt = polled(crew::chat_skill_offer_scene, size);
        let (row, next) = (rect(&rt, NEW), rect(&rt, "crew-message-turn:u2"));
        tap_settled(&mut rt, CHECK);
        tap(&mut rt, "crew-skill-keep");
        assert_eq!(calls(&rt.state, "crew_skill_answer")[0].1, json!({"memberId": "bima", "offerId": "offer-2", "keep": true}));
        let kept = new_offer("offer-2", "u1", &json!({"skillId": "invoices", "state": "kept", "added": []}));
        update(&mut rt, |s| answer(s, "crew_skill_answer", Ok(kept)));
        rt.settle_all();
        rt.frame(0.3);
        assert!(!sheet_open(&rt) && !present(&rt, CHECK) && present(&rt, OPEN));
        assert!(says(&rt, "You kept this skill.") && says(&rt, "Bima suggests a skill"), "it was no change");
        assert_eq!(rect(&rt, NEW)[3], row[3], "as high as it was");
        assert_eq!(rect(&rt, "crew-message-turn:u2")[1] - rect(&rt, NEW)[1], next[1] - row[1], "the talk stays where it is");
        tap_settled(&mut rt, OPEN);
        assert_eq!(calls(&rt.state, "crew_skill_get")[0].1, json!({"memberId": "bima", "skillId": "invoices"}));
    }
}

#[test]
fn what_was_refused_or_is_not_open_any_more_says_so() {
    for (state, words) in [("refused", "You said no to this."), ("gone", "This suggestion isn't open any more.")] {
        let mut rt = polled(crew::chat_skill_offer_scene, DESKTOP);
        let closed = new_offer("offer-2", "u1", &json!({"state": state, "added": []}));
        hears(&mut rt, &[closed, offer("offer-1", &json!({}))]);
        assert!(says(&rt, words) && !present(&rt, CHECK) && !present(&rt, OPEN));
    }
}

#[test]
fn what_was_kept_is_one_line_the_next_time() {
    let mut rt = polled(crew::chat_skill_kept_scene, PHONE);
    assert!(says(&rt, "You kept “Monthly invoices”.") && !present(&rt, NEW));
    assert!(!present(&rt, CHANGE) && !tells(&rt, "You said no"), "and what was refused is not told again");
    tap_settled(&mut rt, OPEN);
    assert!(sheet_open(&rt));
}

#[test]
fn the_three_ends_stand_in_one_card_of_a_group() {
    let rt = runtime_with(live(crew::group_skill_answered_scene), DESKTOP);
    for words in ["You kept this skill.", "You said no to this.", "This suggestion isn't open any more."] {
        assert!(says(&rt, words), "{words}");
    }
}

#[test]
fn a_device_that_may_only_look_has_no_button() {
    for (scene, row) in [(crew::chat_skill_offer_scene as fn(&mut State), NEW), (crew::today_skill_offer_scene, ON_TODAY)] {
        let mut s = live(scene);
        s.device_trust.list.current_device_access = Some(DeviceAccess::ViewOnly);
        let rt = runtime_with(s, DESKTOP);
        assert!(present(&rt, row) && !present(&rt, CHECK));
    }
}

#[test]
fn a_suggestion_waits_until_the_job_of_the_same_answer_is_over() {
    let mut rt = polled(crew::chat_skill_offer_scene, DESKTOP);
    update(&mut rt, |s| s.crew_works_watched(&json!({"works": [job(&json!({}))]}), false));
    assert!(present(&rt, "crew-work-beans") && !present(&rt, NEW), "one question at a time");
    assert!(present(&rt, CHANGE), "that of another answer stays");
}

#[test]
fn today_has_a_row_that_opens_the_sheet_and_stays_once_answered() {
    for size in [DESKTOP, PHONE] {
        let mut rt = polled(crew::today_skill_offer_scene, size);
        assert!(says(&rt, "Bima suggests a skill") && says(&rt, "Thank a new cafe"));
        let apart = |rt: &Runtime<State>| rect(rt, "crew-today-skill-offer-1")[1] - rect(rt, ON_TODAY)[1];
        // On a phone it stands below what shows first.
        rt.update(|_, tx| {
            tx.instant();
            tx.scroll_into_view(CHECK);
        });
        rt.settle_all();
        rt.frame(0.1);
        let before = apart(&rt);
        tap_settled(&mut rt, CHECK);
        assert!(sheet_open(&rt), "at {size:?}");
        update(&mut rt, |s| assert!(s.close_crew_sheet()));
        hears(&mut rt, &[new_offer("offer-2", "u1", &json!({"state": "refused", "added": []})), offer("offer-1", &json!({}))]);
        assert!(says(&rt, "You said no to this."));
        assert_eq!(apart(&rt), before, "the next one stays where it is");

        update(&mut rt, |s| s.open_crew_page(CrewPage::Schedule));
        update(&mut rt, State::crew_skill_offers_tick);
        update(&mut rt, |s| s.open_crew_page(CrewPage::Today));
        assert!(!present(&rt, ON_TODAY) && !tells(&rt, "You said no"));
    }
}

#[test]
fn a_new_one_comes_under_those_that_are_there() {
    let mut rt = polled(crew::today_skill_offer_scene, DESKTOP);
    let first = rect(&rt, ON_TODAY)[1];
    // The host has it before the others.
    let newer = new_offer("offer-3", "u1", &json!({}));
    let (two, one) = (new_offer("offer-2", "u1", &json!({})), offer("offer-1", &json!({})));
    hears(&mut rt, &[newer, two, one]);
    assert_eq!(rect(&rt, ON_TODAY)[1], first, "what one is about to press stays");
    assert!(rect(&rt, "crew-today-skill-offer-3")[1] > rect(&rt, "crew-today-skill-offer-1")[1]);
}

/// The group that a new skill came from was deleted before the answer, so the computer keeps it switched
/// off.
#[test]
fn a_kept_one_that_is_off_says_that_too() {
    let mut rt = polled(crew::chat_skill_offer_scene, DESKTOP);
    let kept = new_offer("offer-2", "u1", &json!({"skillId": "invoices", "state": "kept", "added": []}));
    let told = |on: bool| known(&[invoices(&json!({"on": on}))], &[], &json!({"offers": [kept.clone()]}));
    update(&mut rt, |s| s.crew_skills_watched(&told(false)));
    assert!(says(&rt, "You kept this skill. It is switched off."));
    update(&mut rt, |s| s.crew_skills_watched(&told(true)));
    assert!(says(&rt, "You kept this skill."));
}

#[test]
fn a_card_says_that_a_new_skill_counts_only_in_its_group() {
    let mut s = live(crew::today_skill_offer_scene);
    frame(&mut s, &json!([shop(json!({"keepsToItself": true}))]));
    let from = json!({"by": "member", "at": 1, "chatId": "shop-bima", "turnId": "u1", "place": {"kind": "group", "id": "shop-team"}});
    s.crew_skills_watched(&known(&[], &[], &json!({"offers": [new_offer("offer-2", "u1", &json!({"from": from}))]})));
    s.crew_skill_offers_tick();
    assert!(says(&runtime_with(s, DESKTOP), "When the month ends and the invoices go out · only for Shop team"));
}
