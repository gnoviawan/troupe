//! The project switch's indicator and failure: the pill shows after 150 ms of a pending
//! switch and not for a quick one, a failed read goes back to the shown project with a toast,
//! and neither step touches the shown project's tabs or its live terminals.

use client::ws::{Command, Output};
use serde_json::Value;
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::project_switch::{DELAY, FAILED, INDICATOR};
use crate::tests::{present, read_reply, runtime_with, showing_alpha};

/// p-a is shown with a terminal tab, as after a visit.
fn alpha_with_terminal() -> State {
    let mut s = showing_alpha();
    s.apply(read_reply(8, Value::Null));
    s.apply(read_reply(9, Value::Null));
    s.session.workspace.step(model::workspace::Event::AddTerminalTab("t1".into(), None));
    assert_eq!(s.session.workspace.project(), Some("p-a"));
    s
}

/// The workspace record read the last pick sent.
fn last_read(s: &State) -> u64 {
    s.session.sync
        .sent
        .iter()
        .rev()
        .find_map(|c| match c {
            Command::Call { call, kind: WsRequestType::StoreRead, .. } => Some(*call),
            _ => None,
        })
        .expect("a StoreRead")
}

fn tab_ids(s: &State) -> Vec<String> {
    model::workspace::leaves(s.session.workspace.root()).iter().flat_map(|l| l.tabs.iter().map(|t| t.id().to_owned())).collect()
}

fn kills(s: &State) -> usize {
    s.session.sync.sent.iter().filter(|c| matches!(c, Command::Call { kind: WsRequestType::KillAgent, .. } | Command::Call { kind: WsRequestType::CloseSession, .. })).count()
}

#[test]
fn nothing_is_pending_while_the_shown_project_is_the_picked_one() {
    let mut s = alpha_with_terminal();
    assert_eq!(s.project_switch_pending(), None);
    assert_eq!(s.project_switch_tick(10.0), (false, None));
    assert!(!s.project_switch.visible);
}

#[test]
fn a_quick_switch_shows_nothing() {
    let mut s = alpha_with_terminal();
    s.select_project("p-b");
    assert_eq!(s.project_switch_pending(), Some("p-b"));
    assert_eq!(s.project_switch_tick(10.0), (false, Some(10.0 + DELAY)), "timing starts when it becomes pending");
    assert_eq!(s.project_switch_tick(10.0 + DELAY - 0.01), (false, Some(10.0 + DELAY)));
    assert!(!s.project_switch.visible);
    // The record lands before the delay.
    let call = last_read(&s);
    s.apply(read_reply(call, Value::Null));
    let call = last_read(&s);
    s.apply(read_reply(call, Value::Null));
    assert_eq!(s.session.workspace.project(), Some("p-b"));
    assert_eq!(s.project_switch_tick(10.0 + DELAY * 2.0), (false, None));
    assert!(!s.project_switch.visible, "the pill never showed");
}

#[test]
fn a_slow_switch_shows_the_pill_and_hides_it_when_the_project_lands() {
    let mut s = alpha_with_terminal();
    s.select_project("p-b");
    s.project_switch_tick(10.0);
    assert_eq!(s.project_switch_tick(10.0 + DELAY), (true, None));
    assert!(s.project_switch.visible);
    assert_eq!(s.project_switch_tick(10.5), (false, None), "it stays without redrawing");
    let call = last_read(&s);
    s.apply(read_reply(call, Value::Null));
    let call = last_read(&s);
    s.apply(read_reply(call, Value::Null));
    assert_eq!(s.project_switch_tick(10.6), (true, None), "the frame redraws without it");
    assert!(!s.project_switch.visible);
}

#[test]
fn a_newer_pick_restarts_the_delay() {
    let mut s = alpha_with_terminal();
    s.select_project("p-b");
    s.project_switch_tick(10.0);
    s.project_switch_tick(10.0 + DELAY);
    assert!(s.project_switch.visible);
    s.select_project("p-c");
    assert_eq!(s.project_switch_tick(11.0), (true, Some(11.0 + DELAY)), "the pill goes and the delay starts again");
    assert!(!s.project_switch.visible);
    assert_eq!(s.project_switch_tick(11.0 + DELAY), (true, None));
    assert!(s.project_switch.visible);
}

