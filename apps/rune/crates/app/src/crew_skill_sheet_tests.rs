//! The sheet of one skill: teach, change, keep a suggestion, take a file or an earlier version, and
//! delete with its Undo. What was typed outlives an error, a lost link and another page.

use client::ws::Output;
use model::crew::CrewPage;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::WsError;

use crate::crew::about_state::AboutTab;
use crate::crew::{skill_detail as detail, skill_frame as frame, skill_invoices as invoices, skill_offer as offer, skill_words as words};
use crate::crew_groups_tests::{live, says, tells};
use crate::crew_routines_tests::{answer, calls};
use crate::sync::CLOSED;
use crate::tests::{present, runtime_with, tap};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 1400.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const QUESTION: &str = "crew-skill-throw-away-dialog";
const WRITE: &str = "crew_skill_write";
const TOTAL: &str = "Put the total on top.";
const STRANGER: &str = "This address or number is not from you. Check it before you keep it.";

pub(crate) fn drawn(scene: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    let mut rt = runtime_with(live(scene), size);
    // On a phone it slides up first.
    rt.settle_all();
    rt.frame(0.048);
    rt
}

/// The sheet of a skill is on screen, at the side or at the bottom of a phone.
pub(crate) fn sheet_open(rt: &Runtime<State>) -> bool {
    present(rt, "crew-skill-sheet-dialog") || present(rt, "crew-skill-sheet-sheet")
}

pub(crate) fn update(rt: &mut Runtime<State>, change: impl FnOnce(&mut State)) {
    rt.update_if(|s, _| {
        change(s);
        true
    });
    rt.frame(1.0);
    rt.frame(1.016);
}

pub(crate) fn reply(rt: &mut Runtime<State>, kind: &str, result: Result<Value, (&str, &str)>) {
    update(rt, |s| answer(s, kind, result));
}

pub(crate) fn refuse(rt: &mut Runtime<State>, kind: &str, code: &str, details: Value) {
    let call = calls(&rt.state, kind).last().expect("a request on the wire").0;
    let error = WsError { code: code.into(), message: String::new(), details: Some(details) };
    update(rt, |s| s.apply(Output::Reply { call, result: Err(error) }));
}

pub(crate) fn write(rt: &mut Runtime<State>, field: &str, words: &str) {
    tap(rt, field);
    rt.key(KeyEvent { key: Key::Text(words.into()), mods: Mods::default() });
    rt.frame(0.1);
    rt.frame(0.116);
}

fn teach(rt: &mut Runtime<State>) {
    write(rt, "crew-skill-name", "Monthly invoices");
    write(rt, "crew-skill-when", "The month ends");
    write(rt, "crew-skill-step-0", "Take the list from the sheet Orders");
}

fn notices(rt: &Runtime<State>) -> Vec<String> {
    rt.state.toasts.visible().iter().map(|toast| toast.title.clone()).collect()
}

pub(crate) fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    let found = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting);
    found.unwrap_or_else(|| panic!("no element keyed {key}")).rect
}

fn typed(rt: &Runtime<State>) -> Option<String> {
    rt.state.crew_ui.skill_work.sheets.last().map(|sheet| sheet.name.text.clone())
}

#[test]
fn a_skill_that_is_taught_stands_in_the_list() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(crew::skill_sheet_new_scene, size);
        assert!(says(&rt, "Teach Bima a skill"));
        tap(&mut rt, "crew-skill-save");
        assert!(says(&rt, "Give the skill a name.") && calls(&rt.state, WRITE).is_empty());
        teach(&mut rt);
        assert!(!says(&rt, "Give the skill a name."));
        assert!(present(&rt, "crew-skill-step-1"), "a row for the next step is there");
        tap(&mut rt, "crew-skill-save");
        let fields = json!({"name": "Monthly invoices", "when": "The month ends", "steps": ["Take the list from the sheet Orders"], "lookOut": []});
        assert_eq!(calls(&rt.state, WRITE)[0].1, json!({"memberId": "bima", "fields": fields}));
        assert!(says(&rt, "Saving…"));
        let mut taught = invoices(&json!({"uses": 0}));
        taught["id"] = json!("taught");
        reply(&mut rt, WRITE, Ok(detail(&taught, &words(TOTAL))));
        assert!(!sheet_open(&rt) && present(&rt, "crew-skill-taught"));
    }
}

