use rune::{Color, El, Env, Runtime, Shadow, el, row};

use crate::paint::clipped;

const CARD: [f32; 4] = [20.0, 20.0, 100.0, 40.0];
const RING: Color = Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 };
const WASH: Color = Color { r: 0.0, g: 1.0, b: 0.0, a: 1.0 };

/// The clip of the first thing drawn in `ink`, as left and right edges.
fn clip_of(rt: &Runtime<()>, ink: Color) -> (f32, f32) {
    let rgb = |c: [f32; 4]| [c[0], c[1], c[2]].map(|v| (v * 255.0).round());
    let want = rgb([ink.r, ink.g, ink.b, 1.0]);
    let drawn = rt.instances().iter().find(|i| rgb(i.fill) == want || rgb(i.border) == want).expect("drawn");
    (drawn.clip[0], drawn.clip[2])
}

fn view(_: &(), _: &mut rune::Cx<()>) -> El {
    let ring = Shadow { spread: 2.0, color: RING, ..Shadow::default() };
    let card = row().absolute(CARD[0], CARD[1]).w(CARD[2]).h(CARD[3]).fill(Color::BLACK).box_shadow(ring);
    el().size(200.0, 100.0).child(clipped(card, 12.0, el().h(40.0).fill(WASH)))
}

#[test]
fn a_clipped_card_keeps_its_ring_and_cuts_its_content() {
    let mut rt = Runtime::new((), view, (200.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let (left, right) = clip_of(&rt, RING);
    assert!(left < CARD[0] - 1.0 && right > CARD[0] + CARD[2] + 1.0, "the ring is not cut: {left}..{right}");
    assert_eq!(clip_of(&rt, WASH), (CARD[0], CARD[0] + CARD[2]), "the content is cut to the card");
}
