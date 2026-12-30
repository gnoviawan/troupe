//! The crew's routines in Code's Automations tab: when they are read, what a row says and does, and
//! that a project's own automations stay as they were.

use model::crew_routines::Status;
use model::workspace::Event;
use rune::Runtime;
use serde_json::json;

use crate::crew_rooms_tests::{rect, scene, update};
use crate::crew_routines_tests::{answer, calls, frame, routine, watches};
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const SMALL: (f32, f32) = (320.0, 640.0);

fn live(draw: fn(&mut State)) -> State {
    let mut s = scene(draw);
    s.session.status = client::link::Status::Live;
    s
}

/// The tab before the host has said which routines there are.
fn waiting() -> State {
    let mut s = live(crew::code_automations_none_scene);
    s.crew_ui.routines.list.status = Status::Loading;
    s
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn line(rt: &Runtime<State>, id: &str) -> String {
    let key = format!("code-routine-line-{id}");
    let found = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key.as_str()) && !e.exiting);
    found.and_then(|e| e.text).unwrap_or_else(|| panic!("no line of {id}"))
}

fn own(rt: &Runtime<State>) -> bool {
    present(rt, "automation-row-prs")
}

fn crews(rt: &Runtime<State>) -> bool {
    present(rt, "code-routine-sweep")
}

#[test]
fn the_tab_watches_routines_once_and_reads_no_runs() {
    let mut s = waiting();
    s.crew_routines_tick();
    s.crew_routines_tick();
    assert_eq!(watches(&s), 1);
    frame(&mut s, &[routine("a")]);
    s.crew_routines_tick();
    assert!(calls(&s, "crew_routine_runs").is_empty());
}

#[test]
fn a_computer_without_a_crew_is_asked_nothing() {
    let mut s = waiting();
    s.crew.members.clear();
    s.crew_routines_tick();
    assert_eq!(watches(&s), 0);
    assert!(own(&runtime_with(s, DESKTOP)));
}

#[test]
fn both_lists_come_at_once() {
    let mut rt = runtime_with(waiting(), DESKTOP);
    assert!(says(&rt, "Loading…") && !own(&rt), "the project's own would move down when the crew's come");
    update(&mut rt, |s| frame(s, &[]));
    assert!(own(&rt));
}

/// Without a routine, and on an older host, the tab is the project's own.
#[test]
fn a_crew_without_routines_changes_nothing() {
    for older in [false, true] {
        for size in [DESKTOP, PHONE] {
            let mut s = live(crew::code_automations_none_scene);
            if older {
                s.crew_ui.routines.list.status = Status::Unsupported;
            }
            let rt = runtime_with(s, size);
            assert!(own(&rt) && present(&rt, "automation-row-links"), "{size:?}");
            assert!(!present(&rt, "code-automations-filter") && !says(&rt, "Crew routines") && !says(&rt, "Yours"), "{size:?}");
        }
    }
}

#[test]
fn a_row_says_how_it_went_and_when_it_runs_again() {
    for size in [DESKTOP, PHONE, SMALL] {
        let rt = runtime_with(live(crew::code_automations_scene), size);
        assert_eq!(line(&rt, "sweep"), "Ran 00:05 · next tomorrow 08:00");
        assert!(line(&rt, "stock").starts_with("Stopped 00:0"), "{}", line(&rt, "stock"));
        assert!(line(&rt, "sales").starts_with("Failed "), "{}", line(&rt, "sales"));
        assert!(line(&rt, "promo").starts_with("New · next "), "{}", line(&rt, "promo"));
        assert_eq!(line(&rt, "emails"), "6 times today");
        assert_eq!(line(&rt, "chase"), "Paused");
        assert_eq!(line(&rt, "friday"), "Check before it's on");
        assert!(says(&rt, "Leo, every day at 08:00"));
        // What waits for a check is first, and the project's own are under all of the crew's.
        assert!(rect(&rt, "code-routine-friday")[1] < rect(&rt, "code-routine-sweep")[1]);
        assert!(rect(&rt, "code-routine-chase")[1] < rect(&rt, "automation-row-prs")[1]);
    }
}

#[test]
fn a_paused_teammate_has_no_next_run() {
    let mut s = live(crew::code_automations_scene);
    s.crew.members.iter_mut().find(|m| m.id == "leo").expect("Leo").paused = true;
    let rt = runtime_with(s, DESKTOP);
    assert_eq!(line(&rt, "sweep"), "Ran 00:05 · Leo is paused");
}

#[test]
fn the_filter_shows_one_of_the_two_lists() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(live(crew::code_automations_scene), size);
        assert!(own(&rt) && crews(&rt), "{size:?}");
        let named = |rt: &Runtime<State>, name: &str| rt.elements().iter().any(|e| e.role == "tab" && e.label.as_deref() == Some(name));
        assert!(named(&rt, "Crew 7") && named(&rt, "Mine 2"), "{size:?}");
        let bar = rect(&rt, "code-automations-filter");
        tap_settled(&mut rt, "code-automations-show/1");
        assert!(crews(&rt) && !own(&rt), "{size:?}");
        tap_settled(&mut rt, "code-automations-show/2");
        assert!(own(&rt) && !crews(&rt), "{size:?}");
        assert_eq!(rect(&rt, "code-automations-filter"), bar, "{size:?}");
        tap_settled(&mut rt, "code-automations-show/0");
        assert!(own(&rt) && crews(&rt), "{size:?}");
    }
}