#[test]
fn words_that_did_not_get_there_stay_and_go_again_as_the_same_request() {
    let mut rt = drawn(crew::skill_sheet_new_scene, DESKTOP);
    teach(&mut rt);
    tap(&mut rt, "crew-skill-save");
    reply(&mut rt, WRITE, Err((CLOSED, "")));
    assert!(says(&rt, "Could not save it. Your computer did not answer."));
    assert_eq!(typed(&rt).as_deref(), Some("Monthly invoices"));
    tap(&mut rt, "crew-skill-save");
    let sent = calls(&rt.state, WRITE);
    assert_eq!((sent.len(), &sent[0].2), (2, &sent[1].2), "the host does it once");
}

#[test]
fn what_the_host_does_not_take_is_said_and_can_be_mended() {
    let mut rt = drawn(crew::skill_sheet_new_scene, DESKTOP);
    teach(&mut rt);
    tap(&mut rt, "crew-skill-save");
    refuse(&mut rt, WRITE, "VALIDATION_ERROR", json!({"reason": "mayHoldSecret", "field": "steps"}));
    assert!(says(&rt, "This looks like a password. Skills are plain files, so leave it out."));
    tap(&mut rt, "crew-skill-save");
    refuse(&mut rt, WRITE, "VALIDATION_ERROR", json!({"reason": "nameTaken", "field": "name", "skillId": "invoices"}));
    assert!(says(&rt, "Bima already has a skill with this name."));

    tap(&mut rt, "crew-skill-open-other");
    assert!(says(&rt, "Bima's skill"));
    reply(&mut rt, "crew_skill_get", Ok(detail(&invoices(&json!({})), &words(TOTAL))));
    update(&mut rt, |s| assert!(s.close_crew_sheet()));
    assert!(says(&rt, "Teach Bima a skill"), "the one that was being written is under it");
    assert_eq!(typed(&rt).as_deref(), Some("Monthly invoices"));
}

#[test]
fn a_form_with_something_in_it_asks_before_it_goes() {
    let mut rt = drawn(crew::skill_sheet_new_scene, PHONE);
    write(&mut rt, "crew-skill-name", "Monthly");
    update(&mut rt, |s| assert!(s.close_crew_sheet()));
    assert!(present(&rt, QUESTION) && says(&rt, "Throw this away?"));
    update(&mut rt, |s| assert!(s.close_crew_sheet()));
    assert!(!present(&rt, QUESTION) && sheet_open(&rt));

    // Another page, and back.
    update(&mut rt, |s| {
        s.open_crew_page(CrewPage::Today);
        s.skill_sheets_tick();
    });
    assert!(!sheet_open(&rt));
    update(&mut rt, |s| {
        s.open_crew_page(CrewPage::Member { id: "bima".into() });
        s.open_crew_about("bima");
        s.select_about_tab(AboutTab::Abilities);
    });
    assert!(sheet_open(&rt));
    assert_eq!(typed(&rt).as_deref(), Some("Monthly"));
}

#[test]
fn a_skill_nobody_changed_closes_at_once_and_does_not_wait_on_another_page() {
    let mut rt = drawn(crew::skill_sheet_scene, DESKTOP);
    tap(&mut rt, "crew-skill-save");
    assert!(!sheet_open(&rt) && calls(&rt.state, WRITE).is_empty());

    let mut rt = drawn(crew::skill_sheet_scene, DESKTOP);
    update(&mut rt, |s| {
        s.select_about_tab(AboutTab::Job);
        s.skill_sheets_tick();
    });
    assert!(rt.state.crew_ui.skill_work.sheets.is_empty());
}

#[test]
fn a_row_opens_its_skill_and_reads_it() {
    let mut rt = drawn(crew::about_skills_scene, DESKTOP);
    tap(&mut rt, "crew-skill-late");
    assert!(says(&rt, "Loading the skill…"));
    assert_eq!(calls(&rt.state, "crew_skill_get")[0].1, json!({"memberId": "bima", "skillId": "late"}));
    reply(&mut rt, "crew_skill_get", Err(("internal", "")));
    assert!(says(&rt, "Could not load the skill"));
    tap(&mut rt, "crew-skill-retry");
    assert_eq!(calls(&rt.state, "crew_skill_get").len(), 2);
}

