//! What the sheet of a skill says of its state: switched off, a request that got lost, a suggestion that
//! closed while its words were being changed, and what a device that may only look sees of all that.

use rune::{Key, KeyEvent, Mods};
use serde_json::{Value, json};
use troupe_protocol::ws::DeviceAccess;

use crate::crew::{new_skill_offer as new_offer, skill_detail as detail, skill_frame as frame, skill_invoices as invoices, skill_late as late, skill_offer as offer, skill_row, skill_words as words};
use crate::crew_groups_tests::{disabled, live, says, tells};
use crate::crew_routines_tests::calls;
use crate::crew_skill_sheet_tests::{drawn, rect, refuse, reply, sheet_open, update, write};
use crate::sync::CLOSED;
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 1400.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const SET: &str = "crew_skill_set";
const QUESTION: &str = "crew-skill-throw-away-dialog";
const FULL: &str = "Bima can follow 20 skills at a time. Switch one off first.";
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

/// Nobody uses it now, so the line about the group does not say that somebody does.
#[test]
fn a_skill_of_one_group_that_is_off_is_not_said_to_be_used_there() {
    let rt = |on: bool| {
        let mut rt = drawn(crew::skill_sheet_file_scene, DESKTOP);
        let skill = invoices(&json!({"on": on, "onlyIn": "board-team"}));
        update(&mut rt, |s| s.crew_skills_watched(&frame(&[skill], &[])));
        rt
    };
    assert!(says(&rt(true), "Bima uses this only for Board team.") && !says(&rt(true), OFF));
    assert!(says(&rt(false), "Only for Board team.") && says(&rt(false), OFF) && !tells(&rt(false), "uses this only"));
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

/// The person switched it off, or it has to be looked at first.
#[test]
fn use_everywhere_leaves_a_skill_off_that_did_not_go_off_with_its_group() {
    for (group, file_changed) in [("board-team", false), ("board-team", true), ("old-team", true)] {
        let mut s = live(crew::about_skills_scene);
        s.crew_skills_watched(&frame(&[invoices(&json!({"on": false, "onlyIn": group, "fileChanged": file_changed}))], &[]));
        s.open_skill("bima", "invoices");
        crew::skill_heard(&mut s);
        let mut rt = runtime_with(s, DESKTOP);
        tap(&mut rt, "crew-skill-everywhere");
        reply(&mut rt, SET, Ok(frame(&[invoices(&json!({"on": false, "fileChanged": file_changed}))], &[])["members"][0].clone()));
        assert_eq!(calls(&rt.state, SET).len(), 1, "{group}, file changed: {file_changed}");
        assert!(says(&rt, OFF) && !present(&rt, "crew-skill-only-in"));
    }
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

/// "Keep it" got lost on its way, and another device kept the suggestion as it was.
#[test]
fn changed_words_stay_when_somebody_else_kept_the_suggestion() {
    let kept = |name: &str| {
        let mut rt = drawn(crew::skill_sheet_offer_scene, DESKTOP);
        write(&mut rt, "crew-skill-name", "s");
        tap(&mut rt, "crew-skill-keep");
        reply(&mut rt, "crew_skill_answer", Err((CLOSED, "")));
        let fields = rt.state.crew_ui.skill_work.sheets[0].fields();
        let new = skill_row("cafes", name, &fields.when, &json!({}));
        let line = |text: &String| json!({"text": text, "by": "member"});
        let text = json!({"name": name, "when": fields.when, "steps": fields.steps.iter().map(line).collect::<Vec<_>>(), "lookOut": []});
        let answered = offer("offer-2", &json!({"skillId": "cafes", "state": "kept", "added": []}));
        update(&mut rt, |s| {
            s.crew_skills_watched(&frame(std::slice::from_ref(&new), &[answered]));
            s.skill_sheets_tick();
        });
        reply(&mut rt, "crew_skill_get", Ok(detail(&new, &text)));
        assert!(sheet_open(&rt) && says(&rt, "Bima's skill"));
        (rt, fields.name)
    };
    let (rt, typed) = kept("Thank a new cafe");
    assert_eq!(rt.state.crew_ui.skill_work.sheets[0].fields().name, typed);
    assert!(rt.state.crew_ui.skill_work.unsaved() && says(&rt, "This suggestion isn't open any more. Save changes the skill to these words."));
    let (rt, _) = kept(&typed);
    assert!(!rt.state.crew_ui.skill_work.unsaved() && !tells(&rt, "isn't open any more"), "it has them already");
}

/// These two leave the number of the skill as it is, so only the list tells that they happened.
#[test]
fn an_answer_that_got_lost_is_no_fault_any_more_once_the_list_has_it() {
    let file = |only_in: Value, changed: bool, on: bool| invoices(&json!({"onlyIn": only_in, "fileChanged": changed, "on": on}));
    let lost = |scene_group: &str, press: &str, kind: &str, on: bool, changed: bool, now: Value| {
        let mut s = live(crew::about_skills_scene);
        let old = file(json!(scene_group), changed, on);
        s.crew_skills_watched(&frame(std::slice::from_ref(&old), &[]));
        s.open_skill("bima", "invoices");
        let mut all = detail(&old, &words("Put the total on top."));
        all["fileText"] = json!("Something else");
        s.crew_ui.skill_work.sheets[0].heard(serde_json::from_value(all).expect("a skill"));
        let mut rt = runtime_with(s, DESKTOP);
        tap(&mut rt, press);
        reply(&mut rt, kind, Err((CLOSED, "")));
        update(&mut rt, |s| {
            s.crew_skills_watched(&frame(&[old], &[]));
            s.skill_sheets_tick();
        });
        assert!(present(&rt, "crew-skill-fault"), "{press}: it did not happen so far");
        update(&mut rt, |s| {
            s.crew_skills_watched(&frame(&[now], &[]));
            s.skill_sheets_tick();
        });
        assert!(!present(&rt, "crew-skill-fault"), "{press}");
        rt
    };
    lost("board-team", "crew-skill-file-keep", "crew_skill_file", true, true, file(json!("board-team"), false, true));
    let rt = lost("board-team", "crew-skill-everywhere", SET, false, false, file(Value::Null, false, false));
    assert_eq!(calls(&rt.state, SET).len(), 1, "the person switched it off");
    let rt = lost("old-team", "crew-skill-everywhere", SET, false, false, file(Value::Null, false, false));
    assert_eq!(calls(&rt.state, SET)[1].1, json!({"memberId": "bima", "skillId": "invoices", "on": true}));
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

fn shelves(count: usize) -> Vec<Value> {
    (0..count).map(|n| skill_row(&format!("s{n}"), &format!("Count shelf {n}"), "It is Friday", &json!({}))).collect()
}

/// It was said by the computer, after everything was written.
#[test]
fn with_20_on_a_new_skill_is_refused_before_it_is_written() {
    let mut s = live(crew::about_skills_empty_scene);
    s.crew_skills_watched(&frame(&shelves(20), &[]));
    let mut rt = runtime_with(s, (1440.0, 2600.0));
    assert!(disabled(&rt, "crew-skill-teach") && says(&rt, FULL));
    tap(&mut rt, "crew-skill-teach");
    assert!(!sheet_open(&rt));
    update(&mut rt, |s| s.crew_skills_watched(&frame(&shelves(19), &[])));
    assert!(!disabled(&rt, "crew-skill-teach") && !says(&rt, FULL));
    tap(&mut rt, "crew-skill-teach");
    assert!(sheet_open(&rt));

    let off: Vec<Value> = shelves(60).into_iter().map(|mut skill| { skill["on"] = json!(false); skill }).collect();
    let mut s = live(crew::about_skills_empty_scene);
    s.crew_skills_watched(&frame(&off, &[]));
    assert!(says(&runtime_with(s, (1440.0, 6000.0)), "Bima has no room for another skill. Delete one first."));
}

/// The sheet says "Switch one off before you keep it.", and its button does not say otherwise.
#[test]
fn a_new_skill_cannot_be_kept_while_20_are_on() {
    const FIRST: &str = "Bima follows 20 skills already. Switch one off before you keep it.";
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(crew::skill_sheet_offer_full_scene, size);
        assert!(says(&rt, FIRST) && disabled(&rt, "crew-skill-keep") && !disabled(&rt, "crew-skill-refuse"));
        tap(&mut rt, "crew-skill-keep");
        write(&mut rt, "crew-skill-name", "s");
        rt.key(KeyEvent { key: Key::Enter, mods: Mods { ctrl: true, ..Mods::default() } });
        rt.frame(0.2);
        assert!(calls(&rt.state, "crew_skill_answer").is_empty());

        let new = new_offer("offer-3", "u1", &json!({"why": "tooManyOn"}));
        update(&mut rt, |s| s.crew_skills_watched(&frame(&shelves(19), &[new])));
        assert!(!says(&rt, FIRST) && !disabled(&rt, "crew-skill-keep"));
        tap(&mut rt, "crew-skill-keep");
        assert_eq!(calls(&rt.state, "crew_skill_answer").len(), 1);
    }
}

/// The switches are under the sheet, so it has to be closed before one can be moved.
#[test]
fn words_that_found_no_room_wait_until_there_is_some() {
    let mut rt = drawn(crew::skill_sheet_new_scene, (1440.0, 2600.0));
    for (field, words) in [("crew-skill-name", "Monthly invoices"), ("crew-skill-when", "The month ends"), ("crew-skill-step-0", "Take the list")] {
        write(&mut rt, field, words);
    }
    update(&mut rt, |s| s.crew_skills_watched(&frame(&shelves(20), &[])));
    tap(&mut rt, "crew-skill-save");
    refuse(&mut rt, "crew_skill_write", "VALIDATION_ERROR", json!({"reason": "tooManyOn"}));
    assert!(tells(&rt, FULL));
    update(&mut rt, |s| assert!(s.close_crew_sheet()));
    assert!(!sheet_open(&rt) && !present(&rt, QUESTION), "nothing is thrown away, so nothing is asked");
    update(&mut rt, State::skill_sheets_tick);
    assert!(says(&rt, &format!("{FULL} What you wrote is still here.")));

    // They can be read meanwhile, and wait again.
    tap_settled(&mut rt, "crew-skill-teach");
    assert_eq!(rt.state.crew_ui.skill_work.sheets.last().map(|sheet| sheet.fields().name).as_deref(), Some("Monthly invoices"));
    assert!(sheet_open(&rt) && present(&rt, "crew-skill-fault"), "why it cannot be saved now is said at once");
    update(&mut rt, |s| assert!(s.close_crew_sheet()));
    assert!(!sheet_open(&rt) && !present(&rt, QUESTION) && !disabled(&rt, "crew-skill-teach"));

    update(&mut rt, |s| s.crew_skills_watched(&frame(&shelves(19), &[])));
    assert!(says(&rt, "What you wrote is still here."));
    tap(&mut rt, "crew-skill-teach");
    let sheet = rt.state.crew_ui.skill_work.sheets.last().expect("the sheet");
    assert_eq!((sheet.fields().name.as_str(), sheet.fault.is_none()), ("Monthly invoices", true));
    update(&mut rt, |s| assert!(s.close_crew_sheet()));
    assert!(present(&rt, QUESTION), "with room for it, it can be thrown away");
}

/// Nobody has to keep words that will never find room.
#[test]
fn words_that_wait_for_room_are_gone_once_somebody_emptied_them() {
    let mut rt = drawn(crew::about_skills_full_scene, (1440.0, 2600.0));
    assert!(says(&rt, &format!("{FULL} What you wrote is still here.")));
    tap_settled(&mut rt, "crew-skill-teach");
    assert!(sheet_open(&rt));
    update(&mut rt, |s| {
        let sheet = s.crew_ui.skill_work.sheets.last_mut().expect("the sheet");
        for field in [&mut sheet.name, &mut sheet.when].into_iter().chain(&mut sheet.steps).chain(&mut sheet.look_out) {
            field.replace_text("");
        }
        assert!(s.close_crew_sheet());
    });
    assert!(!sheet_open(&rt) && !present(&rt, QUESTION) && rt.state.crew_ui.skill_work.sheets.is_empty());
    assert!(disabled(&rt, "crew-skill-teach") && says(&rt, FULL));
}

#[test]
fn a_device_that_may_only_look_sees_which_address_is_not_the_persons() {
    let mut s = live(crew::skill_sheet_offer_scene);
    s.device_trust.list.current_device_access = Some(DeviceAccess::ViewOnly);
    let rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "This address or number is not from you.") && present(&rt, "crew-skill-step-1-stranger"));
    assert!(!present(&rt, "crew-skill-step-0-stranger") && !present(&rt, "crew-skill-keep"));
}

