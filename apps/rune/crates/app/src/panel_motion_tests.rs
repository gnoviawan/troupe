//! The rail moves in 200 ms; the side panel opens in 200 ms and closes in 150 ms.

use rune::{ElementInfo, Runtime, Tx};

use crate::State;
use crate::tests::{runtime_at, tap};

fn window() -> Runtime<State> {
    let mut rt = runtime_at((1280.0, 800.0));
    rt.settle_all();
    rt.frame(0.048);
    rt
}

fn drawn(rt: &Runtime<State>, key: &str) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key))
}

fn frames(rt: &mut Runtime<State>, n: usize) {
    for _ in 0..n {
        rt.frame(0.016);
    }
}

fn rail_width(rt: &Runtime<State>) -> f32 {
    drawn(rt, "shell-rail").expect("the rail").rect[2]
}

#[test]
fn a_pointer_toggle_closes_the_rail_in_200_ms() {
    let mut rt = window();
    let open = rail_width(&rt);
    tap(&mut rt, "rail-toggle");
    let moving = rail_width(&rt);
    assert!(moving < open && moving > 56.0, "it is on its way, at {moving}");
    frames(&mut rt, 14);
    assert_eq!(rail_width(&rt), 56.0, "it has landed");
}

#[test]
fn a_shortcut_moves_the_rail_at_once() {
    let mut rt = window();
    rt.update(|s, tx: &mut Tx| {
        s.fire("sidebarToggle", tx);
    });
    rt.frame(0.016);
    assert_eq!(rail_width(&rt), 56.0);
}

#[test]
fn the_side_panel_opens_in_200_ms_and_closes_in_150() {
    let mut rt = window();
    tap(&mut rt, "tool-strip-changes");
    assert!(drawn(&rt, "side-panel").expect("the panel").opacity < 1.0, "it fades in");
    frames(&mut rt, 14);
    assert_eq!(drawn(&rt, "side-panel").expect("the panel").opacity, 1.0);
    tap(&mut rt, "close-panel");
    let closing = drawn(&rt, "side-panel").expect("the panel is on its way out");
    assert!(closing.exiting && closing.opacity > 0.0 && closing.opacity < 1.0, "it fades out, at {}", closing.opacity);
    frames(&mut rt, 11);
    assert!(drawn(&rt, "side-panel").is_none(), "gone by 200 ms");
}
