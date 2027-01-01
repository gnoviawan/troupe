use serde_json::json;

use super::*;
use crate::crew;
use crate::tests::{present, runtime_with, tap, tap_settled};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);

fn scene(fill: fn(&mut State)) -> State {
    let mut s = State::default();
    fill(&mut s);
    s
}

fn says(rt: &rune::Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

#[test]
fn the_switch_lists_the_computers_and_opens_one_in_crew() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(scene(crew::switch_computers_scene), size);
        rt.settle_all();
        assert!(says(&rt, "Computers") && says(&rt, "Shop Mac mini") && says(&rt, "3 need you"), "{size:?}");
        // Code, Crew, a line and the title of the group come first, then this computer.
        tap_settled(&mut rt, "workspace-switch-item5");
        assert_eq!(rt.state.host_switcher.switched_hosts, ["shop-mac"], "{size:?}");
        assert!(!present(&rt, "workspace-switch-menu"), "the menu is gone");

        // The shop's computer remembers Code for this device. The person came from Crew.
        let s = &mut rt.state;
        let code = serde_json::to_value(State::default().crew.record()).expect("a place");
        s.crew_place_read(Ok(Some(json!({ "value": code.clone() }))));
        assert_eq!(s.crew.mode, WorkspaceMode::Crew, "{size:?}");
        s.crew_place_read(Ok(Some(json!({ "value": code }))));
        assert_eq!(s.crew.mode, WorkspaceMode::Code, "only the once");
    }
}

#[test]
fn one_computer_is_no_group() {
    let mut s = scene(crew::switch_scene);
    s.remote_hosts = Default::default();
    assert!(!says(&runtime_with(s, DESKTOP), "Computers"));
}

#[test]
fn a_computer_that_is_off_is_said_with_a_way_on() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(scene(crew::computer_off_scene), size);
        assert!(says(&rt, "Can't reach Shop Mac mini") && says(&rt, "Try now") && says(&rt, "Open this computer"), "{size:?}");
        tap(&mut rt, "crew-computer-open");
        assert_eq!(rt.state.host_switcher.switched_hosts, [model::remote_cache::LOCAL_HOST_ID], "{size:?}");
    }
}

#[test]
fn a_link_that_blinks_says_nothing() {
    let mut s = scene(crew::computer_off_scene);
    for (tries, off) in [(1, false), (3, true)] {
        s.session.status = Status::Reconnecting { tries, delay_s: 1.0 };
        assert_eq!(is_off(&s), off, "{tries} tries");
    }
    // It tries again by itself, so there is no button for that.
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-computer-off") && !present(&rt, "crew-computer-try"));
}

/// An update stops the computer on purpose, and it is back soon.
#[test]
fn a_computer_that_stopped_on_purpose_has_a_few_seconds_to_come_back() {
    let mut s = scene(crew::computer_off_scene);
    s.session.connection = Default::default();
    s.now = 100.0;
    s.session.connection.note_control(&Status::HostOffline, s.now);
    let (_, wake) = s.connection_tick();
    assert!(!is_off(&s));
    s.now = wake.expect("the time to say it");
    assert!(s.now > 103.0 && s.now < 110.0, "{}", s.now);
    let (changed, _) = s.connection_tick();
    assert!(changed && is_off(&s));
    s.session.connection.note_control(&Status::Live, s.now);
    s.session.connection.note_control(&Status::HostOffline, s.now);
    assert!(!is_off(&s), "the next time it has them again");
}

#[test]
fn over_a_talk_it_is_one_line_with_one_button() {
    for (size, tall) in [(DESKTOP, 36.0), (PHONE, 44.0)] {
        let mut s = scene(crew::computer_off_chat_scene);
        let line = |s: State| {
            let rt = runtime_with(s, size);
            let row = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("crew-computer-off")).expect("the line");
            assert!((row.rect[3] - tall).abs() < 0.5, "{:?} at {size:?}", row.rect);
            assert!(says(&rt, "Can't reach Shop Mac mini"));
            (present(&rt, "crew-computer-try"), present(&rt, "crew-computer-open"), rt.state)
        };
        let (again, other, state) = line(s);
        assert!(again && !other, "{size:?}");
        s = state;
        s.session.status = Status::Reconnecting { tries: 3, delay_s: 1.0 };
        let (again, other, _) = line(s);
        assert!(!again && other, "{size:?}");
    }
}

/// The pill that a chat has in Code lay over the person's message and said the same again.
#[test]
fn a_talk_says_only_once_that_its_computer_is_off() {
    const PILL: &str = "chat-transport-crew-mia";
    for size in [DESKTOP, PHONE] {
        let mut s = scene(crew::computer_off_chat_scene);
        s.lifecycle_tick(1.0);
        assert_eq!(s.transport_pill_shown(), Some(true), "a chat in Code has it");
        let rt = runtime_with(s, size);
        assert!(present(&rt, "crew-computer-off") && !present(&rt, PILL), "{size:?}");

        // In the first seconds the line is not there yet, and the pill does not come in its place.
        let mut s = rt.state;
        s.session.connection = Default::default();
        assert!(!is_off(&s));
        let rt = runtime_with(s, size);
        assert!(!present(&rt, "crew-computer-off") && !present(&rt, PILL), "{size:?}");

        // A link that is tried again says so, until the line does.
        let mut s = rt.state;
        s.session.status = Status::Reconnecting { tries: 1, delay_s: 1.0 };
        s.now += 10.0;
        assert!(present(&runtime_with(s, size), PILL), "{size:?}");
    }
}
