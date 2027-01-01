//! A box whose emoji changes softly now and then.

use rune::{Cx, El, ElementInfo, Env, Runtime, row};

use super::{BOX, changing};
use crate::base::shimmer_text::sync_reduced_motion;

const SIGNS: [&str; 3] = ["👀", "🤔", "📖"];

#[derive(Clone, Copy)]
struct Boxes {
    count: usize,
    signs: usize,
    reduced: bool,
}

fn view(s: &Boxes, _: &mut Cx<Boxes>) -> El {
    sync_reduced_motion(s.reduced);
    let t = theme::tokens("termul", true);
    row().px(40.0).py(40.0).gap(10.0).children((0..s.count).map(|nth| changing(t, &SIGNS[..s.signs], nth).key(format!("box-{nth}"))))
}

fn run(boxes: Boxes) -> Runtime<Boxes> {
    let mut rt = Runtime::new(boxes, view, (600.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    sync_reduced_motion(false);
    rt
}

fn signs(rt: &Runtime<Boxes>, nth: usize) -> Vec<ElementInfo> {
    let here = format!("box-{nth}");
    rt.elements().into_iter().filter(|e| e.text.is_some() && e.path.contains(&here)).collect()
}

fn place(rt: &Runtime<Boxes>, nth: usize) -> [f32; 4] {
    let key = format!("box-{nth}");
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(&*key)).expect("a box").rect
}

/// The sign that a person sees in a box, or none in the moment between two.
fn seen(rt: &Runtime<Boxes>, nth: usize) -> Option<String> {
    signs(rt, nth).into_iter().find(|e| e.opacity > 0.5).and_then(|e| e.text)
}

#[test]
fn a_box_shows_one_sign_after_another() {
    let mut rt = run(Boxes { count: 2, signs: 3, reduced: false });
    assert_eq!(seen(&rt, 0).as_deref(), Some("👀"), "the first one comes first");
    let places: Vec<[f32; 4]> = [0, 1].map(|nth| place(&rt, nth)).to_vec();
    assert!(places.iter().all(|[_, _, w, h]| (*w, *h) == (BOX, BOX)), "{places:?}");
    let (mut shown, mut alone) = ([Vec::new(), Vec::new()], 0);
    for _ in 0..150 {
        rt.frame(0.05);
        let now = [0, 1].map(|nth| seen(&rt, nth));
        for (list, sign) in shown.iter_mut().zip(now) {
            if let Some(sign) = sign
                && list.last() != Some(&sign)
            {
                list.push(sign);
            }
        }
        alone += usize::from(shown[0].len() != shown[1].len());
        for nth in [0, 1] {
            let visible = signs(&rt, nth).iter().filter(|e| e.opacity > 0.01).count();
            assert!(visible <= 1, "never two in one box");
            assert_eq!(place(&rt, nth), places[nth], "nothing moves");
        }
    }
    assert_eq!(shown[0], ["👀", "🤔", "📖", "👀"]);
    assert!(alone > 5, "the two do not change at the same moment");
}

#[test]
fn a_change_draws_only_the_signs() {
    let mut rt = run(Boxes { count: 8, signs: 3, reduced: false });
    let built = rt.stats.rebuilds;
    assert!(!rt.frame(0.0), "between two steps nothing is drawn");
    for step in 0..60 {
        let wait = rt.wake_deadline().expect("the next step") - rt.clock;
        assert_eq!(rt.loop_step_checked_headless(wait), Ok((0, 0.0)), "step {step}");
    }
    assert_eq!(rt.stats.rebuilds, built, "the page is not built again");
}

#[test]
fn reduced_motion_keeps_the_first_sign() {
    for (boxes, why) in [(Boxes { count: 1, signs: 3, reduced: true }, "reduced"), (Boxes { count: 1, signs: 2, reduced: false }, "too few to take turns")] {
        let mut rt = run(boxes);
        rt.frame(3.0);
        let signs = signs(&rt, 0);
        assert_eq!(signs.len(), 1, "{why}");
        assert_eq!(signs[0].text.as_deref(), Some("👀"), "{why}");
        assert!(rt.elements().iter().all(|e| e.loop_phase.is_none()), "{why}: nothing loops");
    }
}
