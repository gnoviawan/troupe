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
        assert_eq!(rt.state.crew.mode, WorkspaceMode::Crew);
        assert!(!present(&rt, "workspace-switch-menu"), "the menu is gone");
    }
}

#[test]
fn one_computer_is_no_group() {
    let mut s = scene(crew::switch_scene);
    s.remote_hosts = Default::default();
    assert!(!says(&runtime_with(s, DESKTOP), "Computers"));
}

/// The other computer remembers Code for this device. The person came from Crew.
#[test]
fn a_computer_opened_from_crew_opens_in_crew() {
    let mut s = State::default();
    let code = serde_json::to_value(s.crew.record()).expect("a place");
    assert_eq!(s.crew.mode, WorkspaceMode::Code);
    s.arrive_in(WorkspaceMode::Crew);
    assert_eq!(s.crew.mode, WorkspaceMode::Crew, "at once");
    s.crew_place_read(Ok(Some(json!({ "value": code.clone() }))));
    assert_eq!(s.crew.mode, WorkspaceMode::Crew, "and after its place was read");
    s.crew_place_read(Ok(Some(json!({ "value": code }))));
    assert_eq!(s.crew.mode, WorkspaceMode::Code, "only the once");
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
