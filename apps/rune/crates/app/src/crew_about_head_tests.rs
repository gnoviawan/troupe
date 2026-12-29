//! The head of a teammate's page: what it says of them, and where its two buttons lead.

use client::ws::Command;
use model::crew::{CrewPage, WorkspaceMode};
use rune::Runtime;
use troupe_protocol::ws::WsRequestType;

use crate::crew_initiative_tests::{rect, text_of};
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
fn the_head_says_on_one_line_what_the_teammate_does() {
    for size in [DESKTOP, PHONE, (320.0, 640.0)] {
        let rt = show(crew::about_job_saved_scene, size);
        let job = rt.state.crew.members.iter().find(|m| m.id == "mia").expect("Mia").job.clone();
        assert_eq!(text_of(&rt, "crew-about-title"), Some(format!("{job} · answers customers on WhatsApp")), "{size:?}");
        let (head, title) = (rect(&rt, "crew-about-head"), rect(&rt, "crew-about-title"));
        assert!(title[3] < 24.0 && title[0] + title[2] <= head[0] + head[2] + 0.5, "one line in {head:?}: {title:?}");
    }
}

#[test]
fn the_head_has_only_the_job_while_nothing_is_written_under_it() {
    let mut s = State::default();
    crew::about_job_saved_scene(&mut s);
    s.crew.roles.clear();
    let job = s.crew.members.iter().find(|m| m.id == "mia").expect("Mia").job.clone();
    let rt = runtime_with(s, DESKTOP);
    assert_eq!(text_of(&rt, "crew-about-title"), Some(job));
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
fn a_phone_has_a_pencil_beside_the_name_and_the_tabs_right_under_it() {
    for scene in [crew::about_scene as Scene, crew::code_about_from_home_scene] {
        let mut rt = show(scene, PHONE);
        let (head, edit, tabs) = (rect(&rt, "crew-about-head"), rect(&rt, "crew-member-edit"), rect(&rt, "crew-about-tabs-line"));
        assert_eq!((edit[2], edit[3]), (44.0, 44.0));
        assert!(edit[1] >= head[1] - 0.5 && edit[1] + edit[3] <= head[1] + head[3] + 0.5, "{edit:?} in {head:?}");
        assert!(edit[0] + edit[2] <= PHONE.0, "{edit:?} is on the screen");
        assert!(head[3] <= 50.0 && (tabs[1] - head[1] - head[3] - 18.0).abs() < 1.0, "{tabs:?} under {head:?}");
        tap(&mut rt, "crew-member-edit");
        assert!(rt.state.crew_ui.editor.is_some(), "it opens the name and the face");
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

/// The lines of a page stand between its parts, and the tabs have their own line over the first.
#[test]
fn the_job_has_a_line_between_its_parts_and_none_over_the_first() {
    for scene in [crew::about_scene as Scene, crew::code_about_scene] {
        let rt = show(scene, DESKTOP);
        let all: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting).collect();
        let top = |words: &str| all.iter().find(|e| e.text.as_deref() == Some(words)).unwrap_or_else(|| panic!("no {words}")).rect[1];
        let (tabs, what, where_) = (rect(&rt, "crew-about-tabs-line")[1], top("What Mia does"), top("Where Mia works"));
        let lines = |from: f32, to: f32| all.iter().filter(|e| e.key.as_deref() == Some("rule") && e.rect[1] > from && e.rect[1] < to).count();
        assert_eq!((lines(tabs, what), lines(what, where_)), (0, 1), "the tabs at {tabs}, the parts at {what} and {where_}");
    }
}
