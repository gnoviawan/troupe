//! The plan card's chevron and spinner turn their glyphs (`icon_rotation`, a rotation loop),
//! never a layer: the web client's CPU canvas stops repainting at a turned layer, so the web
//! build turns them as native does rather than swapping in still glyphs.

use rune::{Cx, El, Env, Runtime, row};

#[derive(Default)]
struct S {
    open: bool,
}

fn view(s: &S, _: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let ink = t.colors.foreground;
    row()
        .size(200.0, 40.0)
        .child(super::chevron(t, s.open, 14.0, ink).key("chevron"))
        .child(super::loader(12.0, ink, false).key("spinner"))
}

#[test]
fn the_plan_chevron_and_spinner_turn_their_glyphs_not_a_layer() {
    let mut rt = Runtime::new(S { open: false }, view, (200.0, 40.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update(|s, _| s.open = true);
    rt.frame(0.016);
    rt.frame(0.016);
    let chevron = rt.presented_pose("chevron").expect("the chevron is drawn");
    assert!(chevron.moving(), "opening turns the chevron over time");
    assert!(chevron.rotation().abs() < 1e-6, "its glyph turns, not a layer: {}", chevron.rotation());
    let spinner = rt.presented_pose("spinner").expect("the spinner is drawn");
    assert!(spinner.moving(), "the spinner turns on its loop on every build, the web's too");
    assert!(spinner.rotation().abs() < 1e-6, "its glyph turns, not a layer: {}", spinner.rotation());
    for _ in 0..30 {
        rt.frame(0.05);
    }
    assert!(!rt.presented_pose("chevron").expect("the chevron").moving(), "and the chevron lands");
}
