//! What the sheet of a skill says of its state: switched off, a request that got lost, a suggestion that
//! closed while its words were being changed, and what a device that may only look sees of all that.

use serde_json::json;

use crate::crew::{skill_frame as frame, skill_invoices as invoices, skill_late as late, skill_offer as offer};
use crate::crew_groups_tests::{live, says, tells};
use crate::crew_routines_tests::calls;
use crate::crew_skill_sheet_tests::{drawn, rect, refuse, reply, sheet_open, update};
use crate::sync::CLOSED;
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 1400.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const SET: &str = "crew_skill_set";
const OFF: &str = "Switched off, so Bima doesn't use it.";

#[test]
fn a_skill_that_is_off_says_so_before_anything_else() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(crew::skill_sheet_off_scene, size);
        assert!(says(&rt, OFF));
        assert!(rect(&rt, "crew-skill-off")[1] < rect(&rt, "crew-skill-name")[1]);
        update(&mut rt, |s| s.crew_skills_watched(&frame(&[late(&json!({"on": true}))["skill"].clone()], &[])));
        assert!(!says(&rt, OFF), "it goes when the switch moves");
    }
    assert!(!present(&drawn(crew::skill_sheet_scene, DESKTOP), "crew-skill-off"));
}

/// After the computer lost its record it made the skills anew from their files, every one of them off.
#[test]
fn nobody_is_said_to_follow_a_skill_that_is_off() {
    let mut rt = drawn(crew::skill_sheet_file_scene, DESKTOP);
    assert!(says(&rt, "Bima still follows the words below. The file says this now:"));
    let off = invoices(&json!({"fileChanged": true, "on": false}));
    update(&mut rt, |s| s.crew_skills_watched(&frame(&[off], &[])));
    assert!(says(&rt, "The skill still has the words below. The file says this now:") && says(&rt, OFF));
    assert!(!tells(&rt, "still follows"));
}

/// The computer switched it off when its group was deleted, and "Use everywhere" alone leaves it so.
#[test]
fn use_everywhere_switches_a_skill_on_that_went_off_with_its_group() {
    let pressed = || {
        let mut s = live(crew::about_skills_scene);
        s.crew_skills_watched(&frame(&[invoices(&json!({"on": false, "onlyIn": "old-team"}))], &[]));
        s.open_skill("bima", "invoices");
        crew::skill_heard(&mut s);
        let mut rt = runtime_with(s, DESKTOP);
        assert!(says(&rt, "Learned in a group that is gone, so Bima uses it nowhere.") && !says(&rt, OFF), "once is enough");
        tap(&mut rt, "crew-skill-everywhere");
        reply(&mut rt, SET, Ok(frame(&[invoices(&json!({"on": false}))], &[])["members"][0].clone()));
        assert_eq!(calls(&rt.state, SET)[1].1, json!({"memberId": "bima", "skillId": "invoices", "on": true}));
        assert!(says(&rt, "Switching it on…") && !says(&rt, OFF));
        rt
    };
    let mut rt = pressed();
    reply(&mut rt, SET, Ok(frame(&[invoices(&json!({}))], &[])["members"][0].clone()));
    assert!(sheet_open(&rt) && !present(&rt, "crew-skill-off"));

    let mut rt = pressed();
    refuse(&mut rt, SET, "VALIDATION_ERROR", json!({"reason": "tooManyOn"}));
    assert!(says(&rt, OFF) && present(&rt, "crew-skill-off-fault"));
    assert!(tells(&rt, "Bima can follow 20 skills at a time. Switch one off first."));
}

/// The computer did it, and the link broke before it could say so.
#[test]
fn an_answer_that_did_land_closes_its_sheet_once_the_list_says_so() {
    for (press, state) in [("crew-skill-keep", "kept"), ("crew-skill-refuse", "refused")] {
        let after = |state: &str| {
            let mut rt = drawn(crew::skill_sheet_offer_scene, DESKTOP);
            tap(&mut rt, press);
            reply(&mut rt, "crew_skill_answer", Err((CLOSED, "")));
            assert!(present(&rt, "crew-skill-fault") && present(&rt, press), "it can be pressed again");
            let answered = offer("offer-2", &json!({"skillId": null, "state": state, "added": []}));
            update(&mut rt, |s| {
                s.crew_skills_watched(&frame(&[], &[answered]));
                s.skill_sheets_tick();
            });
            rt
        };
        assert!(!sheet_open(&after(state)), "{press}");
        let rt = after("gone");
        assert!(says(&rt, "This suggestion isn't open any more.") && !present(&rt, "crew-skill-fault"), "nothing is saved, and nothing failed");
    }
}

#[test]
fn the_other_skill_of_that_name_opens_wherever_the_suggestion_was_opened() {
    for (scene, check) in [
        (crew::chat_skill_offer_scene as fn(&mut State), "crew-talk-skill-check-offer-2"),
        (crew::today_skill_offer_scene, "crew-talk-skill-check-offer-2"),
        (crew::about_skills_scene, "crew-skill-offer-check-offer-2"),
    ] {
        let mut rt = drawn(scene, DESKTOP);
        tap_settled(&mut rt, check);
        tap(&mut rt, "crew-skill-keep");
        refuse(&mut rt, "crew_skill_answer", "VALIDATION_ERROR", json!({"reason": "nameTaken", "field": "name", "skillId": "invoices"}));
        tap(&mut rt, "crew-skill-open-other");
        assert!(says(&rt, "Bima's skill"), "{check}");
        assert_eq!(calls(&rt.state, "crew_skill_get")[0].1, json!({"memberId": "bima", "skillId": "invoices"}));
    }
}
