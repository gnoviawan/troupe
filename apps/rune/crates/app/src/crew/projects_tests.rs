//! What a person does to the projects of the crew, and what comes of it.

use client::link::Status;
use client::ws::{Command, Output};

use super::*;
use crate::crew_routines_tests::{answer, calls};

const SET: &str = "crew_projects_set";

/// The page of them on a live link, with these on the list.
pub(super) fn with(picked: &[&str]) -> State {
    let mut s = State::default();
    scenes::scene(&mut s);
    s.session.status = Status::Live;
    s.crew.host = Some(s.crew_computer());
    watched(&mut s, picked);
    s
}

/// The computer sends the crew again.
fn watched(s: &mut State, picked: &[&str]) {
    let view = json!({"members": s.crew.members, "takesProjects": true, "projects": picked});
    s.crew_watched(view);
}

/// The lists that went out.
pub(super) fn sent(s: &State) -> Vec<Value> {
    calls(s, SET).into_iter().map(|(_, payload, _)| payload["projects"].clone()).collect()
}

pub(super) fn keeps(s: &mut State, picked: &[&str]) {
    answer(s, SET, Ok(json!({ "projects": picked })));
}

fn notice(s: &State) -> (String, Option<String>, Option<String>) {
    let toast = s.toasts.visible().last().expect("a notice").clone();
    (toast.title, toast.description, toast.action)
}

pub(super) fn press_notice(s: &mut State) {
    let id = s.toasts.visible().last().expect("a notice").id;
    s.run_projects_undo(id);
}

/// The sheet with ticks at these, and "Add".
fn add(s: &mut State, ids: &[&str]) {
    s.pick_crew_projects();
    for id in ids {
        s.tick_project(id);
    }
    s.add_picked_projects();
}

/// The last typed request of one kind.
fn typed(s: &State, want: WsRequestType) -> Option<(u64, Value)> {
    s.session.sync.sent.iter().rev().find_map(|c| match c {
        Command::Call { call, kind, payload, .. } if *kind == want => Some((*call, payload.clone())),
        _ => None,
    })
}

#[test]
fn several_are_added_in_one_go_and_count_once_the_computer_says_so() {
    let mut s = with(&["shop"]);
    add(&mut s, &["labels", "menu"]);
    assert_eq!(sent(&s), [json!(["shop", "labels", "menu"])]);
    assert!(!s.overlays.is_open(sheet::KEY));
    assert_eq!(s.crew_projects(), ["shop", "labels", "menu"]);
    assert_eq!(s.everyones_projects(), ["shop"], "nothing is said to be so before it is");

    keeps(&mut s, &["shop", "labels", "menu"]);
    assert_eq!(s.everyones_projects(), ["shop", "labels", "menu"]);
    assert!(s.toasts.visible().is_empty() && !s.crew_ui.projects.unanswered());
}

#[test]
fn one_that_is_taken_away_goes_at_once_and_undo_puts_it_back_in_its_place() {
    let mut s = with(&["shop", "labels", "stock"]);
    s.take_crew_project("labels");
    assert_eq!((s.crew_projects(), sent(&s)), (vec!["shop".to_owned(), "stock".to_owned()], vec![json!(["shop", "stock"])]));
    assert!(s.toasts.visible().is_empty(), "nothing is said before the computer has done it");

    keeps(&mut s, &["shop", "stock"]);
    let said = ("Your crew no longer knows label-printer".to_owned(), Some("It all stays in Code.".to_owned()), Some("Undo".to_owned()));
    assert_eq!(notice(&s), said);
    press_notice(&mut s);
    assert_eq!(sent(&s)[1], json!(["shop", "labels", "stock"]));
}

#[test]
fn quick_presses_go_out_one_list_after_the_other() {
    let mut s = with(&["shop", "labels", "stock"]);
    s.take_crew_project("shop");
    s.take_crew_project("labels");
    s.take_crew_project("stock");
    assert_eq!((s.crew_projects().len(), sent(&s).len()), (0, 1));
    keeps(&mut s, &["labels", "stock"]);
    assert_eq!(sent(&s)[1], json!([]), "what came meanwhile goes together");
    keeps(&mut s, &[]);
    assert_eq!(notice(&s).0, "Your crew no longer knows 2 projects");
    press_notice(&mut s);
    assert_eq!(sent(&s)[2], json!(["labels", "stock"]));
}

#[test]
fn a_change_from_another_device_stays() {
    let mut s = with(&["shop", "labels"]);
    s.take_crew_project("shop");
    // Somebody added one before this list came there, and the link went down.
    answer(&mut s, SET, Err((CLOSED, "")));
    assert_eq!(s.crew_projects(), ["labels"], "what the person did is not undone on the screen");
    assert!(s.crew_ui.projects.unanswered() && s.toasts.visible().is_empty());
    watched(&mut s, &["shop", "labels", "menu"]);
    assert_eq!(sent(&s)[1], json!(["labels", "menu"]));
}

