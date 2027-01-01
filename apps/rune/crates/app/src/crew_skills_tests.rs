//! The skills of a teammate in About → Abilities: what each row says and does, the switches, and what
//! stands there while the host has not said, cannot say, or knows no skills.

use client::ws::{Command, Output};
use model::crew_skills::Status;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsWatchName};

use crate::crew_groups_tests::{disabled, live, says, tells};
use crate::crew_routines_tests::{answer, calls};
use crate::sync::CLOSED;
use crate::crew_skill_sheet_tests::sheet_open;
use crate::tests::{present, runtime_with, tap};
use crate::{State, crew};
use crate::crew::{skill_frame as frame, skill_invoices as invoices, skill_row};

/// Tall, so that every row is in sight.
const DESKTOP: (f32, f32) = (1440.0, 1400.0);
const PHONE: (f32, f32) = (390.0, 1900.0);
const SET: &str = "crew_skill_set";

fn drawn(scene: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    runtime_with(live(scene), size)
}

fn update(rt: &mut Runtime<State>, change: impl FnOnce(&mut State)) {
    rt.update_if(|s, _| {
        change(s);
        true
    });
    rt.frame(1.0);
    rt.frame(1.016);
}

fn reply(rt: &mut Runtime<State>, kind: &str, result: Result<Value, (&str, &str)>) {
    update(rt, |s| answer(s, kind, result));
}

/// A refusal with its reason, as the host writes it.
fn refuse(rt: &mut Runtime<State>, kind: &str, reason: &str) {
    let call = calls(&rt.state, kind).last().expect("a request on the wire").0;
    let error = WsError { code: "VALIDATION_ERROR".into(), message: String::new(), details: Some(json!({"reason": reason})) };
    update(rt, |s| s.apply(Output::Reply { call, result: Err(error) }));
}

/// Bima's part of the list, as the host answers a switch.
fn bima(skills: &[Value]) -> Value {
    frame(skills, &[])["members"][0].clone()
}

#[test]
fn every_row_says_what_a_person_has_to_know_of_it() {
    for size in [DESKTOP, PHONE] {
        let rt = drawn(crew::about_skills_scene, size);
        assert!(says(&rt, "Monthly invoices") && says(&rt, "When the month ends and the invoices go out"));
        assert!(tells(&rt, "From Mia"), "a copy says whose it was");
        assert!(says(&rt, "Only for Board team"));
        assert!(tells(&rt, "Not used since"));
        assert!(says(&rt, "Its file was changed on your computer"));
        assert!(says(&rt, "Bima suggests this skill. An address or a number in it is not from you."));
        assert!(!tells(&rt, "skills/monthly-invoices"), "the folder is for Detailed");
        assert!(says(&rt, "Bima wants to change this skill. It changes or takes out a line of yours."));
        for key in ["crew-skill-check-stock", "crew-skill-check-tax", "crew-skill-offer-check-offer-2", "crew-skill-switch-invoices"] {
            assert!(present(&rt, key), "{key}");
        }
        for key in ["crew-skill-switch-stock", "crew-skill-switch-tax"] {
            assert!(!present(&rt, key), "{key}: what waits stands in the place of the switch");
        }
    }
}

#[test]
fn detailed_and_code_say_where_a_skill_comes_from() {
    for scene in [crew::about_skills_detailed_scene as fn(&mut State), crew::code_about_skills_scene] {
        let rt = drawn(scene, DESKTOP);
        assert!(tells(&rt, "Taught in chat") && tells(&rt, "used 4 times") && tells(&rt, "skills/monthly-invoices"));
    }
}

