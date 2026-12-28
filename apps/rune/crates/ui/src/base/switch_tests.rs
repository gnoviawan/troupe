//! `Switch`: a coarse pointer reaches the track through 12 px of invisible margin, and the
//! knob slides rather than jumps.

use rune::{Cx, El, Env, Runtime, col};

use super::Switch;
use crate::pointer::sync_coarse;

struct S {
    coarse: bool,
    on: bool,
}

fn view(s: &S, _: &mut Cx<S>) -> El {
    sync_coarse(s.coarse);
    let t = theme::tokens("termul", true);
    let sw = Switch::new(s.on).label("Wrap").build(t);
    col().padding(40.0).child(sw.key("wrap").on_press(|s: &mut S| s.on = !s.on))
}

fn rt(coarse: bool) -> Runtime<S> {
    let mut rt = Runtime::new(S { coarse, on: false }, view, (200.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn track(rt: &Runtime<S>) -> [f32; 4] {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some("wrap")).expect("the switch").rect
}

#[test]
fn a_coarse_pointer_reaches_the_track_through_a_12_px_margin() {
    let mut rt = rt(true);
    let r = track(&rt);
    assert_eq!(r, [28.0, 28.0, 60.0, 44.0], "a 60x44 box round the 36x20 track, which stays at (40, 40)");
    // 11 px below and right of the track.
    let (x, y) = (40.0 + 36.0 + 11.0, 40.0 + 20.0 + 11.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.1);
    sync_coarse(false);
    assert!(rt.state.on, "the press beside the track toggles it");
}

#[test]
fn a_mouse_presses_only_the_track() {
    let mut rt = rt(false);
    let r = track(&rt);
    assert_eq!(r, [40.0, 40.0, 36.0, 20.0]);
    let (x, y) = (r[0] + r[2] + 11.0, r[1] + r[3] + 11.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.1);
    assert!(!rt.state.on);
}

mod decorative {
    use rune::{Cx, El, Env, Runtime, col, row};

    use super::Switch;
    use crate::pointer::sync_coarse;

    pub struct S {
        coarse: bool,
        on: bool,
    }

    fn view(s: &S, _: &mut Cx<S>) -> El {
        sync_coarse(s.coarse);
        let t = theme::tokens("termul", true);
        let r = row()
            .key("row")
            .role("switch")
            .checked(s.on)
            .label("Enabled")
            .focusable(true)
            .padding(12.0)
            .child(Switch::new(s.on).decorative().build(t).key("mark"))
            .on_press(|s: &mut S| s.on = !s.on);
        col().padding(40.0).child(r)
    }

    /// A row that is the switch takes the tap on its mark, and the mark adds no hit box, no
    /// focus stop and no second switch role.
    #[test]
    fn a_decorative_switch_leaves_the_press_and_the_focus_to_its_row() {
        for coarse in [false, true] {
            let mut rt = Runtime::new(S { coarse, on: false }, view, (200.0, 200.0), Env::new(true, 1.0));
            rt.frame(0.0);
            let mark = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("mark")).expect("the mark");
            assert_eq!(mark.rect, [52.0, 52.0, 36.0, 20.0], "no hit box round the track (coarse {coarse})");
            let switches = rt.elements().into_iter().filter(|e| e.role == "switch").count();
            assert_eq!(switches, 1, "only the row is a switch (coarse {coarse})");
            let stops = rt.elements().into_iter().filter(|e| e.focusable).count();
            assert_eq!(stops, 1, "one Tab stop, the row's (coarse {coarse})");
            let (x, y) = (mark.rect[0] + 10.0, mark.rect[1] + 10.0);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.1);
            sync_coarse(false);
            assert!(rt.state.on, "a tap on the mark toggles the row (coarse {coarse})");
        }
    }
}

#[test]
fn the_knob_slides_to_its_new_place() {
    let mut rt = rt(false);
    let r = track(&rt);
    let knob_x = |rt: &Runtime<S>| {
        rt.elements()
            .into_iter()
            .filter(|e| e.path.starts_with(&r_path(rt)) && e.rect[2] == 16.0 && e.rect[3] == 16.0)
            .map(|e| e.rect[0])
            .next()
            .expect("the knob")
    };
    let rest = knob_x(&rt);
    assert_eq!(rest, r[0] + 2.0, "off: 2 px in");
    let (x, y) = (r[0] + 10.0, r[1] + 10.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.03);
    let mid = knob_x(&rt);
    assert!(mid > rest && mid < r[0] + 18.0, "partway after 30 ms: {mid}");
    for i in 0..30 {
        rt.frame(0.03 + f64::from(i) * 0.05);
    }
    assert_eq!(knob_x(&rt), r[0] + 18.0, "on: 18 px in");
}

fn r_path(rt: &Runtime<S>) -> String {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some("wrap")).expect("the switch").path
}
