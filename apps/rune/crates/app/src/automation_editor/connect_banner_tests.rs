//! The connect banner over the editor canvas (`ConnectBanner.tsx`) and the dimming of steps
//! that cannot take the edge being drawn.

use rune::Runtime;

use super::{CONNECTING, DIMMED, DROP_PHONE, TAP_PHONE, banner, cannot_take};
use crate::State;
use crate::automations_tests::{answer_all, host, on_alpha};
use crate::tests::{present, tap};

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

fn editor(size: (f32, f32)) -> Runtime<State> {
    let mut s = on_alpha();
    answer_all(&mut s, &host);
    s.automation_edit();
    s.session.automations.editor.as_mut().expect("editor").flow.size = [size.0, size.1];
    let mut rt = Runtime::new(s, crate::view, size, rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

/// Presses on the `port` of `card` and drags a little, leaving the edge half drawn.
fn start_drawing(rt: &mut Runtime<State>, card: &str, port: &str) {
    let (x, y) = rt.find(&format!("automation-editor-canvas-port-{card}-{port}")).expect("port");
    rt.pointer_down(x, y);
    rt.frame(0.03);
    for step in 1..=3 {
        rt.pointer_move(x + 6.0 * step as f32, y + 6.0 * step as f32);
        rt.frame(0.016);
    }
}

fn graph() -> model::automations::Graph {
    let mut s = on_alpha();
    answer_all(&mut s, &host);
    s.automation_edit();
    s.session.automations.editor.as_ref().expect("editor").draft.doc.graph.clone()
}

#[test]
fn drawing_an_edge_shows_where_it_starts_and_that_dimmed_steps_cannot_take_it() {
    let mut rt = editor((1280.0, 800.0));
    assert!(!present(&rt, "automation-connect-banner"), "no banner while nothing is drawn");
    start_drawing(&mut rt, "check", "true");
    assert!(present(&rt, "automation-connect-banner"));
    let shown = texts(&rt);
    assert!(shown.iter().any(|t| t == &format!("{CONNECTING} ")), "{shown:?}");
    assert!(shown.iter().any(|t| t == "Urgent?"), "the step's label");
    assert!(shown.iter().any(|t| t == "true"), "the port, unless it is out");
    assert!(shown.iter().any(|t| t == DIMMED));
    assert!(!present(&rt, "automation-connect-cancel"), "a dragged edge ends where it is dropped");
}

#[test]
fn the_plain_out_port_is_not_named_and_the_trigger_reads_as_trigger() {
    let mut rt = editor((1280.0, 800.0));
    start_drawing(&mut rt, "trigger", "out");
    let shown = texts(&rt);
    assert!(shown.iter().any(|t| t == "Trigger"), "{shown:?}");
    assert!(!shown.iter().any(|t| t == "out"), "{shown:?}");
}

#[test]
fn escape_drops_the_edge_and_the_banner_with_it() {
    let mut rt = editor((1280.0, 800.0));
    start_drawing(&mut rt, "check", "true");
    rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
    rt.invalidate();
    rt.frame(0.3);
    rt.frame(0.32);
    assert!(!present(&rt, "automation-connect-banner"));
    assert!(rt.state.session.automations.editor.as_ref().unwrap().flow.connecting().is_none());
}

#[test]
fn the_banners_cancel_drops_the_edge() {
    let mut rt = editor((1280.0, 800.0));
    start_drawing(&mut rt, "check", "true");
    assert!(rt.state.session.automations.editor.as_ref().unwrap().flow.connecting().is_some());
    rt.state.automation_cancel_connect();
    assert!(rt.state.session.automations.editor.as_ref().unwrap().flow.connecting().is_none());
}

#[test]
fn steps_that_would_loop_or_repeat_the_edge_dim_and_the_rest_do_not() {
    let g = graph();
    // `check` true -> already reaches `shape`; `trigger`, `fetch` and `extract` lead to `check`.
    for dimmed in ["trigger", "fetch", "extract", "shape"] {
        assert!(cannot_take(&g, "check", "true", dimmed), "{dimmed} cannot take it");
    }
    for open in ["alert", "post"] {
        assert!(!cannot_take(&g, "check", "true", open), "{open} can");
    }
    assert!(!cannot_take(&g, "check", "true", "check"), "the step it starts at never dims");
    assert!(!cannot_take(&g, "check", "not-a-port", "alert"), "an unknown port dims nothing");
}

fn drawn(view: fn(&State, &mut rune::Cx<State>) -> rune::El, size: (f32, f32)) -> Runtime<State> {
    let mut rt = Runtime::new(State::default(), view, size, rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

fn desktop_dragged(_: &State, _: &mut rune::Cx<State>) -> rune::El {
    banner(theme::tokens("termul", true), "Check", "error", false, false)
}

fn desktop_tapped(_: &State, _: &mut rune::Cx<State>) -> rune::El {
    banner(theme::tokens("termul", true), "Check", "out", true, false)
}

fn phone_dragged(_: &State, _: &mut rune::Cx<State>) -> rune::El {
    banner(theme::tokens("termul", true), "Check", "true", false, true)
}

fn phone_tapped(_: &State, _: &mut rune::Cx<State>) -> rune::El {
    banner(theme::tokens("termul", true), "Check", "true", true, true)
}

#[test]
fn the_desktop_banner_has_no_cancel_unless_the_connection_started_with_a_tap() {
    let rt = drawn(desktop_dragged, (800.0, 400.0));
    assert!(texts(&rt).iter().any(|s| s == "error"));
    assert!(!present(&rt, "automation-connect-cancel"));
    let rt = drawn(desktop_tapped, (800.0, 400.0));
    assert!(present(&rt, "automation-connect-cancel"));
    assert!(texts(&rt).iter().any(|s| s == "Esc to cancel"));
}

#[test]
fn the_phone_banner_asks_for_a_drop_or_a_tap_and_a_tapped_one_cancels() {
    let rt = drawn(phone_dragged, (400.0, 800.0));
    let shown = texts(&rt);
    assert!(shown.iter().any(|s| s == DROP_PHONE) && !shown.iter().any(|s| s == TAP_PHONE), "{shown:?}");
    assert!(shown.iter().any(|s| s == "from "), "{shown:?}");
    assert!(!present(&rt, "automation-connect-cancel"));
    let mut rt = drawn(phone_tapped, (400.0, 800.0));
    assert!(texts(&rt).iter().any(|s| s == TAP_PHONE));
    assert!(texts(&rt).iter().any(|s| s == "Cancel"));
    tap(&mut rt, "automation-connect-cancel");
}