#[test]
fn a_switch_moves_when_the_host_did_it() {
    let mut rt = drawn(crew::about_skills_scene, DESKTOP);
    tap(&mut rt, "crew-skill-switch-invoices");
    let sent = calls(&rt.state, SET);
    assert_eq!(sent[0].1, json!({"memberId": "bima", "skillId": "invoices", "on": false}));
    assert!(!sheet_open(&rt), "the switch does not open the skill");
    assert!(disabled(&rt, "crew-skill-switch-invoices"));
    tap(&mut rt, "crew-skill-switch-invoices");
    assert_eq!(calls(&rt.state, SET).len(), 1, "one press, one request");
    assert!(rt.state.crew_ui.skills.list.skill("bima", "invoices").is_some_and(|skill| skill.on));

    reply(&mut rt, SET, Ok(bima(&[invoices(&json!({"on": false}))])));
    assert!(rt.state.crew_ui.skills.list.skill("bima", "invoices").is_some_and(|skill| !skill.on));
    assert!(!disabled(&rt, "crew-skill-switch-invoices"));
}

#[test]
fn a_switch_that_did_not_move_says_why_under_its_row() {
    let mut rt = drawn(crew::about_skills_scene, DESKTOP);
    tap(&mut rt, "crew-skill-switch-late");
    refuse(&mut rt, SET, "groupIsGone");
    assert!(tells(&rt, "The group it was learned in is gone."));
    tap(&mut rt, "crew-skill-switch-late");
    assert!(!tells(&rt, "The group it was learned in is gone."), "it is tried again");
    reply(&mut rt, SET, Err((CLOSED, "")));
    assert!(says(&rt, "Could not change it. Your computer did not answer."));
    assert!(!disabled(&rt, "crew-skill-switch-late"));
}

/// The switch was moved and only the answer was lost, or it was not. The list shows which.
#[test]
fn the_next_list_takes_away_that_nobody_knew_whether_a_switch_moved() {
    let mut rt = drawn(crew::about_skills_scene, DESKTOP);
    tap(&mut rt, "crew-skill-switch-invoices");
    reply(&mut rt, SET, Err((CLOSED, "")));
    let now = frame(&[invoices(&json!({"on": false}))], &[]);
    update(&mut rt, |s| s.crew_skills_watched(&now));
    assert!(!tells(&rt, "Could not change it."));

    tap(&mut rt, "crew-skill-switch-invoices");
    refuse(&mut rt, SET, "tooManyOn");
    update(&mut rt, |s| s.crew_skills_watched(&now));
    assert!(tells(&rt, "Bima can follow 20 skills at a time."), "a no of the computer stays");
}

#[test]
fn the_21st_skill_stays_off_and_nothing_is_sent() {
    let mut s = live(crew::about_skills_scene);
    let mut many: Vec<Value> = (0..20).map(|n| skill_row(&format!("s{n}"), &format!("Skill {n}"), "It rains", &json!({}))).collect();
    many.insert(0, invoices(&json!({"on": false})));
    s.crew_skills_watched(&frame(&many, &[]));
    let mut rt = runtime_with(s, (1440.0, 2600.0));
    tap(&mut rt, "crew-skill-switch-invoices");
    assert!(says(&rt, "Bima can follow 20 skills at a time. Switch one off first."));
    assert!(calls(&rt.state, SET).is_empty());
}

#[test]
fn learning_is_switched_off_for_one_teammate() {
    let mut rt = drawn(crew::about_skills_empty_scene, DESKTOP);
    assert!(says(&rt, "No skills yet. Correct Bima in a chat, or teach a skill here."));
    tap(&mut rt, "crew-skill-learns-switch");
    assert_eq!(calls(&rt.state, SET)[0].1, json!({"memberId": "bima", "learns": false}));
}

#[test]
fn what_is_not_known_is_told_and_can_be_asked_again() {
    let rt = drawn(crew::about_skills_loading_scene, DESKTOP);
    assert!(says(&rt, "Loading the skills…") && !present(&rt, "crew-skill-teach"));

    let watches = |s: &State| {
        let asks = |c: &&Command| matches!(c, Command::Watch { watch: WsWatchName::Crew, scope } if scope == "skills");
        s.session.sync.sent.iter().filter(asks).count()
    };
    for (scene, words) in [
        (crew::about_skills_failed_scene as fn(&mut State), "Could not load the skills"),
        (crew::about_skills_older_scene, "Update it to teach Bima skills."),
    ] {
        let mut rt = drawn(scene, PHONE);
        assert!(says(&rt, words) && !present(&rt, "crew-skill-teach") && !present(&rt, "crew-skill-learns-switch"));
        update(&mut rt, |s| s.crew.loaded = true);
        let before = watches(&rt.state);
        tap(&mut rt, "crew-about-skills-retry");
        assert_eq!(watches(&rt.state), before + 1);
        assert_eq!(rt.state.crew_ui.skills.list.status, Status::Loading);
    }
}

