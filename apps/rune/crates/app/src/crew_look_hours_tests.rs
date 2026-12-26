//! The hours a member looks around in, on About → Initiative: when typed times save, and what gives
//! way to another device.

use model::crew_initiative_settings::{Field, Setting};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use crate::State;
use crate::crew::about_state::AboutTab;
use crate::crew::initiative::NOT_ANSWERED;
use crate::crew::initiative_settings::{CHANGED, FROM, Spot, TO};
use crate::crew_member_initiative_tests::{
    DESKTOP, SET, fault, frame, look, looking, member, on_tab, saved, says, sent,
};
use crate::crew_routines_tests::{answer, calls};
use crate::sync::CLOSED;
use crate::tests::{runtime_with, tap};

/// Type over the first of the two times.
fn type_from(s: &mut State, from: &str) {
    s.crew_ui.initiative.settings.hours.as_mut().expect("unfolded").from = rune::TextEdit::new(from);
}

fn from_time(s: &State) -> &str {
    &s.crew_ui.initiative.settings.hours.as_ref().expect("unfolded").from.text
}

fn later() -> Value {
    json!({"level": "suggest", "looks": [look("a")], "revision": 4,
        "hours": {"days": ["mon", "tue"], "from": "10:00", "to": "18:00", "timezone": "Asia/Jakarta"}})
}

#[test]
fn the_hours_save_when_the_times_are_left_and_not_while_they_are_typed() {
    let mut s = looking();
    s.toggle_hours("leo");
    s.crew_about_tick(Some(FROM));
    type_from(&mut s, "9:30");
    s.crew_about_tick(Some(FROM));
    s.crew_about_tick(Some(TO));
    assert!(sent(&s, SET).is_empty(), "the other time is still to come");
    s.crew_about_tick(None);
    assert_eq!(sent(&s, SET)[0]["hours"]["from"], "09:30");
    s.crew_about_tick(Some(FROM));
    type_from(&mut s, "soon");
    s.crew_about_tick(None);
    assert_eq!(fault(&s, &Spot::Times).as_deref(), Some("Enter times like 08:00."));
    assert_eq!(sent(&s, SET).len(), 1);
    type_from(&mut s, "20:00");
    s.select_about_tab(AboutTab::Job);
    s.crew_about_tick(None);
    assert!(s.crew_ui.initiative.settings.hours.is_none(), "leaving the tab folds them away");
    assert_eq!(sent(&s, SET).len(), 1, "from and to are the same");
}

#[test]
fn hours_nobody_typed_over_follow_another_device_and_send_nothing() {
    let mut s = looking();
    s.toggle_hours("leo");
    s.crew_about_tick(Some(FROM));
    frame(&mut s, &[member("leo", &later())]);
    assert_eq!(from_time(&s), "10:00");
    s.crew_about_tick(None);
    assert!(sent(&s, SET).is_empty());
    assert_eq!(fault(&s, &Spot::Field(Field::Hours)), None);
}

#[test]
fn hours_typed_over_ones_another_device_changed_give_way_and_say_so() {
    let mut s = looking();
    s.toggle_hours("leo");
    s.crew_about_tick(Some(FROM));
    type_from(&mut s, "09:30");
    frame(&mut s, &[member("leo", &later())]);
    assert_eq!(from_time(&s), "09:30", "not under the keyboard");
    s.crew_about_tick(None);
    assert!(sent(&s, SET).is_empty());
    assert_eq!(from_time(&s), "10:00");
    assert_eq!(fault(&s, &Spot::Times).as_deref(), Some(CHANGED));
}

