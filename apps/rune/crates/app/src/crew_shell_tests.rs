//! Crew's rail and phone chrome against the design: counts, section lines, tabs and headers.
use rune::Runtime;
use serde_json::json;

use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};
use model::crew::CrewPage;

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);

fn label(rt: &Runtime<State>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .and_then(|e| e.label)
}

fn x_of(rt: &Runtime<State>, words: &str) -> f32 {
    rt.elements()
        .iter()
        .find(|e| e.text.as_deref() == Some(words) && !e.exiting && e.rect[0] < 248.0)
        .unwrap_or_else(|| panic!("no text {words}"))
        .rect[0]
}

fn phone(scene: fn(&mut State)) -> Runtime<State> {
    let mut s = State::default();
    scene(&mut s);
    runtime_with(s, PHONE)
}

#[test]
fn the_rail_counts_each_waiting_chat_or_request_once() {
    let mut s = State::default();
    crew::today_waiting_scene(&mut s);
    // Leo's request also marks his chat; the Code chat is not the crew's.
    s.rail
        .live
        .activity
        .replace(json!({"sessions":{"crew-leo":{"needsYou":true},"code-chat":{"needsYou":true}}}))
        .unwrap();
    let rt = runtime_with(s, DESKTOP);
    assert_eq!(
        label(&rt, "crew-nav-Today-count").as_deref(),
        Some("3 things need you")
    );
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.role == "heading" && e.text.as_deref() == Some("3 things need you")),
        "Today says the same"
    );
    for member in ["leo", "raka", "bima"] {
        assert_eq!(
            label(&rt, &format!("crew-member-{member}-count")).as_deref(),
            Some("1 thing needs you"),
            "{member}"
        );
    }
}

#[test]
fn the_rails_sections_share_one_line() {
    let mut s = State::default();
    crew::members_scene(&mut s);
    let rt = runtime_with(s, DESKTOP);
    assert_eq!(x_of(&rt, "Groups"), 18.0);
    assert_eq!(x_of(&rt, "No groups yet"), 20.0);
}

#[test]
fn the_phone_tabs_mark_the_page_and_crew_opens_the_list() {
    let mut rt = phone(crew::first_scene);
    for tab in ["Today", "Crew", "Schedule"] {
        assert!(present(&rt, &format!("crew-phone-tab-{tab}")), "{tab}");
    }
    let ink = |rt: &Runtime<State>, words: &str| {
        rt.elements()
            .into_iter()
            .find(|e| {
                e.text.as_deref() == Some(words)
                    && !e.exiting
                    && e.path.contains(&format!("crew-phone-tab-{words}"))
            })
            .and_then(|e| e.text_color)
            .expect("a tab label")
    };
    assert_ne!(ink(&rt, "Today"), ink(&rt, "Schedule"));
    tap_settled(&mut rt, "crew-phone-tab-Schedule");
    assert_eq!(rt.state.crew.crew_page, CrewPage::Schedule);
    assert_ne!(ink(&rt, "Today"), ink(&rt, "Schedule"));
    assert_eq!(ink(&rt, "Today"), ink(&rt, "Crew"));
    tap_settled(&mut rt, "crew-phone-tab-Crew");
    assert!(present(&rt, "crew-drawer"));
    assert!(present(&rt, "crew-member-mia"));
}

#[test]
fn a_phone_chat_has_one_header_and_a_way_back() {
    let mut rt = phone(crew::phone_scene);
    assert!(present(&rt, "crew-member-head"));
    assert!(!present(&rt, "crew-phone-header"), "one header, not two");
    assert!(!present(&rt, "crew-phone-tabs"), "a chat takes the screen");
    tap(&mut rt, "crew-member-back");
    assert_eq!(rt.state.crew.crew_page, CrewPage::Today);
    assert!(present(&rt, "crew-phone-header") && present(&rt, "crew-phone-tabs"));

    let rt = phone(crew::about_scene);
    assert!(present(&rt, "crew-about-bar"));
    assert!(
        !present(&rt, "crew-phone-header"),
        "About has its own header"
    );
    assert!(present(&rt, "crew-phone-tab-Crew"));
}

#[test]
fn a_phone_shows_the_paused_banner_under_the_header() {
    let top = |rt: &Runtime<State>, key: &str| {
        rt.elements()
            .iter()
            .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
            .unwrap_or_else(|| panic!("{key} is on screen"))
            .rect[1]
    };
    let scenes: [(fn(&mut State), &str); 3] = [
        (crew::first_scene, "crew-phone-header"),
        (crew::phone_scene, "crew-member-head"),
        (crew::about_scene, "crew-about-bar"),
    ];
    for (scene, header) in scenes {
        let mut s = State::default();
        scene(&mut s);
        s.crew.paused_until = Some(crate::ids::now_ms() as u64 + 86_400_000);
        let rt = runtime_with(s, PHONE);
        assert!(
            top(&rt, "crew-record-banner") > top(&rt, header),
            "{header} comes first"
        );
    }
}

#[test]
fn a_phone_page_without_a_member_still_has_a_way_back() {
    let mut s = State::default();
    crew::members_scene(&mut s);
    s.crew.open_page(CrewPage::Member { id: "gone".into() });
    let mut rt = runtime_with(s, PHONE);
    tap(&mut rt, "crew-phone-back");
    assert_eq!(rt.state.crew.crew_page, CrewPage::Today);
}

#[test]
fn the_phone_hire_page_closes_from_its_header() {
    let mut rt = phone(crew::hire_scene);
    assert!(!present(&rt, "crew-phone-tabs"));
    tap(&mut rt, "crew-phone-hire-back");
    tap(&mut rt, "crew-phone-hire-close");
    assert!(rt.state.crew_ui.editor.is_none());
    assert!(present(&rt, "crew-phone-tabs"));
}
