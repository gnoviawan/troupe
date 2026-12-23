//! A routine an app starts, from the dialog to the host's `when` and back.

use model::crew_routines::Missed;
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::DeviceAccess;

use super::*;
use crate::crew::app_source::{Checks, Issue, Look, Part};
use crate::crew::routine_draft::{Draft, Field};
use crate::crew::routine_event_scenes::{apps, sample};
use crate::crew::routines::Then;
use crate::crew_routines_tests::{answer, calls, dialog, frame, proposal, routine, set_message, with};
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);

/// More than this client knows, and a cadence it does not offer.
fn when() -> Value {
    json!({
        "kind": "app_items", "server_id": "gmail", "tool": "search_mail",
        "arguments": [{"name": "folder", "value": "INBOX"}, {"name": "limit", "value": "20"}],
        "items": "{{result.messages}}", "key": "{{item.id}}", "time": "{{item.received_at}}",
        "every_ms": 420_000, "active_hours": {"from": "08:00", "to": "20:00", "timezone": "Asia/Jayapura"},
        "later": {"kept": [1, 2.5]},
    })
}

fn event(mut stored: Value) -> Value {
    stored["when"] = when();
    stored["whenLabel"] =
        json!("When Gmail has something new (search_mail), checked every 7m, 08:00 to 20:00 (Asia/Jayapura)");
    stored
}

fn draft(s: &mut State) -> &mut Draft {
    s.crew_ui.routines.dialog.as_mut().expect("the dialog")
}

/// A stored event routine, open with its When unfolded and the host's list of apps in.
fn editing() -> State {
    let mut s = with(&[event(routine("a"))]);
    s.edit_routine("a");
    draft(&mut s).toggle_when();
    s.crew_source_tick();
    answer(&mut s, "crew_app_checks", Ok(apps()));
    s
}

/// Draw again after the state changed under it, with nothing still moving.
fn draw(rt: &mut rune::Runtime<State>) {
    rt.settle_all();
    rt.frame(0.016);
    rt.frame(0.016);
}

fn asked(s: &State) -> usize {
    calls(s, "crew_app_checks").len() + calls(s, "crew_app_sample").len()
}

fn saved(s: &State) -> Value {
    calls(s, "crew_routine_save").last().expect("a save").1.clone()
}

#[test]
fn an_edit_of_the_name_sends_the_trigger_back_whole_and_asks_the_app_nothing() {
    let mut s = with(&[event(routine("a"))]);
    s.edit_routine("a");
    s.crew_source_tick();
    assert!(draft(&mut s).untouched());
    draft(&mut s).name = TextEdit::new("Sweep");
    draft(&mut s).missed = Missed::Skip;
    s.submit_routine(Then::Close);
    assert_eq!(saved(&s)["when"], when());
    assert_eq!(saved(&s)["name"], "Sweep");
    assert_eq!(asked(&s), 0);
}

#[test]
fn an_untouched_proposal_is_approved_as_it_stands() {
    let mut s = with(&[event(proposal("p"))]);
    s.open_routine("p");
    s.submit_routine(Then::Close);
    assert_eq!(calls(&s, "crew_routine_approve").len(), 1);
    assert!(calls(&s, "crew_routine_save").is_empty());
}

#[test]
fn a_trigger_this_client_cannot_read_stays_until_an_app_is_picked() {
    let mut odd = routine("a");
    odd["when"] = json!({"kind": "app_items", "server_id": "mail", "check": {"new": "shape"}});
    let mut s = with(&[odd.clone()]);
    s.edit_routine("a");
    assert!(draft(&mut s).untouched());
    set_message(&mut s, "Other words.");
    s.submit_routine(Then::Close);
    assert_eq!(saved(&s)["when"], odd["when"]);
}

#[test]
fn a_new_routine_is_made_from_what_the_app_has_now() {
    let mut s = with(&[]);
    s.new_routine("mia");
    set_message(&mut s, "Tell me what needs an answer.");
    s.crew_source_tick();
    assert_eq!(asked(&s), 0, "a routine at a time needs no app");
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "crew-routine-when");
    tap(&mut rt, "crew-routine-start/1");
    rt.state.crew_source_tick();
    rt.state.crew_source_tick();
    assert_eq!(calls(&rt.state, "crew_app_checks").len(), 1);
    assert_eq!(calls(&rt.state, "crew_app_checks")[0].1, json!({"memberId": "mia"}));
    answer(&mut rt.state, "crew_app_checks", Ok(apps()));
    let picker = &mut draft(&mut rt.state).event.picker;
    picker.pick_app("gmail");
    picker.pick_tool("search_mail");
    picker.fill("folder", "INBOX");
    draw(&mut rt);
    tap(&mut rt, "crew-source-look");
    let look = calls(&rt.state, "crew_app_sample")[0].1.clone();
    assert_eq!(
        look,
        json!({"memberId": "mia", "serverId": "gmail", "tool": "search_mail",
            "arguments": [{"name": "folder", "value": "INBOX"}]})
    );
    answer(&mut rt.state, "crew_app_sample", Ok(sample()));
    rt.state.submit_routine(Then::Close);
    assert_eq!(
        saved(&rt.state)["when"],
        json!({"kind": "app_items", "server_id": "gmail", "tool": "search_mail",
            "arguments": [{"name": "folder", "value": "INBOX"}], "items": "{{result.messages}}",
            "key": "{{item.id}}", "time": "{{item.received_at}}", "every_ms": 600_000})
    );
    // A second press while the host asks the app sends nothing more.
    rt.state.submit_routine(Then::Close);
    assert_eq!(calls(&rt.state, "crew_routine_save").len(), 1);
    draw(&mut rt);
    assert!(present(&rt, "crew-routine-saving"));
}