#[test]
fn hours_the_host_refused_as_old_are_not_sent_again_when_the_field_is_left() {
    let mut s = looking();
    s.toggle_hours("leo");
    s.crew_about_tick(Some(FROM));
    type_from(&mut s, "09:30");
    s.save_hours();
    answer(&mut s, SET, Err(("REVISION_CONFLICT", "it is at revision 4")));
    answer(&mut s, "crew_initiative", Ok(json!({"members": [member("leo", &later())], "ideas": []})));
    assert_eq!(from_time(&s), "10:00");
    s.crew_about_tick(None);
    assert_eq!(sent(&s, SET).len(), 1);
    assert_eq!(fault(&s, &Spot::Field(Field::Hours)).as_deref(), Some(CHANGED));
}

#[test]
fn hours_a_lost_link_kept_from_the_host_stay_to_be_tried_again() {
    let mut s = looking();
    s.toggle_hours("leo");
    let leave_with = |s: &mut State, from: &str| {
        s.crew_about_tick(Some(FROM));
        type_from(s, from);
        s.crew_about_tick(None);
    };
    leave_with(&mut s, "09:30");
    answer(&mut s, SET, Err((CLOSED, "")));
    frame(&mut s, &[member("leo", &json!({"level": "suggest", "looks": [look("a")]}))]);
    assert_eq!(from_time(&s), "09:30");
    assert_eq!(fault(&s, &Spot::Field(Field::Hours)).as_deref(), Some(NOT_ANSWERED));
    s.crew_about_tick(Some(FROM));
    s.crew_about_tick(None);
    let commands: Vec<_> = calls(&s, SET).into_iter().map(|(_, _, command)| command).collect();
    assert_eq!(commands.len(), 2);
    assert_eq!(commands[0], commands[1], "the host does it once");
    answer(&mut s, SET, Err((CLOSED, "")));
    frame(&mut s, &[member("leo", &later())]);
    assert_eq!(from_time(&s), "10:00");
    assert_eq!(fault(&s, &Spot::Times).as_deref(), Some(CHANGED));
    assert_eq!(fault(&s, &Spot::Field(Field::Hours)), None, "nothing is left to try again");
}

#[test]
fn saving_and_another_device_leave_the_keyboard_in_the_times() {
    let press = |rt: &mut Runtime<State>, key: Key| {
        rt.key(KeyEvent { key, mods: Mods::default() });
        rt.frame(0.016);
    };
    let types = |rt: &Runtime<State>| rt.elements().iter().any(|e| e.key.as_deref() == Some(FROM) && e.focused);
    let mut s = looking();
    s.toggle_hours("leo");
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, FROM);
    press(&mut rt, Key::End);
    for _ in 0.."08:00".len() {
        press(&mut rt, Key::Backspace);
    }
    press(&mut rt, Key::Text("9:30".into()));
    press(&mut rt, Key::Enter);
    assert_eq!(sent(&rt.state, SET)[0]["hours"]["from"], "09:30");
    assert_eq!(from_time(&rt.state), "09:30");
    assert!(types(&rt), "Enter saves and stays");
    let mut elsewhere = later();
    elsewhere["revision"] = json!(5);
    rt.update(|s, _| {
        let mut hours = member("leo", &json!({}))["hours"].clone();
        hours["from"] = json!("09:30");
        saved(s, 4, &json!({"level": "suggest", "looks": [look("a")], "hours": hours}));
        frame(s, &[member("leo", &elsewhere)]);
    });
    rt.frame(0.016);
    rt.frame(0.016);
    assert_eq!(from_time(&rt.state), "10:00");
    assert!(types(&rt), "another device changes the words and not the focus");
    press(&mut rt, Key::Backspace);
    assert_eq!(from_time(&rt.state), "10:0");
}