#[test]
fn a_device_that_may_only_look_reads_and_moves_nothing() {
    let mut rt = drawn(crew::about_skills_view_only_scene, DESKTOP);
    assert!(says(&rt, "Monthly invoices") && !present(&rt, "crew-skill-teach"));
    assert!(!present(&rt, "crew-skill-check-stock") && !present(&rt, "crew-skill-offer-check-offer-2"));
    assert!(tells(&rt, "Bima wants to change this skill.") && says(&rt, "Its file was changed on your computer"));
    assert!(disabled(&rt, "crew-skill-switch-invoices") && disabled(&rt, "crew-skill-learns-switch"));
    tap(&mut rt, "crew-skill-switch-invoices");
    assert!(calls(&rt.state, SET).is_empty());
}

/// A newer Troupe saved them, or the computer cannot open them: they are not lost, and not there.
#[test]
fn skills_the_computer_cannot_read_are_not_called_none() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(crew::about_skills_unreadable_scene, size);
        assert!(tells(&rt, "Bima has skills, but your computer can't read them."));
        assert!(!tells(&rt, "No skills yet"));
        for key in ["crew-skill-teach", "crew-skill-learns", "crew-about-skills-retry"] {
            assert!(!present(&rt, key), "{key}: nothing here can be pressed");
        }
        update(&mut rt, |s| s.teach_skill("bima"));
        assert!(rt.state.crew_ui.skill_work.sheets.is_empty());
    }
}

/// A sheet that is open when that happens is not called deleted.
#[test]
fn an_open_skill_is_not_called_deleted_when_the_list_cannot_be_read() {
    let mut rt = drawn(crew::skill_sheet_scene, DESKTOP);
    let mut list = frame(&[], &[]);
    list["members"][0]["readOnly"] = json!(true);
    update(&mut rt, |s| {
        s.crew_skills_watched(&list);
        s.skill_sheets_tick();
    });
    assert_eq!(rt.state.crew_ui.skill_work.sheets.len(), 1);
    assert!(!tells(&rt, "is deleted"));
}

#[test]
fn the_line_about_an_older_troupe_is_whole_on_a_phone() {
    let rt = drawn(crew::about_skills_older_scene, (320.0, 844.0));
    let title = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Your computer has an older Troupe")).expect("the line");
    let button = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("crew-about-skills-retry")).expect("the button");
    assert!(title.rect[0] + title.rect[2] <= 304.0 && title.rect[1] + title.rect[3] <= button.rect[1], "over the buttons: {title:?}");
}

/// The picture of the whole tab has skills in it too, and not a page that still loads.
#[test]
fn the_tab_of_abilities_shows_the_skills_between_apps_and_teammates() {
    for size in [DESKTOP, PHONE] {
        let rt = drawn(crew::about_abilities_scene, size);
        assert!(says(&rt, "Answer a complaint") && tells(&rt, "From Bima") && !tells(&rt, "Loading the skills"));
    }
    let rt = drawn(crew::about_abilities_empty_scene, DESKTOP);
    assert!(says(&rt, "No skills yet. Correct Mia in a chat, or teach a skill here."));
}

#[test]
fn a_long_name_takes_two_lines_on_a_phone() {
    for width in [320.0, 390.0] {
        let rt = drawn(crew::about_skills_long_scene, (width, 1900.0));
        let names: Vec<[f32; 4]> = rt.elements().into_iter().filter(|e| e.text.as_deref().is_some_and(|text| text.starts_with("Monthly invoices for"))).map(|e| e.rect).collect();
        assert_eq!(names.len(), 3, "two skills, and one that is suggested");
        assert!(names.iter().all(|[x, _, w, h]| *h > 30.0 && x + w <= width), "{names:?} at {width}");
    }
}
