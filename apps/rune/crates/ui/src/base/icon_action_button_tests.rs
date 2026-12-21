//! `IconActionButton`: a coarse pointer reaches a dense 24 px slot through a 44 px hit area
//! that leaves the layout alone, and a mouse keeps the 24 px one.

use rune::{Cx, El, Env, Runtime, col};

use super::{IconActionButton, IconActionSize};
use crate::pointer::sync_coarse;

struct S {
    coarse: bool,
    presses: u32,
}

fn view(s: &S, _: &mut Cx<S>) -> El {
    sync_coarse(s.coarse);
    let t = theme::tokens("termul", true);
    let b = IconActionButton::new(theme::icons::named("Copy").expect("bundled icon"), "Copy").size(IconActionSize::Sm).build(t);
    col().padding(40.0).child(b.key("copy").on_press(|s: &mut S| s.presses += 1))
}

/// Presses at (31, 31), 9 px off the 24 px slot drawn at (40, 40); returns (presses, the
/// interactive element's rect).
fn press_beside(coarse: bool) -> (u32, [f32; 4]) {
    let mut rt = Runtime::new(S { coarse, presses: 0 }, view, (200.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let r = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("copy")).expect("the button").rect;
    rt.pointer_down(31.0, 31.0);
    rt.pointer_up(31.0, 31.0);
    rt.frame(0.1);
    sync_coarse(false);
    (rt.state.presses, r)
}

#[test]
fn a_coarse_pointer_reaches_a_dense_slot_through_a_44_px_hit_area() {
    let (presses, r) = press_beside(true);
    assert_eq!(r, [30.0, 30.0, 44.0, 44.0], "a 44 px box centred on the slot, which stays put");
    assert_eq!(presses, 1, "a finger 9 px off the slot still presses it");
}

#[test]
fn a_mouse_keeps_the_24_px_hit_area() {
    let (presses, r) = press_beside(false);
    assert_eq!(r, [40.0, 40.0, 24.0, 24.0]);
    assert_eq!(presses, 0);
}