#[test]
fn turning_on_without_a_look_says_what_to_do_and_sends_nothing() {
    let mut s = with(&[]);
    s.new_routine("mia");
    set_message(&mut s, "Tell me.");
    draft(&mut s).set_from_app(true);
    s.crew_source_tick();
    answer(&mut s, "crew_app_checks", Ok(apps()));
    s.submit_routine(Then::Close);
    assert!(draft(&mut s).when_open);
    assert_eq!(draft(&mut s).event.picker.error, Some((Part::App, "Pick an app.".to_owned())));
    assert!(matches!(dialog(&s).error, Some((Field::Form, _))));
    assert!(calls(&s, "crew_routine_save").is_empty());
}

#[test]
fn each_side_keeps_what_was_typed() {
    let mut s = editing();
    draft(&mut s).set_from_app(false);
    draft(&mut s).time = TextEdit::new("09:30");
    draft(&mut s).set_from_app(true);
    assert!(draft(&mut s).untouched());
    draft(&mut s).set_from_app(false);
    s.submit_routine(Then::Close);
    assert_eq!((&saved(&s)["when"]["kind"], &saved(&s)["when"]["expr"]), (&json!("cron"), &json!("30 9 * * *")));
}

#[test]
fn another_detail_is_saved_with_the_rest_of_the_trigger() {
    let mut s = editing();
    draft(&mut s).event.picker.fill("folder", "Orders");
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-routine-source-differs"));
    let mut s = rt.state;
    s.submit_routine(Then::Close);
    let mut expected = when();
    expected["arguments"][0]["value"] = json!("Orders");
    assert_eq!(saved(&s)["when"], expected);
}

#[test]
fn hours_and_cadence_are_read_back_and_checked() {
    let mut s = editing();
    let event = &mut draft(&mut s).event;
    assert_eq!((event.every_ms, event.between), (420_000, true));
    event.to = TextEdit::new("8:00");
    s.submit_routine(Then::Close);
    assert_eq!(dialog(&s).error, Some((Field::When, "Pick two different times.".to_owned())));
    let event = &mut draft(&mut s).event;
    event.to = TextEdit::new("21:30");
    event.every_ms = 3_600_000;
    s.submit_routine(Then::Close);
    let when = &saved(&s)["when"];
    assert_eq!(when["active_hours"], json!({"from": "08:00", "to": "21:30", "timezone": "Asia/Jayapura"}));
    assert_eq!(when["every_ms"], 3_600_000);

    let mut s = editing();
    draft(&mut s).event.between = false;
    s.submit_routine(Then::Close);
    assert!(saved(&s)["when"].get("active_hours").is_none());
}

#[test]
fn new_hours_are_in_this_devices_zone() {
    let mut event = Event::new("mia");
    event.between = true;
    let hours = event.hours("Asia/Jakarta").expect("times").expect("hours");
    assert_eq!((hours.from.as_str(), hours.to.as_str(), hours.timezone.as_str()), ("08:00", "20:00", "Asia/Jakarta"));
}

#[test]
fn the_sentence_names_the_app_the_check_and_the_member() {
    let mut s = editing();
    let words = "When Gmail has something new (Search mail), Mia starts within 7 minutes, 08:00 to 20:00 (Asia/Jayapura).";
    assert_eq!(draft(&mut s).event.sentence("Mia", "UTC").as_deref(), Some(words));
}

#[test]
fn a_late_answer_for_another_choice_is_dropped() {
    let mut s = editing();
    s.look_into_app(HOST);
    let late = calls(&s, "crew_app_sample")[0].0;
    draft(&mut s).event.picker.pick_tool("list_labels");
    let reply = |s: &mut State, call| s.apply(client::ws::Output::Reply { call, result: Ok(Some(sample())) });
    reply(&mut s, late);
    assert_eq!(draft(&mut s).event.picker.look, Look::Not);
    s.look_into_app(HOST);
    reply(&mut s, late);
    assert!(matches!(draft(&mut s).event.picker.look, Look::Asking(_)));
}

#[test]
fn closing_the_dialog_ends_its_reads() {
    let mut s = with(&[]);
    s.new_routine("mia");
    draft(&mut s).set_from_app(true);
    s.crew_source_tick();
    let call = calls(&s, "crew_app_checks")[0].0;
    routine_dialog::close(&mut s);
    s.apply(client::ws::Output::Reply { call, result: Ok(Some(apps())) });
    s.new_routine("mia");
    s.crew_source_tick();
    assert_eq!(asked(&s), 1);
    assert_eq!(draft(&mut s).event.picker.checks, Checks::Unread);
}