#[test]
fn hours_lost_twice_never_go_over_another_devices() {
    let typing = || {
        let mut s = looking();
        s.toggle_hours("leo");
        s.crew_about_tick(Some(FROM));
        type_from(&mut s, "09:30");
        s.save_hours();
        s
    };
    let gives_way = |mut s: State| {
        let before = sent(&s, SET).len();
        s.crew_about_tick(None);
        assert_eq!(sent(&s, SET).len(), before);
        assert_eq!(from_time(&s), "10:00");
        assert_eq!(fault(&s, &Spot::Times).as_deref(), Some(CHANGED));
    };
    // The other device was first, and then the answer was lost.
    let mut s = typing();
    frame(&mut s, &[member("leo", &later())]);
    answer(&mut s, SET, Err((CLOSED, "")));
    gives_way(s);
    // The second loss is of a change with no hours in it.
    let mut s = typing();
    answer(&mut s, SET, Err((CLOSED, "")));
    frame(&mut s, &[member("leo", &later())]);
    s.set_initiative("leo", Setting::StopAt(70));
    answer(&mut s, SET, Err((CLOSED, "")));
    gives_way(s);
}

#[test]
fn hours_typed_while_the_host_refuses_older_ones_still_go() {
    let mut s = looking();
    s.toggle_hours("leo");
    s.crew_about_tick(Some(FROM));
    type_from(&mut s, "09:30");
    s.save_hours();
    type_from(&mut s, "10:30");
    answer(&mut s, SET, Err(("CREW_INITIATIVE_FAILED", "The disk is full")));
    assert_eq!(from_time(&s), "10:30");
    s.crew_about_tick(None);
    let sent = sent(&s, SET);
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1]["hours"]["from"], "10:30");
    assert_eq!(fault(&s, &Spot::Field(Field::Hours)), None);
}

#[test]
fn a_day_and_the_times_keep_what_the_other_says() {
    let mut s = looking();
    s.toggle_hours("leo");
    s.crew_about_tick(Some(FROM));
    type_from(&mut s, "09:30");
    frame(&mut s, &[member("leo", &later())]);
    s.crew_about_tick(None);
    s.toggle_look_day("leo", "tue");
    assert_eq!(sent(&s, SET).len(), 1);
    assert_eq!(fault(&s, &Spot::Times).as_deref(), Some(CHANGED));

    let hours = json!({"days": ["mon"], "from": "08:00", "to": "20:00", "timezone": "Asia/Jakarta"});
    let mut s = on_tab(&json!({"level": "suggest", "looks": [look("a")], "hours": hours}));
    s.toggle_hours("leo");
    s.crew_about_tick(Some(FROM));
    type_from(&mut s, "09:30");
    s.toggle_look_day("leo", "mon");
    s.crew_about_tick(None);
    assert_eq!(fault(&s, &Spot::Field(Field::Hours)).as_deref(), Some("Pick at least one day."));
    assert!(says(&runtime_with(s, DESKTOP), "Pick at least one day."));
}

#[test]
fn a_day_goes_after_the_times_that_are_typed() {
    let mut s = looking();
    s.toggle_hours("leo");
    s.crew_about_tick(Some(FROM));
    type_from(&mut s, "soon");
    s.toggle_look_day("leo", "sat");
    assert!(sent(&s, SET).is_empty(), "the times are wrong");
    type_from(&mut s, "09:30");
    s.toggle_look_day("leo", "sat");
    assert_eq!(sent(&s, SET)[0]["hours"]["from"], "09:30");
    let shown = s.member_initiative("leo").expect("Leo").hours;
    assert_eq!((shown.from.as_str(), shown.has("sat")), ("09:30", false));
}

#[test]
fn hours_refused_after_the_tab_was_left_say_so_in_a_toast() {
    let mut s = looking();
    s.toggle_hours("leo");
    s.crew_about_tick(Some(FROM));
    type_from(&mut s, "09:30");
    s.select_about_tab(AboutTab::Job);
    s.crew_about_tick(None);
    assert_eq!(sent(&s, SET).len(), 1);
    assert!(s.toasts.visible().is_empty());
    answer(&mut s, SET, Err(("CREW_INITIATIVE_FAILED", "The disk is full")));
    let titles: Vec<_> = s.toasts.visible().iter().map(|toast| toast.title.clone()).collect();
    assert_eq!(titles, ["Could not save how Leo looks around"]);
}