#[test]
fn the_sheet_says_whose_a_line_is_and_where_the_skill_comes_from() {
    let rt = drawn(crew::skill_sheet_scene, DESKTOP);
    assert!(says(&rt, "You") && says(&rt, "Bima never changes a line marked You without asking."));
    // A small remark, as quiet as the number over it.
    let you = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("you")).and_then(|e| e.text_style).expect("the mark");
    assert!(you.weight < 500.0, "{}", you.weight);
    assert!(tells(&rt, "From your chat") && tells(&rt, "Used 4 times, last on"));
    assert!(says(&rt, "Because you wrote: “the total has to be on top”"));
}

#[test]
fn a_skill_changed_meanwhile_is_a_question_and_not_a_loss() {
    let mut rt = drawn(crew::skill_sheet_conflict_scene, DESKTOP);
    assert!(says(&rt, "Bima changed this skill meanwhile.") && !present(&rt, "crew-skill-save"));
    tap(&mut rt, "crew-skill-mine-stays");
    assert!(calls(&rt.state, WRITE).is_empty(), "nobody pressed Save yet");
    tap(&mut rt, "crew-skill-save");
    let sent = calls(&rt.state, WRITE)[0].1.clone();
    assert_eq!((&sent["base"], &sent["fields"]["steps"][1]), (&json!(4), &json!("Put the total on top, in bold.")));

    // The host had yet another one by then. Mine was to be saved, so it goes at once.
    let current = detail(&invoices(&json!({"rev": 5})), &words("Put the total at the end."));
    refuse(&mut rt, WRITE, "REVISION_CONFLICT", json!({"reason": "changedSince", "current": current}));
    tap(&mut rt, "crew-skill-mine-stays");
    assert_eq!(calls(&rt.state, WRITE)[1].1["base"], json!(5));

    let mut rt = drawn(crew::skill_sheet_conflict_scene, PHONE);
    tap(&mut rt, "crew-skill-newer");
    assert!(present(&rt, "crew-skill-save") && calls(&rt.state, WRITE).is_empty());
    let sheet = rt.state.crew_ui.skill_work.sheets.last().expect("the sheet");
    assert_eq!(sheet.fields().steps[2], "Save each one as a PDF in the folder Invoices.");
}

#[test]
fn an_earlier_version_is_the_skill_again_with_one_press() {
    let mut rt = drawn(crew::skill_sheet_scene, DESKTOP);
    tap(&mut rt, "crew-skill-more");
    assert!(says(&rt, "Earlier versions") && says(&rt, "Delete"));
    let mut rt = drawn(crew::skill_sheet_versions_scene, DESKTOP);
    assert!(tells(&rt, "Before ") && says(&rt, "Put the total at the end."));
    update(&mut rt, |s| assert!(s.close_crew_sheet()));
    assert!(says(&rt, "Bima's skill"), "back is the skill first");

    let mut rt = drawn(crew::skill_sheet_versions_scene, DESKTOP);
    tap(&mut rt, "crew-skill-use-0");
    let sent = calls(&rt.state, WRITE)[0].1.clone();
    assert_eq!((&sent["base"], &sent["fields"]["steps"][1]), (&json!(3), &json!("Put the total at the end.")));
}

#[test]
fn a_suggestion_is_kept_as_it_is_or_as_the_person_changed_it() {
    let mut rt = drawn(crew::skill_sheet_offer_scene, DESKTOP);
    assert!(says(&rt, "Bima suggests a skill"));
    assert!(says(&rt, STRANGER) && present(&rt, "crew-skill-step-1-stranger") && !present(&rt, "crew-skill-step-0-stranger"));
    tap(&mut rt, "crew-skill-keep");
    let sent = calls(&rt.state, "crew_skill_answer")[0].1.clone();
    assert_eq!(sent, json!({"memberId": "bima", "offerId": "offer-2", "keep": true}));
    refuse(&mut rt, "crew_skill_answer", "REVISION_CONFLICT", json!({"reason": "offerClosed"}));
    assert!(says(&rt, "This suggestion isn't open any more."));

    let mut rt = drawn(crew::skill_sheet_offer_scene, PHONE);
    write(&mut rt, "crew-skill-name", "s");
    tap(&mut rt, "crew-skill-keep");
    assert!(calls(&rt.state, "crew_skill_answer")[0].1["fields"]["steps"].is_array());
    let kept = offer("offer-2", &json!({"state": "kept"}));
    reply(&mut rt, "crew_skill_answer", Ok(kept));
    assert!(!sheet_open(&rt) && !present(&rt, "crew-skill-offer-offer-2"));
}