#[test]
fn another_member_has_other_apps() {
    let mut s = editing();
    draft(&mut s).set_member("leo");
    s.crew_source_tick();
    assert_eq!(calls(&s, "crew_app_checks")[1].1, json!({"memberId": "leo"}));
}

#[test]
fn a_new_link_asks_again() {
    let mut s = editing();
    s.look_into_app(HOST);
    draft(&mut s).event.picker.ask_again();
    s.crew_source_tick();
    s.crew_ui.routines.relink();
    let picker = &draft(&mut s).event.picker;
    assert_eq!((&picker.checks, &picker.look), (&Checks::Wanted, &Look::Not));
}

#[test]
fn an_older_host_keeps_routines_at_a_time() {
    let mut s = with(&[]);
    s.new_routine("mia");
    set_message(&mut s, "Tell me.");
    draft(&mut s).set_from_app(true);
    s.crew_source_tick();
    answer(&mut s, "crew_app_checks", Err(("not_implemented", "`crew_app_checks` is not implemented by this server")));
    draft(&mut s).when_open = true;
    let rt = runtime_with(s, DESKTOP);
    let said = "From an app needs a newer Troupe server";
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(said)));
    let mut s = rt.state;
    draft(&mut s).set_from_app(false);
    s.submit_routine(Then::Close);
    assert_eq!(saved(&s)["when"]["kind"], "cron");
}

#[test]
fn a_device_that_may_only_look_sees_the_check_and_asks_nothing() {
    let mut s = with(&[event(routine("a"))]);
    s.device_trust.list.current_device_access = Some(DeviceAccess::ViewOnly);
    s.edit_routine("a");
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "crew-routine-when");
    draw(&mut rt);
    rt.state.crew_source_tick();
    rt.state.look_into_app(HOST);
    assert!(present(&rt, "crew-source-app-pick") && present(&rt, "crew-source-tool-pick"));
    assert!(!present(&rt, "crew-routine-start"), "it can't change what starts it");
    assert_eq!(asked(&rt.state), 0);
}

#[test]
fn the_hosts_reasons_about_when_land_there() {
    let event = Event::new("mia");
    for code in ["event_cadence_out_of_range", "invalid_active_hours"] {
        let issue = Issue { code: code.into(), message: String::new() };
        assert_eq!(Field::of_reason(&issue, &event).map(|(field, _)| field), Some(Field::When), "{code}");
    }
    let issue = Issue { code: "unknown_mcp_tool".into(), message: String::new() };
    assert_eq!(Field::of_reason(&issue, &event).map(|(field, _)| field), Some(Field::Source(Part::Tool)));
}

#[test]
fn a_change_on_another_device_keeps_a_check_changed_here() {
    let mut s = editing();
    draft(&mut s).event.picker.fill("folder", "Orders");
    let mut newer = event(routine("a"));
    newer["revision"] = json!(5);
    newer["message"] = json!("Their words.");
    frame(&mut s, &[newer.clone()]);
    assert_eq!(dialog(&s).message.text, "Their words.");
    s.submit_routine(Then::Close);
    assert_eq!(saved(&s)["when"]["arguments"][0]["value"], "Orders");

    let mut s = editing();
    newer["when"]["tool"] = json!("list_labels");
    frame(&mut s, &[newer]);
    assert_eq!(draft(&mut s).event.picker.tool_name().as_deref(), Some("List labels"));
    assert!(draft(&mut s).untouched());
}

#[test]
fn every_scene_draws_and_its_buttons_stay_on_a_phones_screen() {
    let scenes: [(fn(&mut State), &str); 6] = [
        (crew::event_pick_scene, "crew-source-app-menu"),
        (crew::event_none_scene, "crew-source-add"),
        (crew::event_sign_in_scene, "crew-source-sign-in"),
        (crew::event_details_scene, "crew-source-error"),
        (crew::event_found_scene, "crew-source-item-4"),
        (crew::event_edit_scene, "crew-source-key-pick"),
    ];
    for size in [DESKTOP, PHONE] {
        for (scene, key) in scenes {
            let mut s = State::default();
            scene(&mut s);
            let mut rt = runtime_with(s, size);
            draw(&mut rt);
            assert!(present(&rt, key), "{key} at {size:?}");
            if size == PHONE {
                let (_, y) = rt.find("crew-routine-save").expect("the button");
                assert!(y < PHONE.1, "{key}: the button is at {y}");
            }
        }
    }
}

#[test]
fn signing_in_leaves_the_dialog_for_the_app() {
    let mut s = State::default();
    crew::event_sign_in_scene(&mut s);
    let mut rt = runtime_with(s, DESKTOP);
    draw(&mut rt);
    tap_settled(&mut rt, "crew-source-sign-in");
    assert!(rt.state.crew_ui.routines.dialog.is_none());
    assert!(!present(&rt, "crew-routine-dialog"));
}