/// Bima suggested something newer, or the skill was changed on another device.
#[test]
fn words_typed_in_a_change_that_closed_can_be_saved_over_the_skill() {
    let mut rt = drawn(crew::skill_sheet_offer_closed_scene, DESKTOP);
    assert!(says(&rt, "Bima's skill"));
    assert!(says(&rt, "This suggestion isn't open any more. Save changes the skill to these words."));
    tap(&mut rt, "crew-skill-save");
    let sent = calls(&rt.state, "crew_skill_write")[0].1.clone();
    assert_eq!((&sent["skillId"], &sent["base"]), (&json!("invoices"), &json!(3)));
    assert_eq!(sent["fields"]["steps"][1], "Put the total on page 2, in bold.");
}

/// The keyboard would go with the fields, and on a phone the sheet would change its height.
#[test]
fn the_fields_stay_while_the_skill_under_a_closed_change_is_read() {
    for size in [DESKTOP, PHONE] {
        let mut s = live(crew::skill_sheet_change_scene);
        s.crew_skills_watched(&frame(&[invoices(&json!({}))], &[offer("offer-1", &json!({}))]));
        let mut rt = runtime_with(s, size);
        rt.settle_all();
        rt.frame(0.048);
        write(&mut rt, "crew-skill-name", "s");
        update(&mut rt, |s| {
            s.crew_skills_watched(&frame(&[invoices(&json!({}))], &[offer("offer-1", &json!({"state": "gone", "added": [], "removed": []}))]));
            s.skill_sheets_tick();
        });
        assert!(present(&rt, "crew-skill-name") && !tells(&rt, "Loading the skill"));
        assert!(disabled(&rt, "crew-skill-save"), "nobody knows yet what it would go over");
        rt.key(KeyEvent { key: Key::Enter, mods: Mods { ctrl: true, ..Mods::default() } });
        rt.frame(0.2);
        assert!(calls(&rt.state, "crew_skill_write").is_empty(), "Ctrl and Enter do not either");

        reply(&mut rt, "crew_skill_get", Err(("internal", "")));
        assert!(present(&rt, "crew-skill-name") && says(&rt, "Could not load the skill. Your computer did not answer."));
        tap(&mut rt, "crew-skill-retry");
        update(&mut rt, crew::skill_heard);
        assert!(!disabled(&rt, "crew-skill-save") && !present(&rt, "crew-skill-retry"));
    }
}