/// The filter stands on Mine and the last automation goes: the crew's list is not hidden with it.
#[test]
fn a_filter_that_is_gone_hides_nothing() {
    let mut rt = runtime_with(live(crew::code_automations_scene), DESKTOP);
    tap_settled(&mut rt, "code-automations-show/2");
    update(&mut rt, |s| s.session.automations.list.data = Some(Vec::new()));
    assert!(crews(&rt) && !present(&rt, "code-automations-filter"));
}

#[test]
fn a_project_without_automations_still_says_how_to_make_one() {
    for size in [DESKTOP, PHONE] {
        let rt = runtime_with(live(crew::code_automations_first_scene), size);
        assert!(crews(&rt) && present(&rt, "automations-empty"), "{size:?}");
        assert!(!says(&rt, "No automations yet") && !present(&rt, "code-automations-filter"), "{size:?}");
    }
}

#[test]
fn a_row_opens_the_crews_panel_over_the_tab_until_the_tab_is_left() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(live(crew::code_automations_scene), size);
        tap_settled(&mut rt, "code-routine-sweep");
        update(&mut rt, |s| {
            s.crew_code_tick();
        });
        assert!(present(&rt, "crew-routine-panel-delete"), "{size:?}");
        assert_eq!(calls(&rt.state, "crew_routine_runs").len(), 1, "the panel reads its own runs");
        update(&mut rt, |s| {
            s.session.workspace.step(Event::RemoveTab("automations-shop".into()));
            s.crew_code_tick();
        });
        assert_eq!(rt.state.crew_ui.routines.panel, None, "{size:?}");
    }
}

#[test]
fn back_closes_the_panel_and_leaves_the_tab() {
    let mut rt = runtime_with(live(crew::code_automations_scene), PHONE);
    tap_settled(&mut rt, "code-routine-sweep");
    update(&mut rt, |s| assert!(s.close_crew_sheet()));
    assert!(!present(&rt, "crew-routine-panel-delete") && crews(&rt));
}

#[test]
fn check_it_opens_what_a_teammate_suggested() {
    for key in ["code-routine-check-friday", "code-routine-friday"] {
        let mut rt = runtime_with(live(crew::code_automations_scene), DESKTOP);
        tap_settled(&mut rt, key);
        let open = rt.state.crew_ui.routines.dialog.as_ref().and_then(|draft| draft.routine.clone());
        assert_eq!(open.as_deref(), Some("friday"), "{key}");
    }
}

#[test]
fn the_switch_tells_the_host_and_opens_nothing() {
    let mut rt = runtime_with(live(crew::code_automations_scene), DESKTOP);
    tap(&mut rt, "code-routine-switch-sweep");
    let sent = calls(&rt.state, "crew_routine_set_enabled");
    assert_eq!(sent.len(), 1);
    assert_eq!((&sent[0].1["routineId"], &sent[0].1["enabled"]), (&json!("sweep"), &json!(false)));
    assert_eq!(rt.state.crew_ui.routines.panel, None);
}

#[test]
fn a_device_that_only_looks_can_read_but_not_switch() {
    let mut s = live(crew::code_automations_scene);
    s.crew.read_only = true;
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "code-routine-switch-sweep");
    assert!(calls(&rt.state, "crew_routine_set_enabled").is_empty());
    update(&mut rt, |s| s.open_routine("sweep"));
    assert!(present(&rt, "crew-routine-panel-delete"));
}

#[test]
fn routines_that_could_not_be_read_leave_the_projects_own() {
    let mut s = waiting();
    s.crew_routines_tick();
    s.crew_ui.routines.list.status = Status::Error("no".into());
    let mut rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "Could not read the crew's routines.") && own(&rt));
    tap(&mut rt, "code-routines-failed-retry");
    assert_eq!(watches(&rt.state), 2);
}

/// Someone else can change a routine between two looks. The panel then shows the newest one.
#[test]
fn a_switch_that_came_too_late_opens_the_routine() {
    let mut s = live(crew::code_automations_scene);
    s.set_routine_enabled("chase", true);
    answer(&mut s, "crew_routine_approve", Err(("REVISION_CONFLICT", "the routine changed")));
    assert_eq!(s.crew_ui.routines.panel.as_deref(), Some("chase"));
}

/// Nothing of a row is cut, and a finger finds the switch.
#[test]
fn rows_fit_a_small_phone() {
    for size in [PHONE, SMALL] {
        let rt = runtime_with(live(crew::code_automations_scene), size);
        for id in ["friday", "sweep", "emails"] {
            let row = rect(&rt, &format!("code-routine-{id}"));
            let line = rect(&rt, &format!("code-routine-line-{id}"));
            let end = rect(&rt, &if id == "friday" { "code-routine-check-friday".to_owned() } else { format!("code-routine-switch-{id}") });
            assert!(row[0] + row[2] <= size.0 && end[0] + end[2] <= row[0] + row[2], "{id} {size:?}");
            assert!(line[0] + line[2] <= end[0] + 0.5 && line[1] + line[3] <= row[1] + row[3], "{id} {size:?}");
        }
    }
}
