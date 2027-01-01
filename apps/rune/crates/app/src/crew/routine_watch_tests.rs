//! The panel's part about the page: when it looks again, and what came of **Look now**.

use rune::Runtime;

use super::*;
use crate::crew_page_routines_tests::{DESKTOP, HOUR, PHONE, SMALL_PHONE, draw, looked, now, pages, refuse, says, show, stopped, words as shown};
use crate::crew_routines_tests::answer;
use crate::tests::{runtime_with, tap};

const LOOK: &str = "crew-routine-panel-look";

/// Hours that begin in two hours from now and last one, as the clock here says them.
fn later_hours() -> (String, Value) {
    let at = |hours: i64| local_time::clock(now() + hours * HOUR);
    (at(2), json!({"from": at(2), "to": at(3), "timezone": device_zone()}))
}

fn panel_of(routine: Value) -> State {
    let mut s = pages(&[routine]);
    s.open_routine("a");
    s
}

fn drawn(s: State, size: (f32, f32)) -> Runtime<State> {
    let mut rt = runtime_with(s, size);
    draw(&mut rt);
    rt
}

#[test]
fn the_next_look_is_said_only_when_there_is_one() {
    assert!(says(&drawn(panel_of(looked("a")), DESKTOP), "Looks again at"));

    let (from, hours) = later_hours();
    let mut quiet = looked("a");
    quiet["when"]["active_hours"] = hours;
    let rt = drawn(panel_of(quiet.clone()), DESKTOP);
    assert!(says(&rt, &format!("Looks again from {from}.")), "{:?}", shown(&rt));
    // The first look waits for no hour.
    quiet["page"].as_object_mut().expect("a page").remove("lookedAt");
    assert!(says(&drawn(panel_of(quiet), DESKTOP), "Looks again at"));

    let mut s = panel_of(looked("a"));
    s.crew.members.iter_mut().for_each(|member| member.paused = true);
    assert!(!says(&drawn(s, DESKTOP), "Looks again"), "nothing is looked at while Mia is paused");
}

/// What the panel says after **Look now**, when the host answers with `after`.
fn said(before: Value, after: Value, change: fn(&mut State)) -> String {
    let mut s = panel_of(before);
    change(&mut s);
    s.look_at_routine("a");
    // The host tells every device of the look before it answers.
    show(&mut s, &[after.clone()]);
    answer(&mut s, "crew_page_look", Ok(json!({ "routine": after })));
    let rt = drawn(s, PHONE);
    let line = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("crew-routine-page-look-said"));
    line.and_then(|e| e.text).expect("a sentence about the look")
}

#[test]
fn look_now_always_ends_in_a_sentence() {
    let nothing: fn(&mut State) = |_| {};
    let at = |ago: i64| {
        let mut out = looked("a");
        out["page"]["lookedAt"] = json!(now() - ago);
        out
    };
    let old = at(HOUR);
    assert!(said(old.clone(), at(0), nothing).starts_with("Troupe looked at "));
    let failed = said(old.clone(), old.clone(), nothing);
    assert!(failed.starts_with("Troupe couldn't read the page at ") && failed.ends_with(" It tries again."), "{failed}");
    let just_now = at(5_000);
    assert_eq!(said(just_now.clone(), just_now, nothing), "Troupe looked a moment ago.");
    let paused = said(old.clone(), old.clone(), |s| s.crew.members.iter_mut().for_each(|member| member.paused = true));
    assert_eq!(paused, "Troupe didn't look, because Mia is paused.");
    let (from, hours) = later_hours();
    let mut quiet = old.clone();
    quiet["when"]["active_hours"] = hours;
    assert_eq!(said(quiet.clone(), quiet, nothing), format!("Troupe didn't look, because it only does from {from}."));
    let running = said(old.clone(), old.clone(), |s| {
        let run = json!({"runId": "r", "routineId": "a", "memberId": "mia", "routineName": "Ticket", "trigger": "manual",
            "scheduledFor": now(), "startedAt": now(), "status": "running"});
        s.crew_ui.routines.fill(RunsOf::Routine("a".into()), &json!({ "runs": [run] }));
    });
    assert_eq!(running, "Troupe didn't look, because this routine is running now.");
    let mut gone = stopped("page_gone");
    gone["page"]["lookedAt"] = old["page"]["lookedAt"].clone();
    assert_eq!(said(old, gone, nothing), "The page is gone.");
}

#[test]
fn a_refused_or_lost_look_is_said_in_the_panel_and_else_in_a_toast() {
    let mut s = panel_of(looked("a"));
    s.look_at_routine("a");
    s.crew_ui.routines.relink();
    assert!(says(&drawn(s, DESKTOP), "The connection dropped before the page answered. Try again."));

    let mut s = panel_of(looked("a"));
    s.look_at_routine("a");
    refuse(&mut s, "crew_page_look", "page_no_answer");
    assert!(says(&drawn(s, DESKTOP), "The page didn't answer."));

    let mut s = panel_of(looked("a"));
    s.look_at_routine("a");
    s.crew_ui.routines.panel = None;
    refuse(&mut s, "crew_page_look", "page_no_answer");
    let toast = s.toasts.visible().last().expect("a toast");
    assert_eq!((toast.title.as_str(), toast.description.as_deref()), ("Morning sweep", Some("The page didn't answer.")));
}

#[test]
fn nothing_in_the_panel_moves_when_the_answer_comes() {
    for size in [DESKTOP, PHONE, SMALL_PHONE] {
        let mut old = looked("a");
        old["page"]["lookedAt"] = json!(now() - HOUR);
        let mut rt = drawn(panel_of(old.clone()), (size.0, 1400.0));
        tap(&mut rt, LOOK);
        draw(&mut rt);
        let at = |rt: &Runtime<State>| {
            [LOOK, "crew-routine-panel-runs"].map(|key| rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).expect(key).rect[1])
        };
        let before = at(&rt);
        answer(&mut rt.state, "crew_page_look", Ok(json!({ "routine": old })));
        draw(&mut rt);
        assert!(says(&rt, "Troupe couldn't read the page at "));
        assert_eq!(at(&rt), before, "{size:?}");
    }
}