#[test]
fn words_typed_in_a_new_skill_that_closed_can_be_saved_as_one() {
    let closed = |typed: bool| {
        let mut rt = drawn(crew::skill_sheet_offer_scene, DESKTOP);
        if typed {
            write(&mut rt, "crew-skill-name", "s");
        }
        let gone = offer("offer-2", &json!({"skillId": null, "state": "gone", "added": [], "strange": []}));
        update(&mut rt, |s| {
            s.crew_skills_watched(&frame(&[], &[gone]));
            s.skill_sheets_tick();
        });
        rt
    };
    let mut rt = closed(true);
    assert!(says(&rt, "This suggestion isn't open any more. Save adds a skill with these words."));
    assert!(present(&rt, "crew-skill-step-1-stranger"), "the address is still not the person's");
    update(&mut rt, |s| assert!(s.close_crew_sheet()));
    assert!(says(&rt, "The skill isn't saved yet, and what you wrote is lost."));
    update(&mut rt, |s| assert!(s.close_crew_sheet()));
    tap(&mut rt, "crew-skill-save");
    let sent = calls(&rt.state, "crew_skill_write")[0].1.clone();
    assert!(sent["skillId"].is_null() && sent["fields"]["steps"].as_array().is_some_and(|steps| steps.len() == 2));

    let rt = closed(false);
    assert!(says(&rt, "This suggestion isn't open any more.") && !present(&rt, "crew-skill-save"));
}