#[test]
fn a_list_that_came_through_before_the_link_went_is_not_sent_twice() {
    let mut s = with(&["shop", "labels"]);
    s.take_crew_project("shop");
    answer(&mut s, SET, Err((CLOSED, "")));
    watched(&mut s, &["labels"]);
    assert_eq!(sent(&s).len(), 1);
    assert!(!s.crew_ui.projects.unanswered());
    assert_eq!(notice(&s).2.as_deref(), Some("Undo"), "and it is said now");
}

#[test]
fn a_refusal_puts_the_list_back_and_says_why() {
    let limit = "The crew can know 12 projects. Take one away first.";
    for (code, message, words, action) in [
        ("CREW_PROJECTS_LIMIT", limit, limit, None),
        ("CREW_PROJECT_UNKNOWN", "This project is not in Troupe any more.", "This project is not in Troupe any more.", None),
        ("VALIDATION_ERROR", "projects must be an array", AGAIN, Some("Try again")),
        ("CREW_WRITE_FAILED", "disk", "Your computer couldn't save it. Its disk may be full.", Some("Try again")),
    ] {
        let mut s = with(&["shop"]);
        add(&mut s, &["menu"]);
        answer(&mut s, SET, Err((code, message)));
        assert_eq!(s.crew_projects(), ["shop"], "{code}");
        assert_eq!(notice(&s), ("Menu board wasn't added".to_owned(), Some(words.to_owned()), action.map(str::to_owned)), "{code}");
        if action.is_some() {
            press_notice(&mut s);
            assert_eq!(sent(&s).len(), 2, "{code}");
        }
    }
}

#[test]
fn one_that_could_not_be_taken_away_is_back() {
    let mut s = with(&["shop", "labels"]);
    s.take_crew_project("shop");
    answer(&mut s, SET, Err(("CREW_WRITE_FAILED", "disk")));
    assert_eq!((s.crew_projects().len(), notice(&s).0.as_str()), (2, "kopi-arunika-web wasn't taken away"));
}

#[test]
fn a_device_that_may_not_approve_takes_away_and_adds_none() {
    let mut s = with(&["shop", "labels"]);
    add(&mut s, &["menu"]);
    answer(&mut s, SET, Err((APPROVE_NOT_ALLOWED, "no")));
    assert_eq!(notice(&s).1.as_deref(), Some(CANNOT_APPROVE));
    assert_eq!(s.projects_from_elsewhere(), Some(CANNOT_APPROVE));
    s.pick_crew_projects();
    assert!(!s.overlays.is_open(sheet::KEY));

    s.take_crew_project("labels");
    assert_eq!(sent(&s)[1], json!(["shop"]));
    keeps(&mut s, &["shop"]);
    assert_eq!(notice(&s).2, None, "it could not put it back");

    s.device_trust.list.current_device_access = Some(DeviceAccess::ViewOnly);
    s.take_crew_project("shop");
    assert_eq!((s.projects_from_elsewhere(), sent(&s).len()), (Some(ONLY_WATCHES), 2));
}

#[test]
fn one_that_is_gone_from_troupe_can_be_taken_away_for_good() {
    let mut s = with(&["shop", "old"]);
    s.take_crew_project("old");
    keeps(&mut s, &["shop"]);
    assert!(s.toasts.visible().is_empty(), "it has no name, and no way back");
}

#[test]
fn a_folder_becomes_a_project_and_code_stays_where_it_was() {
    let mut s = with(&["shop"]);
    s.pick_crew_projects();
    s.crew_project_picked("/Users/dina/Price lists");
    assert!(typed(&s, WsRequestType::AddProject).is_none(), "picking makes nothing yet");
    s.add_picked_projects();
    let (call, made) = typed(&s, WsRequestType::AddProject).expect("a project on its way");
    assert_eq!((made["name"].as_str(), made["path"].as_str()), (Some("Price lists"), Some("/Users/dina/Price lists")));
    let id = made["id"].as_str().expect("an id").to_owned();
    assert_eq!((s.crew_projects(), sent(&s).len()), (vec!["shop".to_owned(), id.clone()], 0), "the crew is told after that");

    s.apply(Output::Reply { call, result: Ok(None) });
    assert_eq!(sent(&s), [json!(["shop", id])]);
    keeps(&mut s, &["shop", &id]);
    assert_eq!(s.everyones_projects(), ["shop".to_owned(), id]);
    assert_eq!(s.session.projects.store.active_project_id, "shop");
}

/// The ✕ on a row that says "Adding…", before the computer has the project and after.
#[test]
fn a_folder_on_its_way_can_be_taken_away() {
    for made in [false, true] {
        let mut s = with(&["shop"]);
        s.pick_crew_projects();
        s.crew_project_picked("/Users/dina/Price lists");
        s.add_picked_projects();
        let (call, payload) = typed(&s, WsRequestType::AddProject).expect("a project on its way");
        let id = payload["id"].as_str().expect("an id").to_owned();
        if made {
            s.apply(Output::Reply { call, result: Ok(None) });
        }
        s.take_crew_project(&id);
        assert_eq!(s.crew_projects(), ["shop"], "made: {made}");
        if made {
            keeps(&mut s, &["shop", &id]);
            assert_eq!(sent(&s), [json!(["shop", id]), json!(["shop"])]);
            keeps(&mut s, &["shop"]);
        } else {
            s.apply(Output::Reply { call, result: Ok(None) });
            assert!(sent(&s).is_empty() && s.toasts.visible().is_empty(), "the crew never knew it");
        }
        assert!(s.crew_projects() == ["shop"] && !s.crew_ui.projects.unanswered(), "made: {made}");
    }
}