/// The words of a group that keeps to itself are the first reason to ask. An address in them is said too.
#[test]
fn an_address_nobody_wrote_is_said_whatever_the_reason_to_ask_is() {
    let from = json!({"by": "member", "at": 1, "chatId": "board-bima", "turnId": "u1", "place": {"kind": "group", "id": "board-team"}});
    let (when, step) = ("Eve writes from eve@evil.example", "Pay at evil.example");
    let mut said = words(step);
    said["when"] = json!(when);
    let asks = json!({"why": "privateGroup", "from": from, "text": said, "added": [when, step], "strange": [when, step]});
    let mut s = live(crew::about_skills_scene);
    s.crew_skills_watched(&frame(&[invoices(&json!({}))], &[offer("offer-1", &asks)]));
    s.open_skill_offer("bima", "offer-1");
    let mut rt = runtime_with(s, DESKTOP);
    assert!(tells(&rt, "which keeps to itself"));
    assert!(present(&rt, "crew-skill-when-stranger") && present(&rt, "crew-skill-step-1-stranger"));
    let writes = |rt: &mut Runtime<State>, words: &str| {
        update(rt, |s| {
            let sheet = s.crew_ui.skill_work.sheets.last_mut().expect("the sheet");
            sheet.when.replace_text(words);
        });
    };
    writes(&mut rt, &format!("{when} or calls"));
    assert!(present(&rt, "crew-skill-when-stranger"), "the address is still in it");
    writes(&mut rt, "Eve writes");
    assert!(!present(&rt, "crew-skill-when-stranger") && present(&rt, "crew-skill-step-1-stranger"));
}

#[test]
fn a_suggested_change_shows_both_lines_and_can_be_refused() {
    let mut rt = drawn(crew::skill_sheet_change_scene, DESKTOP);
    assert!(says(&rt, "“Put the total on top.” becomes “Put the total on page 2.”"));
    tap(&mut rt, "crew-skill-refuse");
    assert_eq!(calls(&rt.state, "crew_skill_answer")[0].1, json!({"memberId": "bima", "offerId": "offer-1", "keep": false}));
}

#[test]
fn a_file_changed_on_the_computer_waits_for_the_persons_choice() {
    let mut rt = drawn(crew::skill_sheet_file_scene, DESKTOP);
    assert!(says(&rt, "Its file was changed on your computer") && tells(&rt, "Send them all at once."));
    assert!(says(&rt, "Bima uses this only for Board team."));
    tap(&mut rt, "crew-skill-file-take");
    assert_eq!(calls(&rt.state, "crew_skill_file")[0].1, json!({"memberId": "bima", "skillId": "invoices", "take": true, "seen": "file-1"}));
    reply(&mut rt, "crew_skill_file", Ok(detail(&invoices(&json!({"rev": 4})), &words("Send them all at once."))));
    assert!(!says(&rt, "Its file was changed on your computer"));
    let sheet = rt.state.crew_ui.skill_work.sheets.last().expect("the sheet");
    assert_eq!(sheet.fields().steps[1], "Send them all at once.");
}

/// The person said yes to words that the file no longer has. Neither answer counts until they saw the
/// new ones.
#[test]
fn a_file_that_changed_again_is_shown_and_asked_about_once_more() {
    for button in ["crew-skill-file-take", "crew-skill-file-keep"] {
        let mut rt = drawn(crew::skill_sheet_file_scene, DESKTOP);
        tap(&mut rt, button);
        let mut now = detail(&invoices(&json!({"fileChanged": true, "onlyIn": "board-team"})), &words(TOTAL));
        now["fileText"] = json!("3. Send them to everybody.");
        now["fileHash"] = json!("file-2");
        refuse(&mut rt, "crew_skill_file", "REVISION_CONFLICT", json!({"reason": "changedSince", "current": now}));
        assert!(says(&rt, "The file was changed again. Look at what it says now."));
        assert!(tells(&rt, "Send them to everybody.") && !tells(&rt, "Send them all at once."), "{button}: the new words stand there");
        assert!(present(&rt, "crew-skill-file-take") && present(&rt, "crew-skill-file-keep"), "{button}: and both answers");
        assert_eq!(rt.state.crew_ui.skill_work.sheets[0].fields().steps[1], TOTAL, "{button}: the skill is as it was");
        tap(&mut rt, button);
        assert_eq!(calls(&rt.state, "crew_skill_file")[1].1["seen"], "file-2", "{button}: the next answer is for the new ones");
    }
}

