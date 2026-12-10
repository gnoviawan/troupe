//! `SettingsFilter`'s field centres its line in its 32 px (44 px on touch) well, as an `<input>`
//! does, where a Rune field draws it at the top of its box.

use rune::{Cx, El, Env, Runtime, TextEdit, col};

struct S {
    edit: TextEdit,
    coarse: bool,
}

fn view(s: &S, _: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    col().w(300.0).child(super::filter(t, "flt", &s.edit, "Filter", "Filter", s.coarse, |e| e.on_edit(|s: &mut S| &mut s.edit), |e| e))
}

#[test]
fn the_settings_filter_centres_its_line() {
    for (coarse, gap) in [(false, 8.0), (true, 10.0)] {
        let mut rt = Runtime::new(S { edit: TextEdit::new("abc"), coarse }, view, (300.0, 100.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let key = rt.elements().into_iter().filter_map(|e| e.key).find(|k| k.ends_with("input")).expect("the field");
        rt.update(|_, tx| tx.focus(key.clone(), true));
        rt.frame(0.0);
        let e = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key.as_str())).expect("the field");
        let (f, c) = (e.rect, e.caret.expect("the focused field's caret"));
        let gaps = (c[1] - f[1], f[1] + f[3] - (c[1] + c[3]));
        assert_eq!(gaps, (gap, gap), "centred (coarse {coarse}): {f:?} {c:?}");
    }
}

fn run(coarse: bool) -> Runtime<S> {
    let mut rt = Runtime::new(S { edit: TextEdit::new("abc"), coarse }, view, (300.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn rect(rt: &Runtime<S>, suffix: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| e.key.as_deref().is_some_and(|k| k.ends_with(suffix))).expect(suffix).rect
}

/// The search glyph sits in the middle of the field (`top-1/2 -translate-y-1/2`), not at its top.
#[test]
fn the_search_glyph_is_centred_in_the_field() {
    for coarse in [false, true] {
        let rt = run(coarse);
        let (f, g) = (rect(&rt, "flt-input"), rect(&rt, "search-icon"));
        let (fc, gc) = (f[1] + f[3] / 2.0, g[1] + g[3] / 2.0);
        assert!((fc - gc).abs() < 0.6, "coarse {coarse}: field {f:?}, glyph {g:?}");
        assert_eq!(g[0] - f[0], 10.0, "left-2.5: {f:?} {g:?}");
    }
}

/// The field's RGBA8 pixels as the web client's CPU canvas paints them.
fn paint(rt: &Runtime<S>) -> (Vec<u8>, u32) {
    let (w, h) = (300u32, 100u32);
    let scene = rune::render::cpu_boot::Scene::new(&rt.instances, &rt.text.atlas, &rt.images, (w, h), rt.clear_color()).srgb_blend(true).fade_stops(rt.fade_stops());
    let mut px = vec![0u8; (w * h * 4) as usize];
    rune::render::cpu_boot::paint(&scene, &mut rune::render::cpu_boot::Target::new(&mut px, w, h), 1).expect("the CPU canvas draws it");
    (px, w)
}

/// A click (focus without the keyboard) shows the `focus-ring` edge, as `focus-visible:` does
/// on a text field; at rest the edge is the field's fill.
#[test]
fn a_focused_filter_shows_its_focus_edge_after_a_click() {
    let t = theme::tokens("termul", true);
    let ring = t.colors.focus_ring;
    let mut rt = run(false);
    let f = rect(&rt, "flt-input");
    let probe = |rt: &Runtime<S>| {
        let (px, w) = paint(rt);
        let (x, y) = (f[0] as u32, (f[1] + f[3] / 2.0) as u32);
        let i = ((y * w + x) * 4) as usize;
        [px[i], px[i + 1], px[i + 2]]
    };
    // The CPU canvas writes sRGB-encoded bytes; the token is linear.
    let encode = |v: f32| {
        let v = v.clamp(0.0, 1.0);
        if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
    };
    let target = [ring.r, ring.g, ring.b].map(|v| (encode(v) * 255.0).round() as i32);
    let near = |p: [u8; 3]| p.iter().zip(target).all(|(a, b)| (*a as i32 - b).abs() <= 24);
    assert!(!near(probe(&rt)), "at rest the left edge is no focus edge: {:?}", probe(&rt));
    let key = rt.elements().into_iter().filter_map(|e| e.key).find(|k| k.ends_with("input")).expect("the field");
    rt.update(|_, tx| tx.focus(key.clone(), false));
    rt.frame(0.0);
    assert!(near(probe(&rt)), "focused without the keyboard, the edge is focus-ring {target:?}: {:?}", probe(&rt));
}