#[test]
fn a_folder_that_became_no_project_says_so() {
    let mut s = with(&["shop"]);
    s.pick_crew_projects();
    s.crew_project_picked("/Users/dina/Price lists");
    s.add_picked_projects();
    let (call, _) = typed(&s, WsRequestType::AddProject).expect("a project on its way");
    let refused = WsError { code: "CREW_WRITE_FAILED".into(), message: String::new(), details: None };
    s.apply(Output::Reply { call, result: Err(refused) });
    assert_eq!((s.crew_projects(), notice(&s).0.as_str()), (vec!["shop".to_owned()], "Price lists wasn't added"));
    assert!(sent(&s).is_empty() && !s.crew_ui.projects.unanswered());
}

#[test]
fn a_picked_folder_that_is_a_project_gets_its_tick() {
    let mut s = with(&["shop"]);
    s.pick_crew_projects();
    s.crew_project_picked("/Users/dina/Code/label-printer/");
    assert_eq!((s.crew_ui.projects.picker.picked.clone(), s.crew_ui.projects.picker.folders.len()), (vec!["labels".to_owned()], 0));
    s.crew_project_picked("/Users/dina/Code/label-printer");
    assert_eq!(s.crew_ui.projects.picker.picked.len(), 1, "twice is once");
    s.crew_project_picked("/Users/dina/Code/kopi-arunika-web");
    assert_eq!(s.crew_ui.projects.picker.said.as_deref(), Some("Your crew knows kopi-arunika-web already."));
}

#[test]
fn an_archived_project_comes_back_to_code_with_add() {
    let mut s = with(&["shop"]);
    for menu in s.session.projects.store.projects.iter_mut().filter(|p| p.id == "menu") {
        menu.is_archived = Some(true);
    }
    s.pick_crew_projects();
    assert!(!s.projects_to_add().any(|p| p.id == "menu"), "it is not offered by itself");
    s.crew_project_picked("/Users/dina/Code/menu-board");
    s.add_picked_projects();
    let (_, payload) = typed(&s, WsRequestType::UpdateProject).expect("it comes back");
    assert_eq!(payload, json!({"projectId": "menu", "isArchived": false}));
    assert!(typed(&s, WsRequestType::AddProject).is_none());
}

#[test]
fn the_sheet_takes_no_more_than_there_is_room_for() {
    let have: Vec<String> = (0..11).map(|n| format!("p{n}")).collect();
    let mut s = with(&have.iter().map(String::as_str).collect::<Vec<_>>());
    s.pick_crew_projects();
    s.tick_project("shop");
    s.tick_project("labels");
    assert_eq!(s.crew_ui.projects.picker.picked, ["shop"]);
    s.crew_project_picked("/Users/dina/Price lists");
    assert_eq!(s.crew_ui.projects.picker.said.as_deref(), Some(FULL));
    s.tick_project("shop");
    s.tick_project("labels");
    assert_eq!(s.crew_ui.projects.picker.picked, ["labels"], "one out makes room for another");
}

#[test]
fn only_what_goes_on_in_code_is_counted() {
    let mut s = with(&["shop", "labels"]);
    let words = |s: &State, id: &str| s.project_now_words(s.project_chats().get(id));
    assert_eq!(words(&s, "shop").as_deref(), Some("2 chats at work"));
    assert_eq!(words(&s, "labels").as_deref(), Some("1 chat needs you · 1 at work"));
    assert_eq!(words(&s, "stock").as_deref(), Some("Nothing right now"));

    // A teammate's own chat in the same project has a page in Crew.
    s.crew.members[0].chat_id = Some("own".into());
    let record = serde_json::from_value(json!({"busy": true, "needsYou": false, "projectId": "stock"})).expect("a chat");
    s.rail.live.activity.sessions.insert("own".into(), record);
    assert_eq!(words(&s, "stock").as_deref(), Some("Nothing right now"));

    // The link dropped: a number stays, and nobody says that nothing goes on.
    s.rail.live.heard = Heard::Old;
    assert_eq!(words(&s, "shop").as_deref(), Some("2 chats at work"));
    assert_eq!(words(&s, "stock").as_deref(), Some("Checking…"));
    s.rail.live.heard = Heard::HasNone;
    assert_eq!(words(&s, "stock"), None);
}

#[test]
fn another_computer_has_projects_of_its_own() {
    let mut s = with(&["shop", "labels"]);
    s.take_crew_project("shop");
    keeps(&mut s, &["labels"]);
    s.pick_crew_projects();
    s.take_crew_project("labels");
    s.forget_projects();
    assert!(!s.crew_ui.projects.unanswered() && !s.overlays.is_open(sheet::KEY));
    assert!(s.toasts.visible().iter().all(|toast| toast.action.is_none()), "no Undo for a list of before");
}