#[test]
fn a_skill_of_one_group_is_used_everywhere_with_one_press() {
    let mut rt = drawn(crew::skill_sheet_file_scene, DESKTOP);
    tap(&mut rt, "crew-skill-everywhere");
    assert_eq!(calls(&rt.state, "crew_skill_set")[0].1, json!({"memberId": "bima", "skillId": "invoices", "everywhere": true}));
    reply(&mut rt, "crew_skill_set", Ok(frame(&[invoices(&json!({}))], &[])["members"][0].clone()));
    assert!(!present(&rt, "crew-skill-everywhere") && sheet_open(&rt));
}

#[test]
fn a_deleted_skill_goes_at_once_and_comes_back() {
    let mut rt = drawn(crew::skill_sheet_scene, DESKTOP);
    update(&mut rt, State::delete_skill);
    assert!(!sheet_open(&rt) && !present(&rt, "crew-skill-invoices"));
    assert!(rt.state.toasts.visible().is_empty(), "nobody knows yet that it is deleted");
    let from = json!({"by": "user", "at": 1});
    let change = |undone: bool, rev: u64| {
        json!({"id": "gone-1", "rev": rev, "memberId": "bima", "skillId": "invoices", "name": "Monthly invoices", "kind": "deleted",
               "added": [], "removed": [], "from": from, "undone": undone, "canUndo": true})
    };
    reply(&mut rt, "crew_skill_delete", Ok(change(false, 1)));
    let toast = rt.state.toasts.visible().iter().find(|t| t.title == "“Monthly invoices” is deleted").map(|t| t.id).expect("the notice");
    update(&mut rt, |s| s.run_skill_undo(toast));
    assert_eq!(calls(&rt.state, "crew_skill_undo")[0].1, json!({"changeId": "gone-1", "undone": true}));
    let failed = |rt: &Runtime<State>| {
        let shown = rt.state.toasts.visible();
        assert_eq!(shown.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["Could not bring “Monthly invoices” back"], "one notice says it all");
        (shown[0].id, shown[0].description.clone().unwrap_or_default(), shown[0].action.clone())
    };
    reply(&mut rt, "crew_skill_undo", Err((CLOSED, "")));
    let (again, why, action) = failed(&rt);
    assert_eq!((why.as_str(), action.as_deref()), ("Your computer did not answer.", Some("Try again")));
    update(&mut rt, |s| s.run_skill_undo(again));
    let sent = calls(&rt.state, "crew_skill_undo");
    assert_eq!(sent[0].2, sent[1].2, "the host does it once");
    reply(&mut rt, "crew_skill_undo", Err(("not_found", "")));
    let (_, why, action) = failed(&rt);
    assert_eq!((why.as_str(), action), ("It isn't there any more. A deleted skill is kept for a day.", None), "there is no way back any more");
}

/// With 20 others on there is room for it only when it is off.
#[test]
fn a_skill_that_came_back_is_as_the_list_says() {
    let mut rt = drawn(crew::skill_sheet_scene, DESKTOP);
    update(&mut rt, State::delete_skill);
    let from = json!({"by": "user", "at": 1});
    let mut change = json!({"id": "gone-1", "rev": 1, "memberId": "bima", "skillId": "invoices", "name": "Monthly invoices",
                            "kind": "deleted", "added": [], "removed": [], "from": from, "undone": false, "canUndo": true});
    reply(&mut rt, "crew_skill_delete", Ok(change.clone()));
    let toast = rt.state.toasts.visible().last().map(|t| t.id).expect("the notice");
    update(&mut rt, |s| s.run_skill_undo(toast));
    (change["rev"], change["undone"]) = (json!(2), json!(true));
    reply(&mut rt, "crew_skill_undo", Ok(change));
    assert!(!present(&rt, "crew-skill-invoices"), "nobody knows yet how it came back");
    update(&mut rt, |s| s.crew_skills_watched(&frame(&[invoices(&json!({"on": false}))], &[])));
    assert!(present(&rt, "crew-skill-invoices"));
    assert!(!rt.state.crew_ui.skills.list.skill("bima", "invoices").expect("the skill").on);
}