/// The sheet had just said that they are only for that group, and what is saved here is for every chat.
#[test]
fn words_of_a_private_group_do_not_leave_it_without_a_word() {
    let board = "The words come from Board team, which keeps to itself.";
    let rt = drawn(crew::skill_sheet_offer_closed_private_scene, DESKTOP);
    assert!(says(&rt, &format!("This suggestion isn't open any more. {board} Save adds a skill with these words, for every chat.")));

    // A change that was suggested there, over a skill for every chat, over one that stays there, and
    // over none.
    let change = |only_in: Value| {
        let mut rt = drawn(crew::skill_sheet_change_private_scene, DESKTOP);
        write(&mut rt, "crew-skill-name", "s");
        let from = json!({"by": "member", "at": 1, "chatId": "board-bima", "turnId": "crew-t2", "place": {"kind": "group", "id": "board-team"}});
        let gone = offer("offer-1", &json!({"from": from, "state": "gone", "added": [], "removed": []}));
        update(&mut rt, |s| {
            s.crew_skills_watched(&frame(&[invoices(&json!({"onlyIn": only_in}))], &[gone]));
            s.skill_sheets_tick();
            let now = detail(&invoices(&json!({"onlyIn": only_in})), &words("Put the total on top."));
            s.crew_ui.skill_work.sheets[0].heard(serde_json::from_value(now).expect("a skill"));
        });
        rt
    };
    let mut rt = change(Value::Null);
    assert!(says(&rt, &format!("This suggestion isn't open any more. {board} Save changes the skill to these words, for every chat.")));
    update(&mut rt, |s| {
        s.crew_skills_watched(&frame(&[], &[]));
        s.skill_sheets_tick();
    });
    assert!(says(&rt, &format!("This skill was deleted meanwhile. {board} Save adds it again, for every chat.")));
    let rt = change(json!("board-team"));
    assert!(says(&rt, "This suggestion isn't open any more. Save changes the skill to these words."));
}

