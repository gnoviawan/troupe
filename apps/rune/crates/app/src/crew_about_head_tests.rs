//! The head of a teammate's page: what it says of them, and where its two buttons lead.

use client::ws::Command;
use model::crew::{CrewPage, WorkspaceMode};
use rune::Runtime;
use troupe_protocol::ws::WsRequestType;

use crate::crew_initiative_tests::rect;
use crate::tests::{present, runtime_with, tap};
use crate::{State, crew};

type Scene = fn(&mut State);

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const OPEN: &str = "crew-about-open-chat";

fn show(scene: Scene, size: (f32, f32)) -> Runtime<State> {
    let mut s = State::default();
    scene(&mut s);
    runtime_with(s, size)
}

#[test]
fn open_chat_stands_first_and_leads_to_the_chat_in_crew() {
    let mut rt = show(crew::about_scene, DESKTOP);
    let (open, edit) = (rect(&rt, OPEN), rect(&rt, "crew-member-edit"));
    assert!(open[0] + open[2] <= edit[0] && (open[1] - edit[1]).abs() < 0.5, "{open:?} then {edit:?}");
    tap(&mut rt, OPEN);
    let s = &rt.state;
    assert_eq!(s.crew.crew_page, CrewPage::Member { id: "mia".into() });
    assert!(!s.crew_ui.about && s.in_crew());
    assert!(!present(&rt, "crew-about-page"));
}

#[test]
fn open_chat_opens_the_teammates_tab_in_code() {
    for size in [DESKTOP, PHONE] {
        let mut rt = show(crew::code_about_from_home_scene, size);
        let asked = |s: &State| s.session.sync.sent.iter().filter(|c| matches!(c, Command::Call { kind: WsRequestType::CrewMemberOpenChat, .. })).count();
        let before = asked(&rt.state);
        tap(&mut rt, OPEN);
        assert_eq!(rt.state.crew.mode, WorkspaceMode::Code, "{size:?}");
        assert_eq!(rt.state.crew_ui.code_open.as_ref().map(|(id, _)| id.as_str()), Some("mia"), "{size:?}");
        assert_eq!(asked(&rt.state), before + 1, "{size:?}");
    }
}

#[test]
fn a_phone_whose_way_back_is_the_chat_has_no_second_way_there() {
    for scene in [crew::about_scene as Scene, crew::code_about_scene] {
        let rt = show(scene, PHONE);
        assert!(present(&rt, "crew-member-edit") && !present(&rt, OPEN));
    }
}

#[test]
fn the_head_keeps_room_for_the_name_in_a_narrow_window() {
    for width in [800.0, 1024.0, 1440.0] {
        let rt = show(crew::about_scene, (width, 900.0));
        let (head, title) = (rect(&rt, "crew-about-head"), rect(&rt, "crew-about-title"));
        let (open, edit) = (rect(&rt, OPEN), rect(&rt, "crew-member-edit"));
        assert!(title[0] + title[2] <= open[0], "{title:?} before {open:?} at {width}");
        // An icon alone is reached a little past its drawing.
        assert!(edit[0] + edit[2] <= head[0] + head[2] + 7.0, "{edit:?} in {head:?} at {width}");
        assert!(open[0] - head[0] > 150.0, "{open:?} in {head:?} at {width}");
    }
}