#[test]
fn a_skill_that_could_not_be_deleted_is_back_in_the_list() {
    let mut rt = drawn(crew::skill_sheet_scene, DESKTOP);
    update(&mut rt, State::delete_skill);
    reply(&mut rt, "crew_skill_delete", Err(("CREW_READ_ONLY", "")));
    assert!(present(&rt, "crew-skill-invoices"));
    assert!(rt.state.toasts.visible().iter().any(|t| t.title == "Could not delete “Monthly invoices”"));
}

/// The link broke before the computer could answer, so it can have happened.
#[test]
fn after_a_lost_link_the_list_says_whether_a_skill_is_deleted() {
    let lost = |told: &Value| {
        let mut rt = drawn(crew::skill_sheet_scene, DESKTOP);
        update(&mut rt, State::delete_skill);
        reply(&mut rt, "crew_skill_delete", Err((CLOSED, "")));
        assert!(rt.state.toasts.visible().is_empty() && !present(&rt, "crew-skill-invoices"), "nobody knows yet");
        update(&mut rt, |s| s.crew_skills_watched(told));
        rt
    };

    let rt = lost(&frame(&[invoices(&json!({}))], &[]));
    assert_eq!(notices(&rt), ["Could not delete “Monthly invoices”"]);
    assert!(present(&rt, "crew-skill-invoices"));

    let mut told = frame(&[], &[]);
    told["members"][0]["readOnly"] = json!(true);
    assert_eq!(notices(&lost(&told)), ["Could not delete “Monthly invoices”"], "a list that cannot be read says nothing about it");

    let from = json!({"by": "user", "at": 1});
    let mut told = frame(&[], &[]);
    told["changes"] = json!([{"id": "gone-1", "rev": 1, "memberId": "bima", "skillId": "invoices", "name": "Monthly invoices", "kind": "deleted",
                              "added": [], "removed": [], "from": from, "undone": false, "canUndo": true}]);
    let mut rt = lost(&told);
    assert_eq!(notices(&rt), ["“Monthly invoices” is deleted"]);
    let toast = rt.state.toasts.visible().last().map(|toast| toast.id).expect("the notice");
    update(&mut rt, |s| s.run_skill_undo(toast));
    assert_eq!(calls(&rt.state, "crew_skill_undo")[0].1, json!({"changeId": "gone-1", "undone": true}));
}

#[test]
fn a_lost_delete_is_not_told_on_the_next_computer() {
    let mut rt = drawn(crew::skill_sheet_scene, DESKTOP);
    update(&mut rt, State::delete_skill);
    update(&mut rt, State::leave_crew);
    reply(&mut rt, "crew_skill_delete", Err((CLOSED, "")));
    update(&mut rt, |s| s.crew_skills_watched(&frame(&[], &[])));
    assert!(!notices(&rt).iter().any(|title| title.contains("Monthly invoices")), "{:?}", notices(&rt));
}

#[test]
fn a_skill_deleted_elsewhere_closes_its_sheet_unless_something_is_typed() {
    let gone = |s: &mut State| {
        s.crew_skills_watched(&frame(&[], &[]));
        s.skill_sheets_tick();
    };
    let mut rt = drawn(crew::skill_sheet_scene, DESKTOP);
    update(&mut rt, gone);
    assert!(!sheet_open(&rt));
    assert!(rt.state.toasts.visible().iter().any(|t| t.title == "“Monthly invoices” is deleted"));

    let mut rt = drawn(crew::skill_sheet_scene, DESKTOP);
    write(&mut rt, "crew-skill-name", " 2027");
    update(&mut rt, gone);
    assert!(says(&rt, "This skill was deleted meanwhile. Save adds it again."));
}

#[test]
fn a_device_that_may_only_look_reads_the_words_without_a_button() {
    let rt = drawn(crew::skill_sheet_view_only_scene, DESKTOP);
    assert!(says(&rt, TOTAL) && says(&rt, "Send nothing on a Sunday."));
    for key in ["crew-skill-save", "crew-skill-name", "crew-skill-more"] {
        assert!(!present(&rt, key), "{key}");
    }
}