/// It was only for Board team, and one that is added again is not.
#[test]
fn a_private_skill_that_was_deleted_says_so_before_it_is_added_for_every_chat() {
    let mut rt = drawn(crew::skill_sheet_file_scene, DESKTOP);
    write(&mut rt, "crew-skill-name", "s");
    update(&mut rt, |s| {
        s.crew_skills_watched(&frame(&[], &[]));
        s.skill_sheets_tick();
    });
    assert!(says(&rt, "This skill was deleted meanwhile. The words come from Board team, which keeps to itself. Save adds it again, for every chat."));
}

#[test]
fn a_skill_with_words_that_are_not_saved_is_not_deleted_with_one_press() {
    let off = |typed: bool| {
        let mut rt = drawn(crew::skill_sheet_scene, DESKTOP);
        if typed {
            write(&mut rt, "crew-skill-name", " 2027");
        }
        tap_settled(&mut rt, "crew-skill-more");
        let delete = rt.elements().into_iter().find(|e| e.label.as_deref() == Some("Delete") && !e.exiting);
        delete.expect("the row of the menu").disabled
    };
    assert!(off(true) && !off(false));
}

#[test]
fn from_your_chat_leads_out_of_a_sheet_that_stands_over_that_chat() {
    let pressed = |typed: bool| {
        let from = json!({"by": "member", "at": 1, "chatId": "crew-bima", "turnId": "u1", "place": {"kind": "personal"}});
        let mut s = live(crew::chat_skill_offer_scene);
        s.crew_skills_watched(&frame(&[], &[new_offer("offer-2", "u1", &json!({"from": from}))]));
        let mut rt = runtime_with(s, DESKTOP);
        tap_settled(&mut rt, "crew-talk-skill-check-offer-2");
        if typed {
            write(&mut rt, "crew-skill-name", "s");
        }
        tap_settled(&mut rt, "crew-memory-from-skill-offer-2");
        sheet_open(&rt)
    };
    assert!(!pressed(false) && pressed(true), "what is typed stays in sight");
}

