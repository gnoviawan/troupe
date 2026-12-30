//! `.t-shimmer`: a band sweeps across the label, its bright copy stays on the dim glyphs, and
//! reduced motion shows the base colour only.

use rune::{Cx, El, ElementInfo, Env, Runtime, col};

use super::shimmer_text::{BAND, shimmer_text, sync_reduced_motion};

const LABEL: &str = "Thinking about the diff";

#[derive(Default)]
struct S {
    reduced: bool,
}

fn view(s: &S, cx: &mut Cx<S>) -> El {
    cx.reduced_motion(s.reduced);
    sync_reduced_motion(cx.is_reduced_motion());
    let t = theme::tokens("termul", true);
    col().px(40.0).py(40.0).child(shimmer_text(t, LABEL, crate::type_::TEXT_SM, false))
}

fn find(rt: &Runtime<S>, f: impl Fn(&ElementInfo) -> bool) -> ElementInfo {
    rt.elements().into_iter().find(|e| f(e)).expect("element")
}

fn band(rt: &Runtime<S>) -> ElementInfo {
    find(rt, |e| e.key.as_deref() == Some("shimmer-band"))
}

/// The dim label (the first text) and its bright copy (the one under the band).
fn texts(rt: &Runtime<S>) -> (ElementInfo, ElementInfo) {
    let all: Vec<ElementInfo> = rt.elements().into_iter().filter(|e| e.text.as_deref() == Some(LABEL)).collect();
    assert_eq!(all.len(), 2, "the label and its bright copy");
    let lit = all.iter().position(|e| e.path.contains("shimmer-lit")).expect("the copy sits under the band");
    (all[1 - lit].clone(), all[lit].clone())
}

fn run(reduced: bool) -> Runtime<S> {
    let mut rt = Runtime::new(S { reduced }, view, (600.0, 200.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    rt
}

#[test]
fn the_band_is_four_fifths_of_the_label() {
    let rt = run(false);
    let (base, _) = texts(&rt);
    let w = base.rect[2];
    assert!(w > 50.0, "the label has a width ({w})");
    assert!((band(&rt).rect[2] - w * BAND).abs() < 0.5, "band {} for a {w} label", band(&rt).rect[2]);
}

#[test]
fn the_band_sweeps_left_to_right_and_its_copy_stays_on_the_label() {
    let mut rt = run(false);
    let mut xs = Vec::new();
    // Half a period (2 s): the band moves at a constant speed, the copy holds still.
    for _ in 0..30 {
        rt.frame(1.0 / 30.0);
        let (base, lit) = texts(&rt);
        assert!((lit.rect[0] - base.rect[0]).abs() < 0.5, "copy at {} over label at {}", lit.rect[0], base.rect[0]);
        let b = band(&rt);
        assert!(b.loop_phase.is_some(), "the band loops");
        xs.push(b.rect[0] - base.rect[0]);
    }
    assert!(xs.windows(2).all(|w| w[1] > w[0]), "the band moves right every frame: {xs:?}");
    let steps: Vec<f32> = xs.windows(2).map(|w| w[1] - w[0]).collect();
    let (lo, hi) = steps.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &d| (lo.min(d), hi.max(d)));
    assert!(hi - lo < 0.5, "linear, as `--shimmer-ease`: steps {steps:?}");
}

#[test]
fn reduced_motion_shows_the_base_colour_only() {
    let rt = run(true);
    // The flag is per thread, and test threads run other tests next.
    sync_reduced_motion(false);
    let labels = rt.elements().into_iter().filter(|e| e.text.as_deref() == Some(LABEL)).count();
    assert_eq!(labels, 1, "the dim label alone, no bright copy");
    assert!(rt.elements().iter().all(|e| e.loop_phase.is_none()), "nothing loops");
}

#[test]
fn the_bright_copy_shows_while_motion_runs() {
    let rt = run(false);
    let (_, lit) = texts(&rt);
    assert!(lit.opacity > 0.99, "the bright copy draws ({})", lit.opacity);
}

/// A label wider than its box cuts with "…" inside it, and the bright copy cuts at the same
/// width, so a long running command never pushes past its row.
#[test]
fn a_long_label_truncates_inside_a_narrow_row() {
    fn narrow(_: &S, cx: &mut Cx<S>) -> El {
        sync_reduced_motion(cx.is_reduced_motion());
        let t = theme::tokens("termul", true);
        col().px(40.0).py(40.0).child(rune::row().w(80.0).child(rune::row().grow(1.0).min_w(0.0).child(shimmer_text(t, LABEL, crate::type_::TEXT_SM, false))))
    }
    let mut rt = Runtime::new(S::default(), narrow, (600.0, 200.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    let (base, lit) = texts(&rt);
    assert!(base.rect[2] <= 80.5, "the label cuts inside its 80 pt row ({:?})", base.rect);
    assert!((lit.rect[2] - base.rect[2]).abs() < 0.5, "the copy {:?} cuts where the label {:?} does", lit.rect, base.rect);
    assert!((band(&rt).rect[2] - base.rect[2] * BAND).abs() < 0.5, "the band spans four fifths of the box");
}