#[test]
fn going_back_to_the_shown_project_cancels_the_pending_switch() {
    let mut s = alpha_with_terminal();
    s.select_project("p-b");
    s.project_switch_tick(10.0);
    s.project_switch_tick(10.0 + DELAY);
    assert!(s.project_switch.visible);
    s.select_project("p-a");
    assert_eq!(s.project_switch_pending(), None);
    assert_eq!(s.project_switch_tick(11.0), (true, None));
    assert!(!s.project_switch.visible);
}

#[test]
fn the_pill_draws_while_slow_and_says_switching_project() {
    let mut s = alpha_with_terminal();
    s.select_project("p-b");
    let mut rt = runtime_with(s, (1280.0, 800.0));
    rt.update_if(|s, _| {
        s.project_switch_tick(10.0);
        s.project_switch_tick(10.0 + DELAY);
        true
    });
    rt.frame(0.016);
    assert!(present(&rt, INDICATOR));
    assert!(rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).any(|t| t == "Switching project…"));
    rt.update_if(|s, _| {
        s.select_project("p-a");
        s.project_switch_tick(11.0);
        true
    });
    rt.frame(0.016);
    assert!(!present(&rt, INDICATOR));
}

#[test]
fn a_failed_read_goes_back_to_the_shown_project_and_toasts() {
    let mut s = alpha_with_terminal();
    let before = tab_ids(&s);
    let sent_before = kills(&s);
    s.select_project("p-b");
    let call = last_read(&s);
    let toasts = s.toasts.visible().len();
    s.apply(Output::Reply {
        call,
        result: Err(troupe_protocol::ws::WsError { code: "INTERNAL".into(), message: "disk full".into(), details: None }),
    });
    assert_eq!(s.session.projects.store.active_project_id, "p-a", "the pick is undone");
    assert_eq!(s.session.workspace.project(), Some("p-a"));
    assert_eq!(s.session.sync.reading, None, "no read is left waiting");
    assert_eq!(s.project_switch_pending(), None);
    let toast = s.toasts.visible().last().expect("a toast");
    assert_eq!(s.toasts.visible().len(), toasts + 1);
    assert_eq!(toast.title, FAILED);
    assert_eq!(FAILED, "Could not switch project. Try again.");
    // Live sessions are not navigation cleanup: the shown tree keeps its terminal tab and no
    // kill or close went to the host.
    assert_eq!(tab_ids(&s), before);
    assert!(before.contains(&"term-t1".to_owned()));
    assert_eq!(kills(&s), sent_before);
}

#[test]
fn a_failed_read_on_first_boot_opens_a_fresh_tree_with_no_toast() {
    // Nothing is on screen to go back to (React degrades to a fresh tree for the landing project).
    let mut s = showing_alpha();
    let toasts = s.toasts.visible().len();
    s.apply(Output::Reply {
        call: 8,
        result: Err(troupe_protocol::ws::WsError { code: "INTERNAL".into(), message: "disk full".into(), details: None }),
    });
    assert_eq!(s.session.workspace.project(), Some("p-a"));
    assert_eq!(s.toasts.visible().len(), toasts);
}

#[test]
fn a_failure_of_a_superseded_pick_is_none_of_the_users_business() {
    let mut s = alpha_with_terminal();
    s.select_project("p-b");
    let first = last_read(&s);
    s.select_project("p-c");
    let toasts = s.toasts.visible().len();
    s.apply(Output::Reply {
        call: first,
        result: Err(troupe_protocol::ws::WsError { code: "INTERNAL".into(), message: "disk full".into(), details: None }),
    });
    assert_eq!(s.session.projects.store.active_project_id, "p-c", "the newer pick stays");
    assert_eq!(s.toasts.visible().len(), toasts);
}