#[test]
fn use_this_one_takes_the_version_that_was_read() {
    let mut rt = drawn(crew::skill_sheet_versions_scene, DESKTOP);
    let until = rt.state.crew_ui.skill_work.sheets[0].detail.as_ref().expect("the skill").earlier[0].until;
    update(&mut rt, |s| {
        let mut now = detail(&invoices(&json!({"rev": 4})), &words("Put the total on page 2."));
        now["earlier"] = json!([{"until": until + 5, "text": words("Put the total on top.")}, {"until": until, "text": words("Put the total at the end.")}]);
        s.crew_ui.skill_work.sheets[0].heard(serde_json::from_value(now).expect("a skill"));
        s.use_skill_version(until);
    });
    let sent = calls(&rt.state, "crew_skill_write")[0].1.clone();
    assert_eq!((&sent["base"], &sent["fields"]["steps"][1]), (&json!(4), &json!("Put the total at the end.")));
}

#[test]
fn keep_mine_saves_only_what_was_to_be_saved() {
    let mut rt = drawn(crew::skill_sheet_file_scene, DESKTOP);
    tap(&mut rt, "crew-skill-everywhere");
    reply(&mut rt, SET, Err((CLOSED, "")));
    write(&mut rt, "crew-skill-name", " 2027");
    let now = detail(&invoices(&json!({"rev": 4, "onlyIn": "board-team"})), &words("Put the total on page 2."));
    update(&mut rt, |s| s.crew_ui.skill_work.sheets[0].heard(serde_json::from_value(now).expect("a skill")));
    tap(&mut rt, "crew-skill-mine-stays");
    assert!(calls(&rt.state, "crew_skill_write").is_empty(), "nobody pressed Save");
    tap(&mut rt, "crew-skill-save");
    assert_eq!(calls(&rt.state, "crew_skill_write")[0].1["base"], json!(4));
}

/// The list can be a moment behind. The computer did answer, and there is nothing to try again.
#[test]
fn a_skill_that_was_just_deleted_does_not_open_as_one_that_could_not_be_loaded() {
    let mut rt = drawn(crew::about_skills_scene, DESKTOP);
    tap_settled(&mut rt, "crew-skill-late");
    reply(&mut rt, "crew_skill_get", Err(("not_found", "")));
    rt.settle_all();
    rt.frame(0.048);
    assert!(!says(&rt, "Could not load the skill") && !sheet_open(&rt) && !present(&rt, "crew-skill-late"));
    assert!(rt.state.toasts.visible().iter().any(|toast| toast.title == "“Late payers” is deleted"));
}

#[test]
fn what_was_being_written_stays_in_sight_when_the_device_may_only_look() {
    let locked = |scene: fn(&mut State)| {
        let mut rt = drawn(scene, DESKTOP);
        write(&mut rt, "crew-skill-name", "Invoices for cafes");
        write(&mut rt, "crew-skill-step-0", "Take the list from the sheet Orders");
        update(&mut rt, |s| s.device_trust.list.current_device_access = Some(DeviceAccess::ViewOnly));
        rt
    };
    let rt = locked(crew::skill_sheet_new_scene);
    assert!(says(&rt, "Invoices for cafes") && says(&rt, "Take the list from the sheet Orders"));
    assert!(says(&rt, "This device can only look, so what you wrote can't be saved here."));
    assert!(!present(&rt, "crew-skill-save") && !present(&rt, "crew-skill-name"));
    assert!(tells(&locked(crew::skill_sheet_scene), "Invoices for cafes"), "over a skill too");
}

#[test]
fn a_skill_with_every_line_it_can_have_fits_a_narrow_phone() {
    let rt = drawn(crew::skill_sheet_long_scene, (320.0, 640.0));
    for key in ["crew-skill-step-0", "crew-skill-step-11", "crew-skill-look-5"] {
        let [x, _, w, _] = rect(&rt, key);
        assert!(x >= 0.0 && x + w <= 320.0, "{key}");
    }
    let [_, y, _, h] = rect(&rt, "crew-skill-save");
    assert!(y + h <= 640.0, "the button stays in sight under a long form");
    assert!(!present(&rt, "crew-skill-step-12") && !present(&rt, "crew-skill-look-6"), "there is room for no other line");
}