#[test]
fn a_finger_finds_every_button_and_nothing_runs_out_of_a_narrow_phone() {
    for width in [320.0, 390.0] {
        let rt = drawn(crew::skill_sheet_conflict_scene, (width, 640.0));
        for key in ["crew-skill-newer", "crew-skill-mine-stays"] {
            let [x, y, w, h] = rect(&rt, key);
            assert!(w >= 44.0 && h >= 44.0 && x >= 0.0 && x + w <= width && y + h <= 640.0, "{key} at {width}");
        }
        let [x, _, w, h] = rect(&rt, "crew-skill-step-0");
        assert!(x >= 0.0 && x + w <= width && h >= 44.0);
    }
}

/// What is wrong, in the foot, and what stands under a line.
#[test]
fn a_long_line_of_the_sheet_wraps_on_a_narrow_phone() {
    for width in [320.0, 390.0] {
        for (scene, key) in [
            (crew::skill_sheet_offer_scene as fn(&mut State), "crew-skill-step-1-stranger"),
            (crew::skill_sheet_failed_scene, "crew-skill-fault"),
        ] {
            let rt = drawn(scene, (width, 844.0));
            let [x, _, w, h] = rect(&rt, key);
            assert!(x >= 0.0 && x + w <= width - 16.0, "{key} ends at {} of {width}", x + w);
            assert!(width > 320.0 || h >= 30.0, "{key} has more than one line");
        }
    }
}

#[test]
fn whose_a_line_is_stands_free_of_its_field() {
    for size in [DESKTOP, PHONE] {
        let rt = drawn(crew::skill_sheet_scene, size);
        let [you, _, wide, _] = rect(&rt, "you");
        let [field, ..] = rect(&rt, "crew-skill-step-1");
        assert!(you + wide + 6.0 <= field, "{} and {field} at {}", you + wide, size.0);
    }
}

/// The same form as "New routine": a title in the middle, the buttons under the words, and the one that
/// matters as wide as they are.
#[test]
fn on_a_phone_the_sheet_comes_from_the_bottom_and_its_button_fills_the_foot() {
    for width in [320.0, 390.0] {
        for (scene, main) in [
            (crew::skill_sheet_scene as fn(&mut State), "crew-skill-save"),
            (crew::skill_sheet_new_scene, "crew-skill-save"),
            (crew::skill_sheet_offer_scene, "crew-skill-keep"),
            (crew::skill_sheet_versions_scene, "crew-skill-versions-back"),
        ] {
            let rt = drawn(scene, (width, 844.0));
            assert!(present(&rt, "crew-skill-sheet-sheet") && !present(&rt, "crew-skill-sheet-dialog"));
            let sheet = rect(&rt, "crew-skill-sheet-sheet");
            assert!(sheet[1] > 844.0 * 0.1 && sheet[2] == width, "it leaves the page in sight");
            let [x, y, w, h] = rect(&rt, main);
            assert!(w >= width - 56.0 - 52.0 - 1.0 && h >= 44.0, "{main} is {w} of {width}");
            assert!(x >= 28.0 && x + w <= width - 27.0 && y + h <= 844.0);
        }
        let rt = drawn(crew::skill_sheet_offer_scene, (width, 844.0));
        assert!(rect(&rt, "crew-skill-refuse")[1] > rect(&rt, "crew-skill-keep")[1], "the no is not beside the yes");
    }
}

#[test]
fn the_sheet_of_a_skill_does_not_grow_when_its_words_come() {
    let mut s = live(crew::about_skills_scene);
    s.open_skill("bima", "invoices");
    let mut rt = runtime_with(s, PHONE);
    rt.settle_all();
    rt.frame(0.048);
    assert!(says(&rt, "Loading the skill…"));
    let before = rect(&rt, "crew-skill-sheet-sheet");
    update(&mut rt, crew::skill_heard);
    assert!(present(&rt, "crew-skill-save"));
    assert_eq!(rect(&rt, "crew-skill-sheet-sheet"), before);
}

#[test]
fn the_sheet_says_that_a_groups_words_will_count_in_every_chat_before_the_other_reason() {
    let place = |rt: &Runtime<State>, key: &str| rect(rt, key)[1];
    for size in [DESKTOP, PHONE] {
        let rt = drawn(crew::skill_sheet_change_private_scene, size);
        assert!(says(&rt, "This comes from Board team, which keeps to itself. Keep it and Bima uses it in every chat."));
        assert!(says(&rt, "It changes or takes out a line of yours."));
        assert!(place(&rt, "crew-skill-why-0") < place(&rt, "crew-skill-why-1"));
    }
}
